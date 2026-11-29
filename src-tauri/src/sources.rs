//! Fetchers for each source kind. Every fetcher returns plain `RawItem`s.
use crate::models::{RawItem, SourceDef};
use anyhow::{anyhow, Context, Result};
use serde_json::Value;

/// Skip anything older than this on fetch (keeps the first run focused).
const MAX_AGE_DAYS: i64 = 30;
const PER_SOURCE_LIMIT: usize = 40;

pub const KINDS: [&str; 6] = ["rss", "arxiv", "hf_papers", "hn", "github", "json"];

pub fn default_sources() -> Vec<SourceDef> {
    serde_json::from_str(include_str!("../resources/sources.json")).expect("bundled sources.json is valid")
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("R.TechnoSprint/0.1 (desktop news reader)")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .expect("http client")
}

pub fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#8217;", "'")
        .replace("&#8216;", "'")
        .replace("&#8220;", "\"")
        .replace("&#8221;", "\"")
        .replace("&#8211;", "-")
        .replace("&#8230;", "...");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut t: String = s.chars().take(max).collect();
    t.push('…');
    t
}

fn too_old(ts: Option<i64>) -> bool {
    match ts {
        Some(t) => t < chrono::Utc::now().timestamp() - MAX_AGE_DAYS * 86400,
        None => false,
    }
}

fn parse_rfc3339(s: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp())
}

/// `{since}` in a URL becomes the date 21 days ago (YYYY-MM-DD).
pub fn expand_url(url: &str) -> String {
    if url.contains("{since}") {
        let since = (chrono::Utc::now() - chrono::Duration::days(21)).format("%Y-%m-%d").to_string();
        url.replace("{since}", &since)
    } else {
        url.to_string()
    }
}

pub async fn fetch(client: &reqwest::Client, src: &SourceDef) -> Result<Vec<RawItem>> {
    let url = expand_url(&src.url);
    let mut req = client.get(&url);
    if src.kind == "github" {
        req = req.header("Accept", "application/vnd.github+json");
    }
    let resp = req.send().await.with_context(|| format!("{}: request failed", src.name))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(anyhow!("{}: HTTP {}", src.name, status.as_u16()));
    }
    let bytes = resp.bytes().await?;
    let items = match src.kind.as_str() {
        "rss" | "arxiv" => parse_feed(&bytes, src)?,
        "hf_papers" => parse_hf(&serde_json::from_slice(&bytes)?, src),
        "hn" => parse_hn(&serde_json::from_slice(&bytes)?, src),
        "github" => parse_github(&serde_json::from_slice(&bytes)?, src),
        "json" => crate::json_source::parse(&serde_json::from_slice(&bytes).map_err(|e| anyhow!("{}: not valid JSON ({e})", src.name))?, src)?,
        k => return Err(anyhow!("{}: unknown source kind '{k}'", src.name)),
    };
    Ok(items.into_iter().filter(|i| !too_old(i.published_at)).take(PER_SOURCE_LIMIT).collect())
}

pub fn parse_feed(bytes: &[u8], src: &SourceDef) -> Result<Vec<RawItem>> {
    let feed = feed_rs::parser::parse(bytes).map_err(|e| anyhow!("{}: bad feed: {e}", src.name))?;
    let mut out = vec![];
    for e in feed.entries {
        let title = e.title.map(|t| strip_html(&t.content)).unwrap_or_default();
        // Prefer an html/alternate link; arXiv also lists a pdf link.
        let link = e
            .links
            .iter()
            .find(|l| l.rel.as_deref().map(|r| r == "alternate").unwrap_or(true) && l.media_type.as_deref() != Some("application/pdf"))
            .or_else(|| e.links.first())
            .map(|l| l.href.clone())
            .or_else(|| if e.id.starts_with("http") { Some(e.id.clone()) } else { None });
        let Some(url) = link else { continue };
        let body = e
            .summary
            .map(|s| s.content)
            .or_else(|| e.content.and_then(|c| c.body))
            .unwrap_or_default();
        let published = e.published.or(e.updated).map(|d| d.timestamp());
        out.push(RawItem {
            url,
            title: truncate(&title, 300),
            source: src.name.clone(),
            published_at: published,
            snippet: truncate(&strip_html(&body), 600),
            domain_hint: src.domain_hint.clone(),
        });
    }
    Ok(out)
}

pub fn parse_hf(v: &Value, src: &SourceDef) -> Vec<RawItem> {
    let Some(arr) = v.as_array() else { return vec![] };
    arr.iter()
        .filter_map(|e| {
            let p = e.get("paper")?;
            let id = p.get("id")?.as_str()?;
            let title = p.get("title").or_else(|| e.get("title"))?.as_str()?;
            let summary = p.get("summary").and_then(|s| s.as_str()).unwrap_or("");
            let upvotes = p.get("upvotes").and_then(|u| u.as_i64()).unwrap_or(0);
            let published = e
                .get("publishedAt")
                .or_else(|| p.get("submittedOnDailyAt"))
                .and_then(|s| s.as_str())
                .and_then(parse_rfc3339);
            Some(RawItem {
                // Use the arXiv URL so the same paper from arXiv feeds dedupes.
                url: format!("https://arxiv.org/abs/{id}"),
                title: truncate(&strip_html(title), 300),
                source: src.name.clone(),
                published_at: published,
                snippet: truncate(&format!("[HF upvotes: {upvotes}] {}", strip_html(summary)), 600),
                domain_hint: src.domain_hint.clone(),
            })
        })
        .collect()
}

pub fn parse_hn(v: &Value, src: &SourceDef) -> Vec<RawItem> {
    let Some(hits) = v.get("hits").and_then(|h| h.as_array()) else { return vec![] };
    hits.iter()
        .filter_map(|h| {
            let title = h.get("title")?.as_str()?;
            let oid = h.get("objectID")?.as_str()?;
            let url = h
                .get("url")
                .and_then(|u| u.as_str())
                .filter(|u| !u.is_empty())
                .map(|u| u.to_string())
                .unwrap_or_else(|| format!("https://news.ycombinator.com/item?id={oid}"));
            let points = h.get("points").and_then(|p| p.as_i64()).unwrap_or(0);
            Some(RawItem {
                url,
                title: truncate(title, 300),
                source: src.name.clone(),
                published_at: h.get("created_at_i").and_then(|t| t.as_i64()),
                snippet: format!("Hacker News story, {points} points. Discussion: https://news.ycombinator.com/item?id={oid}"),
                domain_hint: src.domain_hint.clone(),
            })
        })
        .collect()
}

pub fn parse_github(v: &Value, src: &SourceDef) -> Vec<RawItem> {
    let Some(items) = v.get("items").and_then(|h| h.as_array()) else { return vec![] };
    items
        .iter()
        .filter_map(|r| {
            let name = r.get("full_name")?.as_str()?;
            let url = r.get("html_url")?.as_str()?;
            let stars = r.get("stargazers_count").and_then(|s| s.as_i64()).unwrap_or(0);
            let desc = r.get("description").and_then(|d| d.as_str()).unwrap_or("");
            let topics: Vec<&str> = r
                .get("topics")
                .and_then(|t| t.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str()).take(8).collect())
                .unwrap_or_default();
            Some(RawItem {
                url: url.to_string(),
                title: format!("{name} (★{stars})"),
                source: src.name.clone(),
                published_at: r.get("created_at").and_then(|s| s.as_str()).and_then(parse_rfc3339),
                snippet: truncate(&format!("GitHub repo. {desc} Topics: {}", topics.join(", ")), 600),
                domain_hint: src.domain_hint.clone(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(kind: &str) -> SourceDef {
        SourceDef { id: "t".into(), name: "Test".into(), kind: kind.into(), url: "".into(), domain_hint: "AI".into(), enabled: true, x: None, y: None, json_map: None }
    }

    #[test]
    fn bundled_sources_parse() {
        let s = default_sources();
        assert!(s.len() > 10);
        assert!(s.iter().all(|x| ["rss", "arxiv", "hf_papers", "hn", "github"].contains(&x.kind.as_str())));
    }

    #[test]
    fn rss_parses() {
        let xml = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>x</title>
        <item><title>Robot &amp; arm</title><link>https://ex.com/a</link><description>&lt;p&gt;Hello <b>world</b>&lt;/p&gt;</description>
        <pubDate>Mon, 23 Nov 2026 10:00:00 GMT</pubDate></item></channel></rss>"#;
        let items = parse_feed(xml.as_bytes(), &src("rss")).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, "https://ex.com/a");
        assert_eq!(items[0].title, "Robot & arm");
        assert_eq!(items[0].snippet, "Hello world");
        assert!(items[0].published_at.is_some());
    }

    #[test]
    fn atom_arxiv_parses() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><feed xmlns="http://www.w3.org/2005/Atom"><title>q</title><id>q</id><updated>2026-11-26T00:00:00Z</updated>
        <entry><id>http://arxiv.org/abs/2611.00001v1</id><updated>2026-11-26T00:00:00Z</updated><published>2026-11-25T00:00:00Z</published>
        <title>VLA Policy</title><summary>We propose.</summary>
        <link href="http://arxiv.org/abs/2611.00001v1" rel="alternate" type="text/html"/>
        <link title="pdf" href="http://arxiv.org/pdf/2611.00001v1" rel="related" type="application/pdf"/></entry></feed>"#;
        let items = parse_feed(xml.as_bytes(), &src("arxiv")).unwrap();
        assert_eq!(items[0].url, "http://arxiv.org/abs/2611.00001v1");
        assert_eq!(items[0].title, "VLA Policy");
    }

    #[test]
    fn json_sources_parse() {
        let hf = serde_json::json!([{"paper": {"id": "2611.1", "title": "T", "summary": "S", "upvotes": 4}, "publishedAt": "2026-11-23T00:00:00.000Z"}]);
        let i = parse_hf(&hf, &src("hf_papers"));
        assert_eq!(i[0].url, "https://arxiv.org/abs/2611.1");
        let hn = serde_json::json!({"hits": [{"title": "Robots", "objectID": "9", "url": null, "points": 50, "created_at_i": 1}]});
        assert_eq!(parse_hn(&hn, &src("hn"))[0].url, "https://news.ycombinator.com/item?id=9");
        let gh = serde_json::json!({"items": [{"full_name": "a/b", "html_url": "https://github.com/a/b", "stargazers_count": 5, "description": "d", "created_at": "2026-11-20T00:00:00Z"}]});
        assert_eq!(parse_github(&gh, &src("github"))[0].title, "a/b (★5)");
    }
}
