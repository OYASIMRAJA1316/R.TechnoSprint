//! "Custom JSON API" source type: turns any public JSON API into articles using a
//! user-defined mapping (where the list is, and which keys hold title, link, date, summary).
//! Paths use dots (`data.items`, `author.name`, `tags.0`); an empty items path means the JSON is the list.
//! Links may be a path (`url`) or a template with `{path}` placeholders (`https://site/p/{id}`).
use crate::models::{JsonMap, RawItem, SourceDef};
use crate::sources::{strip_html, truncate};
use anyhow::{anyhow, Result};
use serde::Serialize;
use serde_json::Value;

/// Follow a dot path through objects and arrays (`0`, `1`… index arrays).
pub fn get_path<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    let path = path.trim();
    if path.is_empty() {
        return Some(v);
    }
    let mut cur = v;
    for seg in path.split('.') {
        cur = match cur {
            Value::Object(m) => m.get(seg)?,
            Value::Array(a) => a.get(seg.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

fn as_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
    .filter(|s| !s.trim().is_empty())
}

/// `{a.b}` placeholders → values from the item; a template without braces is treated as a path.
pub fn render_link(template: &str, item: &Value) -> Option<String> {
    let t = template.trim();
    if !t.contains('{') {
        return get_path(item, t).and_then(as_text);
    }
    let mut out = String::new();
    let mut rest = t;
    while let Some(s) = rest.find('{') {
        out.push_str(&rest[..s]);
        let e = rest[s..].find('}')? + s;
        out.push_str(&get_path(item, &rest[s + 1..e]).and_then(as_text)?);
        rest = &rest[e + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// ISO / RFC 3339, RFC 2822, `YYYY-MM-DD[ HH:MM:SS]`, Unix seconds or milliseconds.
pub fn parse_date(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_f64() {
        let n = n as i64;
        return Some(if n > 100_000_000_000 { n / 1000 } else { n });
    }
    let s = v.as_str()?.trim();
    if let Ok(n) = s.parse::<i64>() {
        return Some(if n > 100_000_000_000 { n / 1000 } else { n });
    }
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(d.timestamp());
    }
    if let Ok(d) = chrono::DateTime::parse_from_rfc2822(s) {
        return Some(d.timestamp());
    }
    for f in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M:%S%.f"] {
        if let Ok(d) = chrono::NaiveDateTime::parse_from_str(s, f) {
            return Some(d.and_utc().timestamp());
        }
    }
    chrono::NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok().map(|d| d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp())
}

pub fn parse(v: &Value, src: &SourceDef) -> Result<Vec<RawItem>> {
    let map = src.json_map.as_ref().ok_or_else(|| anyhow!("{}: no JSON mapping set", src.name))?;
    let list = get_path(v, &map.items)
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow!("{}: '{}' is not a list in this JSON", src.name, if map.items.is_empty() { "(root)" } else { &map.items }))?;
    let mut out = vec![];
    for it in list {
        let Some(title) = get_path(it, &map.title).and_then(as_text) else { continue };
        let Some(url) = render_link(&map.link, it).filter(|u| u.starts_with("http://") || u.starts_with("https://")) else { continue };
        let summary = if map.summary.trim().is_empty() { None } else { get_path(it, &map.summary).and_then(as_text) };
        let date = if map.date.trim().is_empty() { None } else { get_path(it, &map.date).and_then(parse_date) };
        out.push(RawItem {
            url,
            title: truncate(&strip_html(&title), 300),
            source: src.name.clone(),
            published_at: date,
            snippet: truncate(&strip_html(&summary.unwrap_or_default()), 600),
            domain_hint: src.domain_hint.clone(),
        });
    }
    if out.is_empty() && !list.is_empty() {
        return Err(anyhow!("{}: found {} entries but none had both a title and an http(s) link with this mapping", src.name, list.len()));
    }
    Ok(out)
}

// ---------- auto-detect ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonInspect {
    pub suggested: JsonMap,
    pub item_count: usize,
    /// (path inside one item, sample value) to help the user map fields.
    pub preview: Vec<(String, String)>,
}

/// The longest list of objects within 4 levels, as (path, len).
fn best_array(v: &Value, path: String, depth: usize, best: &mut Option<(String, usize)>) {
    match v {
        Value::Array(a) => {
            if a.iter().any(|x| x.is_object()) && best.as_ref().map(|(p, n)| a.len() > *n || (a.len() == *n && path.len() < p.len())).unwrap_or(true) {
                *best = Some((path.clone(), a.len()));
            }
        }
        Value::Object(m) if depth < 4 => {
            for (k, x) in m {
                let p = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                best_array(x, p, depth + 1, best);
            }
        }
        _ => {}
    }
}

/// First matching key name, searching the item and one nested level.
fn find_key(item: &Value, names: &[&str], ok: impl Fn(&Value) -> bool) -> String {
    let Value::Object(m) = item else { return String::new() };
    for n in names {
        if m.get(*n).map(&ok).unwrap_or(false) {
            return n.to_string();
        }
    }
    for (k, x) in m {
        if let Value::Object(inner) = x {
            for n in names {
                if inner.get(*n).map(&ok).unwrap_or(false) {
                    return format!("{k}.{n}");
                }
            }
        }
    }
    String::new()
}

fn flatten(v: &Value, prefix: &str, depth: usize, out: &mut Vec<(String, String)>) {
    if out.len() >= 40 {
        return;
    }
    match v {
        Value::Object(m) if depth < 2 => {
            for (k, x) in m {
                let p = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                flatten(x, &p, depth + 1, out);
            }
        }
        Value::Array(a) => out.push((prefix.to_string(), format!("[list of {}]", a.len()))),
        Value::Object(_) => out.push((prefix.to_string(), "{…}".into())),
        Value::Null => out.push((prefix.to_string(), "null".into())),
        other => out.push((prefix.to_string(), truncate(&as_text(other).unwrap_or_default(), 80))),
    }
}

pub fn inspect(v: &Value) -> Result<JsonInspect> {
    let mut best = None;
    best_array(v, String::new(), 0, &mut best);
    let (items, count) = best.ok_or_else(|| anyhow!("No list of entries found in this JSON"))?;
    let first = get_path(v, &items).and_then(|a| a.as_array()).and_then(|a| a.iter().find(|x| x.is_object())).cloned().unwrap_or(Value::Null);
    let is_text = |x: &Value| as_text(x).is_some();
    let is_link = |x: &Value| x.as_str().map(|s| s.starts_with("http")).unwrap_or(false);
    let is_date = |x: &Value| parse_date(x).is_some();
    let suggested = JsonMap {
        items: items.clone(),
        title: find_key(&first, &["title", "headline", "full_name", "name", "story_title", "subject"], is_text),
        link: find_key(&first, &["html_url", "web_url", "canonical_url", "permalink", "url", "link", "href", "story_url"], is_link),
        date: find_key(&first, &["published_at", "publishedAt", "published", "pubDate", "date", "created_at", "createdAt", "created_at_i", "updated_at", "timestamp", "time"], is_date),
        summary: find_key(&first, &["description", "summary", "abstract", "excerpt", "snippet", "subtitle", "body", "text", "content"], is_text),
    };
    let mut preview = vec![];
    flatten(&first, "", 0, &mut preview);
    Ok(JsonInspect { suggested, item_count: count, preview })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn src(map: JsonMap) -> SourceDef {
        SourceDef { id: "j".into(), name: "J".into(), kind: "json".into(), url: String::new(), domain_hint: "AI".into(), enabled: true, x: None, y: None, json_map: Some(map) }
    }
    fn m(items: &str, title: &str, link: &str, date: &str, summary: &str) -> JsonMap {
        JsonMap { items: items.into(), title: title.into(), link: link.into(), date: date.into(), summary: summary.into() }
    }

    #[test]
    fn paths_links_dates() {
        let v = json!({"data": {"rows": [{"id": 7, "t": {"en": "Hello"}, "tags": ["a", "b"]}]}});
        assert_eq!(get_path(&v, "data.rows.0.t.en").unwrap(), "Hello");
        assert_eq!(get_path(&v, "data.rows.0.tags.1").unwrap(), "b");
        assert!(get_path(&v, "data.nope").is_none());
        let item = &v["data"]["rows"][0];
        assert_eq!(render_link("https://x.com/p/{id}?l={t.en}", item).as_deref(), Some("https://x.com/p/7?l=Hello"));
        assert_eq!(render_link("https://x.com/{missing}", item), None);
        assert_eq!(parse_date(&json!("2026-11-20T10:00:00Z")), Some(1795168800));
        assert_eq!(parse_date(&json!(1795168800)), Some(1795168800));
        assert_eq!(parse_date(&json!(1795168800000i64)), Some(1795168800));
        assert_eq!(parse_date(&json!("2026-11-20")), Some(1795132800));
        assert_eq!(parse_date(&json!("Fri, 20 Nov 2026 10:00:00 GMT")), Some(1795168800));
        assert!(parse_date(&json!("not a date")).is_none());
    }

    #[test]
    fn parse_with_mapping_and_root_list() {
        let v = json!({"articles": [
            {"title": "A", "url": "https://a.dev/1", "published_at": "2026-11-27T08:00:00Z", "description": "<p>About A</p>"},
            {"title": "No link"},
            {"title": "B", "url": "ftp://bad"}
        ]});
        let items = parse(&v, &src(m("articles", "title", "url", "published_at", "description"))).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].snippet, "About A");
        assert!(items[0].published_at.is_some());
        let root = json!([{"name": "R", "id": "42"}]);
        let items = parse(&root, &src(m("", "name", "https://site.org/r/{id}", "", ""))).unwrap();
        assert_eq!(items[0].url, "https://site.org/r/42");
        assert!(parse(&json!({"x": 1}), &src(m("articles", "title", "url", "", ""))).is_err());
        assert!(parse(&v, &src(m("articles", "nope", "url", "", ""))).is_err());
    }

    #[test]
    fn auto_detect() {
        // Algolia HN-like
        let v = json!({"hits": [{"title": "T", "url": "https://x", "created_at_i": 1795168800, "objectID": "1"}], "nbHits": 1});
        let r = inspect(&v).unwrap();
        assert_eq!((r.suggested.items.as_str(), r.suggested.title.as_str(), r.suggested.link.as_str()), ("hits", "title", "url"));
        assert_eq!(r.suggested.date, "created_at_i");
        // nested fields one level down (HF papers-like) + root array
        let v = json!([{"paper": {"title": "P", "summary": "S"}, "publishedAt": "2026-11-20T00:00:00Z"}]);
        let r = inspect(&v).unwrap();
        assert_eq!((r.suggested.items.as_str(), r.suggested.title.as_str(), r.suggested.summary.as_str(), r.suggested.date.as_str()), ("", "paper.title", "paper.summary", "publishedAt"));
        assert!(r.preview.iter().any(|(k, _)| k == "paper.title"));
        assert!(inspect(&json!({"a": 1})).is_err());
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;

    /// Network test: `cargo test --no-default-features live_json -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_json() {
        let http = crate::sources::http_client();
        for url in [
            "https://hn.algolia.com/api/v1/search_by_date?query=robot&tags=story&hitsPerPage=10",
            "https://api.github.com/search/repositories?q=topic:robotics+created:%3E{since}&sort=stars&order=desc&per_page=10",
            "https://dev.to/api/articles?tag=robotics&per_page=10",
        ] {
            let resp = http.get(crate::sources::expand_url(url)).header("Accept", "application/json").send().await.unwrap();
            let v: Value = resp.json().await.unwrap();
            let r = inspect(&v).unwrap();
            let s = SourceDef { id: "t".into(), name: "T".into(), kind: "json".into(), url: url.into(), domain_hint: "AI".into(), enabled: true, x: None, y: None, json_map: Some(r.suggested.clone()) };
            let items = parse(&v, &s).unwrap();
            println!("{url}\n  suggested={:?}\n  items={} first={:?} date={:?}\n", r.suggested, items.len(), items.first().map(|i| &i.title), items.first().and_then(|i| i.published_at));
            assert!(!items.is_empty(), "no items via auto-detect for {url}");
            assert!(!items[0].url.contains("api.github.com"), "picked an API link instead of the web page");
        }
    }
}
