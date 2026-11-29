//! Reads an article or repo link into plain text for the explainer.
//! Works the same for every AI provider (local models and free Gemini cannot browse).
//! - github.com/{owner}/{repo}… → README via the GitHub API
//! - arxiv.org/pdf/{id}       → the abstract page
//! - other web pages          → main text (scripts, styles, nav, header, footer removed)
//! Anything that fails returns empty text plus a note, and the explainer falls back to title + snippet.
use crate::sources::truncate;
use anyhow::{anyhow, Result};
use std::time::Duration;

pub const MAX_CHARS: usize = 15_000;

#[derive(Debug, Clone, Default)]
pub struct PageText {
    /// "web page" | "GitHub README" | "arXiv abstract page" | "snippet only"
    pub kind: String,
    pub text: String,
    pub note: Option<String>,
}

/// (owner, repo) for github.com repository URLs.
pub fn github_repo(url: &str) -> Option<(String, String)> {
    let rest = url.split("github.com/").nth(1)?;
    let mut parts = rest.split(['/', '?', '#']).filter(|p| !p.is_empty());
    let owner = parts.next()?.to_string();
    let repo = parts.next()?.trim_end_matches(".git").to_string();
    if ["orgs", "topics", "search", "collections", "sponsors", "features"].contains(&owner.as_str()) {
        return None;
    }
    Some((owner, repo))
}

/// arxiv.org/pdf/2611.01234v2(.pdf) → arxiv.org/abs/2611.01234v2
pub fn arxiv_abs(url: &str) -> Option<String> {
    if !url.contains("arxiv.org/pdf/") {
        return None;
    }
    Some(url.replace("arxiv.org/pdf/", "arxiv.org/abs/").trim_end_matches(".pdf").to_string())
}

/// Remove every `<tag …>…</tag>` block (case-insensitive) from the HTML.
fn drop_blocks(html: &str, tag: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let (open, close) = (format!("<{tag}"), format!("</{tag}>"));
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while let Some(s) = lower[i..].find(&open).map(|p| p + i) {
        // make sure it is the tag, not a prefix (e.g. <header vs <head)
        let next = lower.as_bytes().get(s + open.len()).copied().unwrap_or(b'>');
        if !(next == b' ' || next == b'>' || next == b'\n' || next == b'\t' || next == b'/') {
            out.push_str(&html[i..s + open.len()]);
            i = s + open.len();
            continue;
        }
        out.push_str(&html[i..s]);
        match lower[s..].find(&close) {
            Some(e) => i = s + e + close.len(),
            None => return out,
        }
    }
    out.push_str(&html[i..]);
    out
}

/// Inner HTML of the first `<tag …>…</tag>` if present.
fn first_block<'a>(html: &'a str, tag: &str) -> Option<&'a str> {
    let lower = html.to_ascii_lowercase();
    let s = lower.find(&format!("<{tag}"))?;
    let body_start = s + lower[s..].find('>')? + 1;
    let e = lower[body_start..].rfind(&format!("</{tag}>"))? + body_start;
    Some(&html[body_start..e])
}

fn decode_entities(s: &str) -> String {
    let t = s
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&rsquo;", "'")
        .replace("&lsquo;", "'")
        .replace("&ldquo;", "\"")
        .replace("&rdquo;", "\"")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&hellip;", "…");
    // Numeric entities: &#8217; and &#x2019;
    let mut out = String::with_capacity(t.len());
    let mut rest = t.as_str();
    while let Some(p) = rest.find("&#") {
        out.push_str(&rest[..p]);
        let after = &rest[p + 2..];
        let end = after.find(';').filter(|e| *e <= 7);
        let code = end.and_then(|e| {
            let num = &after[..e];
            if let Some(hex) = num.strip_prefix(['x', 'X']) { u32::from_str_radix(hex, 16).ok() } else { num.parse::<u32>().ok() }
        });
        match (end, code.and_then(char::from_u32)) {
            (Some(e), Some(ch)) => {
                out.push(ch);
                rest = &after[e + 1..];
            }
            _ => {
                out.push_str("&#");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace("&amp;", "&")
}

/// Remove `<!-- … -->` comments.
fn drop_comments(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(s) = rest.find("<!--") {
        out.push_str(&rest[..s]);
        match rest[s..].find("-->") {
            Some(e) => rest = &rest[s + e + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// HTML → readable text: drops non-content blocks, prefers <article>/<main>, keeps paragraph breaks.
pub fn html_to_text(html: &str) -> (Option<String>, String) {
    let title = first_block(html, "title").map(|t| decode_entities(t.trim()));
    let mut h = drop_comments(html);
    for tag in ["script", "style", "noscript", "svg", "nav", "header", "footer", "aside", "form", "button", "iframe"] {
        h = drop_blocks(&h, tag);
    }
    let body = first_block(&h, "article").or_else(|| first_block(&h, "main")).or_else(|| first_block(&h, "body")).unwrap_or(&h).to_string();
    // Block-level tags become line breaks so paragraphs survive.
    let mut marked = body;
    for t in ["</p>", "<br", "</h1>", "</h2>", "</h3>", "</h4>", "</li>", "</tr>", "</div>", "</section>", "</blockquote>", "</pre>"] {
        marked = marked.replace(t, &format!("\n{t}")).replace(&t.to_uppercase(), &format!("\n{t}"));
    }
    let mut out = String::with_capacity(marked.len() / 2);
    let mut in_tag = false;
    for ch in marked.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let text = decode_entities(&out);
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| l.len() > 1)
        .collect();
    (title, lines.join("\n"))
}

/// An error and all its causes, e.g. "error sending request for url (…): operation timed out".
/// reqwest's own message hides the cause (timeout, DNS, TLS…), so the chain is shown to the user.
pub fn error_chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut src = e.source();
    while let Some(s) = src {
        let m = s.to_string();
        if !m.is_empty() && !out.contains(&m) {
            out.push_str(": ");
            out.push_str(&m);
        }
        src = s.source();
    }
    out
}

/// Server answers worth one more try (busy or temporarily down).
fn retryable_status(code: u16) -> bool {
    matches!(code, 429 | 500 | 502 | 503 | 504)
}

/// GET with one retry after a short pause, for temporary network or server failures.
async fn get_text(http: &reqwest::Client, url: &str, accept: &str) -> Result<(String, String)> {
    let mut attempt = 0;
    let resp = loop {
        attempt += 1;
        let res = http.get(url).timeout(Duration::from_secs(25)).header("Accept", accept).send().await;
        let retry = match &res {
            Err(_) => true,
            Ok(r) => retryable_status(r.status().as_u16()),
        };
        if attempt < 2 && retry {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            continue;
        }
        break res.map_err(|e| anyhow!("could not open the link after 2 tries: {}", error_chain(&e)))?;
    };
    let status = resp.status();
    if !status.is_success() {
        return Err(anyhow!("the site answered HTTP {}", status.as_u16()));
    }
    let ctype = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    if ctype.contains("pdf") {
        return Err(anyhow!("the link is a PDF, which this version cannot read"));
    }
    let bytes = resp.bytes().await?;
    if bytes.len() > 6_000_000 {
        return Err(anyhow!("the page is too large to read"));
    }
    Ok((ctype, String::from_utf8_lossy(&bytes).into_owned()))
}

pub async fn read(http: &reqwest::Client, url: &str) -> PageText {
    match read_inner(http, url).await {
        Ok(p) => p,
        Err(e) => PageText { kind: "snippet only".into(), text: String::new(), note: Some(e.to_string()) },
    }
}

async fn read_inner(http: &reqwest::Client, url: &str) -> Result<PageText> {
    if let Some((owner, repo)) = github_repo(url) {
        let api = format!("https://api.github.com/repos/{owner}/{repo}/readme");
        if let Ok((_, md)) = get_text(http, &api, "application/vnd.github.raw").await {
            return Ok(PageText { kind: "GitHub README".into(), text: truncate(md.trim(), MAX_CHARS), note: None });
        }
    }
    let (target, kind) = match arxiv_abs(url) {
        Some(abs) => (abs, "arXiv abstract page"),
        None => (url.to_string(), "web page"),
    };
    let (ctype, body) = get_text(http, &target, "text/html,application/xhtml+xml,text/plain;q=0.8").await?;
    let text = if ctype.contains("html") || body.trim_start().starts_with('<') {
        let (title, t) = html_to_text(&body);
        match title {
            Some(ti) if !t.starts_with(&ti) => format!("{ti}\n{t}"),
            _ => t,
        }
    } else {
        body
    };
    if text.trim().len() < 200 {
        return Err(anyhow!("the page had almost no readable text (it may need JavaScript or a login)"));
    }
    Ok(PageText { kind: kind.into(), text: truncate(&text, MAX_CHARS), note: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_chain_and_retry_codes() {
        #[derive(Debug)]
        struct Outer(std::io::Error);
        impl std::fmt::Display for Outer {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "error sending request") }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> { Some(&self.0) }
        }
        let e = Outer(std::io::Error::new(std::io::ErrorKind::TimedOut, "operation timed out"));
        assert_eq!(error_chain(&e), "error sending request: operation timed out");
        assert!(retryable_status(503) && retryable_status(429));
        assert!(!retryable_status(404) && !retryable_status(403));
    }

    #[test]
    fn url_helpers() {
        assert_eq!(github_repo("https://github.com/google-deepmind/mujoco/tree/main/doc"), Some(("google-deepmind".into(), "mujoco".into())));
        assert_eq!(github_repo("https://github.com/topics/robotics"), None);
        assert_eq!(github_repo("https://example.com/a"), None);
        assert_eq!(arxiv_abs("https://arxiv.org/pdf/2611.01234v2.pdf").as_deref(), Some("https://arxiv.org/abs/2611.01234v2"));
        assert_eq!(arxiv_abs("https://arxiv.org/abs/2611.01234"), None);
    }

    #[test]
    fn html_main_text() {
        let html = r#"<html><head><title>New &amp; Fast Robot</title><style>.a{}</style><script>var x=1;</script></head>
        <body><header>Site menu</header><nav><a>Home</a></nav>
        <article><h1>New Robot</h1><p>It walks <b>fast</b>.</p><p>Second&nbsp;para.</p></article>
        <footer>© footer</footer></body></html>"#;
        let (title, text) = html_to_text(html);
        assert_eq!(title.as_deref(), Some("New & Fast Robot"));
        assert!(text.contains("New Robot") && text.contains("It walks fast .") && text.contains("Second para."));
        assert!(!text.contains("Site menu") && !text.contains("Home") && !text.contains("footer") && !text.contains("var x"));
        // <header> must not swallow <head>-prefixed tags wrongly
        assert!(drop_blocks("<headline>keep</headline><header>x</header>", "header").contains("keep"));
        assert_eq!(decode_entities("Apptronik&#8217;s &#x2014; A&amp;B &#bad;"), "Apptronik\u{2019}s \u{2014} A&B &#bad;");
        assert_eq!(drop_comments("a<!-- x -->b<!--y-->c"), "abc");
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;

    /// Network test: `cargo test --no-default-features live_read -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_read() {
        let http = crate::sources::http_client();
        for url in [
            "https://github.com/google-deepmind/mujoco",
            "https://arxiv.org/pdf/1706.03762",
            "https://www.therobotreport.com/gxo-doubling-down-on-robotics-in-2027/",
        ] {
            let p = read(&http, url).await;
            println!("{url}\n  kind={} chars={} note={:?}\n  start: {}\n", p.kind, p.text.len(), p.note, truncate(&p.text.replace('\n', " | "), 160));
            assert!(!p.text.is_empty(), "nothing read from {url}");
        }
    }
}
