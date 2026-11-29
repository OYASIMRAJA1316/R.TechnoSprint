//! Fast grouping with embeddings (Settings → Refresh → Fast / Hybrid).
//! Articles are turned into vectors by a small local embedding model (Ollama `/api/embed`), then:
//! - domain: similarity-weighted vote of the 10 nearest already-grouped articles + similarity to
//!   each domain's description (so new domains work before they have articles); "Other" works the same;
//! - topic: nearest existing topic if as close as that topic's own members are; similar leftovers
//!   are clustered into new topics named by their most distinctive title words.
//! Benchmarked on the user's data (2026-11-28): embeddinggemma agreed with the AI's domains 74% of the
//! time, 82% on the 70% most confident articles, at ~40 articles/s.
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

pub const DEFAULT_MODEL: &str = "embeddinggemma";
pub const DEFAULT_BASE: &str = "http://localhost:11434";
pub const MODELS: [&str; 4] = ["embeddinggemma", "qwen3-embedding:0.6b", "nomic-embed-text", "all-minilm"];

pub struct Embedder {
    http: reqwest::Client,
    base: String,
    pub model: String,
}

/// Task prefix each model expects for clustering/classification (same as the benchmark).
pub fn prefix(model: &str) -> &'static str {
    let m = model.to_lowercase();
    if m.contains("nomic") {
        "clustering: "
    } else if m.contains("embeddinggemma") {
        "task: clustering | query: "
    } else if m.contains("qwen3-embedding") {
        "Instruct: Identify the technical field and topic of this news article, paper or repository\nQuery: "
    } else {
        ""
    }
}

pub fn item_text(title: &str, snippet: &str) -> String {
    let t = format!("{}. {}", title.trim(), snippet.trim());
    t.chars().take(1000).collect()
}

fn normalize(mut v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
    v
}

pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

impl Embedder {
    pub fn new(http: reqwest::Client, base: &str, model: &str) -> Self {
        Self { http, base: base.trim_end_matches('/').trim_end_matches("/v1").to_string(), model: model.trim().to_string() }
    }

    /// Embeds texts (prefix added here), in batches of 64; vectors are L2-normalised.
    pub async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let p = prefix(&self.model);
        let mut out = Vec::with_capacity(texts.len());
        for chunk in texts.chunks(64) {
            let input: Vec<String> = chunk.iter().map(|t| format!("{p}{t}")).collect();
            let resp = self
                .http
                .post(format!("{}/api/embed", self.base))
                .timeout(Duration::from_secs(300))
                .json(&json!({"model": self.model, "input": input}))
                .send()
                .await
                .map_err(|e| {
                    if e.is_connect() {
                        anyhow!("can't reach the embedding server at {} (is Ollama running?)", self.base)
                    } else {
                        anyhow!("embedding request failed: {e}")
                    }
                })?;
            let status = resp.status().as_u16();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if status != 200 {
                let msg = v["error"].as_str().unwrap_or("unknown error");
                return Err(if status == 404 || msg.contains("not found") {
                    anyhow!("embedding model '{}' is not installed. Run: ollama pull {}", self.model, self.model)
                } else {
                    anyhow!("embedding server error {status}: {msg}")
                });
            }
            let arr = v["embeddings"].as_array().ok_or_else(|| anyhow!("embedding server returned no vectors"))?;
            for e in arr {
                let vec: Vec<f32> = e.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect()).unwrap_or_default();
                if vec.is_empty() {
                    return Err(anyhow!("embedding server returned an empty vector"));
                }
                out.push(normalize(vec));
            }
        }
        Ok(out)
    }
}

// ---------- domain ----------

/// Weight of the source's own domain (chosen by the user when adding the source).
/// Tuned on a replay of real data (2026-11-28): 0 → 48%/75%, 2 → 55%/77%, 6 → 90%/80%, 10 → 90%/79%
/// agreement with the AI (recent Statistics-heavy sample / spread sample).
pub const HINT_WEIGHT: f32 = 6.0;

/// (domain, confidence 0–1). `refs` = (vector, domain) of already-grouped articles; `protos` =
/// (domain name, description vector); `hint` = the source's domain.
/// Score = kNN similarities (k=10) + 2 × description similarity + `hint_w` for the source's domain.
pub fn classify_domain(v: &[f32], refs: &[(&[f32], &str)], protos: &[(String, Vec<f32>)], hint: Option<&str>, hint_w: f32) -> (String, f32) {
    let mut sims: Vec<(f32, &str)> = refs.iter().map(|(r, d)| (dot(v, r), *d)).collect();
    sims.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut score: HashMap<String, f32> = HashMap::new();
    for (s, d) in sims.into_iter().take(10) {
        *score.entry(d.to_string()).or_default() += s.max(0.0);
    }
    for (name, p) in protos {
        *score.entry(name.clone()).or_default() += 2.0 * dot(v, p).max(0.0);
    }
    if let Some(h) = hint.filter(|h| protos.iter().any(|(n, _)| n == h)) {
        *score.entry(h.to_string()).or_default() += hint_w;
    }
    let total: f32 = score.values().sum();
    match score.into_iter().max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)) {
        Some((d, s)) if total > 0.0 => (d, s / total),
        _ => ("Other".into(), 0.0),
    }
}

// ---------- topics ----------

pub struct TopicCentroid {
    pub id: i64,
    pub domain: String,
    pub centroid: Vec<f32>,
    /// Mean similarity of the topic's own members to its centroid.
    pub cohesion: f32,
}

pub fn centroid(vs: &[&[f32]]) -> Vec<f32> {
    let dim = vs[0].len();
    let mut c = vec![0.0f32; dim];
    for v in vs {
        for (i, x) in v.iter().enumerate() {
            c[i] += x;
        }
    }
    normalize(c)
}

pub fn build_centroid(id: i64, domain: &str, members: &[&[f32]]) -> Option<TopicCentroid> {
    if members.len() < 2 {
        return None;
    }
    let c = centroid(members);
    let cohesion = members.iter().map(|m| dot(m, &c)).sum::<f32>() / members.len() as f32;
    Some(TopicCentroid { id, domain: domain.into(), centroid: c, cohesion })
}

/// Nearest topic (same domain preferred) if the article is about as close as the topic's members.
pub fn match_topic(v: &[f32], domain: &str, topics: &[TopicCentroid]) -> Option<(i64, f32)> {
    let ok = |t: &&TopicCentroid| dot(v, &t.centroid) >= (t.cohesion - 0.05).max(0.35);
    let best = |pool: Vec<&TopicCentroid>| {
        pool.into_iter().filter(ok).map(|t| (t.id, dot(v, &t.centroid))).max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    };
    best(topics.iter().filter(|t| t.domain == domain).collect()).or_else(|| best(topics.iter().collect()))
}

/// Similarity threshold and topic-size cap for Fast grouping when no topics exist yet (first refresh
/// without an AI). The normal threshold comes from existing topics' cohesion; without any, a loose
/// 0.7 merged 137 of 150 first-refresh articles into one topic, so the first refresh is stricter.
pub const COLD_THRESH: f32 = 0.8;
pub const COLD_MAX_SIZE: usize = 15;

/// Greedy clustering of leftovers: join the closest cluster whose centroid is within `thresh` and
/// that has fewer than `max_size` members. Returns clusters of 2+ article indexes.
pub fn cluster(vs: &[&[f32]], thresh: f32, max_size: usize) -> Vec<Vec<usize>> {
    let mut clusters: Vec<(Vec<usize>, Vec<f32>)> = vec![];
    for (i, v) in vs.iter().enumerate() {
        let best = clusters
            .iter()
            .enumerate()
            .filter(|(_, (m, _))| m.len() < max_size)
            .map(|(k, (_, c))| (k, dot(v, c)))
            .filter(|(_, s)| *s >= thresh)
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        match best {
            Some((k, _)) => {
                clusters[k].0.push(i);
                let members: Vec<&[f32]> = clusters[k].0.iter().map(|&j| vs[j]).collect();
                clusters[k].1 = centroid(&members);
            }
            None => clusters.push((vec![i], v.to_vec())),
        }
    }
    clusters.into_iter().map(|(m, _)| m).filter(|m| m.len() >= 2).collect()
}

const STOP: &[&str] = &[
    "the", "and", "for", "with", "from", "into", "that", "this", "these", "those", "are", "was", "were", "will", "can", "how", "why",
    "what", "when", "new", "via", "using", "based", "towards", "toward", "its", "our", "your", "their", "you", "not", "but", "all",
    "has", "have", "more", "than", "over", "under", "about", "after", "before", "between", "through", "out", "now", "just", "one",
    "two", "first", "make", "makes", "made", "use", "uses", "used", "into", "onto", "per", "via", "vs", "says", "say", "said",
    "news", "update", "updates", "launches", "launch", "introducing", "introduces", "announces", "paper", "study", "approach",
    "method", "methods", "framework", "towards", "large", "learning", "model", "models", "data", "system", "systems", "show", "hn",
];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .map(|w| w.trim_matches('-').to_string())
        .filter(|w| w.len() >= 3 && !w.chars().all(|c| c.is_ascii_digit()) && !STOP.contains(&w.as_str()))
        .collect()
}

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            if w.len() <= 4 && w.chars().all(|c| c.is_ascii_alphanumeric()) && w.chars().any(|c| c.is_ascii_digit()) {
                w.to_uppercase()
            } else {
                let mut cs = w.chars();
                cs.next().map(|f| f.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Name for a new topic: the most distinctive two-word phrase in the cluster's titles
/// (used by 2+ of them), else the two most distinctive words (TF-IDF against all titles).
pub fn keyword_name(cluster_titles: &[String], corpus_titles: &[String]) -> String {
    let n = corpus_titles.len().max(1) as f32;
    let mut df: HashMap<String, usize> = HashMap::new();
    for t in corpus_titles {
        let mut seen = std::collections::HashSet::new();
        let ws = words(t);
        for w in ws.iter().cloned().chain(ws.windows(2).map(|p| format!("{} {}", p[0], p[1]))) {
            if seen.insert(w.clone()) {
                *df.entry(w).or_default() += 1;
            }
        }
    }
    let mut cf: HashMap<String, usize> = HashMap::new();
    for t in cluster_titles {
        let mut seen = std::collections::HashSet::new();
        let ws = words(t);
        for w in ws.iter().cloned().chain(ws.windows(2).map(|p| format!("{} {}", p[0], p[1]))) {
            if seen.insert(w.clone()) {
                *cf.entry(w).or_default() += 1;
            }
        }
    }
    let score = |w: &str, c: usize| c as f32 * (n / (*df.get(w).unwrap_or(&0) as f32 + 1.0)).ln().max(0.1);
    let mut grams: Vec<(f32, &String)> = cf.iter().filter(|(w, c)| w.contains(' ') && **c >= 2).map(|(w, c)| (score(w, *c), w)).collect();
    grams.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(b.1)));
    if let Some((_, g)) = grams.first() {
        return title_case(g);
    }
    let mut uni: Vec<(f32, &String)> = cf.iter().filter(|(w, _)| !w.contains(' ')).map(|(w, c)| (score(w, *c), w)).collect();
    uni.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(b.1)));
    let picked: Vec<&str> = uni.iter().take(2).map(|(_, w)| w.as_str()).collect();
    if picked.is_empty() {
        "New Topic".into()
    } else {
        title_case(&picked.join(" "))
    }
}

// ---------- summary & importance ----------

/// First sentence of the feed text (max 25 words), else the title.
pub fn first_sentence(snippet: &str, title: &str) -> String {
    let s = snippet.trim();
    let s = s.strip_prefix('[').and_then(|r| r.split_once(']')).map(|(_, rest)| rest.trim()).unwrap_or(s); // drop "[HF upvotes: 3]"
    if s.is_empty() || s.starts_with("Hacker News story") {
        return title.trim().to_string();
    }
    let end = s.find(". ").map(|i| i + 1).unwrap_or(s.len());
    let words: Vec<&str> = s[..end].split_whitespace().collect();
    let mut out = words.iter().take(25).cloned().collect::<Vec<_>>().join(" ");
    if words.len() > 25 {
        out.push('…');
    }
    out
}

/// 1–5 from simple signals: GitHub stars, Hacker News points, HF upvotes.
pub fn importance(title: &str, snippet: &str) -> i64 {
    let num_after = |s: &str, key: &str| -> Option<i64> {
        let i = s.find(key)? + key.len();
        s[i..].trim_start().chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok()
    };
    let signal = num_after(title, "(★")
        .or_else(|| num_after(snippet, "Hacker News story,"))
        .or_else(|| num_after(snippet, "[HF upvotes:"));
    match signal {
        Some(n) if n >= 500 => 5,
        Some(n) if n >= 100 => 4,
        Some(n) if n >= 20 => 3,
        Some(_) => 2,
        None => 3,
    }
}

pub fn to_blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

pub fn from_blob(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(xs: &[f32]) -> Vec<f32> {
        normalize(xs.to_vec())
    }

    #[test]
    fn domain_vote_and_cold_start() {
        let a = v(&[1.0, 0.0, 0.0]);
        let b = v(&[0.0, 1.0, 0.0]);
        let refs_owned = vec![(v(&[0.9, 0.1, 0.0]), "Robotics"), (v(&[0.95, 0.05, 0.0]), "Robotics"), (v(&[0.1, 0.9, 0.0]), "AI")];
        let refs: Vec<(&[f32], &str)> = refs_owned.iter().map(|(x, d)| (x.as_slice(), *d)).collect();
        let protos = vec![("Robotics".to_string(), a.clone()), ("AI".to_string(), b.clone()), ("Statistics".to_string(), v(&[0.0, 0.0, 1.0]))];
        assert_eq!(classify_domain(&v(&[1.0, 0.05, 0.0]), &refs, &protos, None, 0.0).0, "Robotics");
        assert_eq!(classify_domain(&v(&[0.05, 1.0, 0.0]), &refs, &protos, None, 0.0).0, "AI");
        // a new domain with no articles yet still wins through its description
        let (d, conf) = classify_domain(&v(&[0.0, 0.05, 1.0]), &refs, &protos, None, 0.0);
        assert_eq!(d, "Statistics");
        assert!(conf > 0.4);
        // the source's domain tips an ambiguous article; an unknown hint is ignored
        let amb = v(&[0.6, 0.6, 0.5]);
        assert_eq!(classify_domain(&amb, &refs, &protos, Some("Statistics"), 2.0).0, "Statistics");
        assert_ne!(classify_domain(&amb, &refs, &protos, Some("Nope"), 2.0).0, "Nope");
    }

    #[test]
    fn topics_clusters_names() {
        let m1 = v(&[1.0, 0.1, 0.0]);
        let m2 = v(&[1.0, 0.0, 0.1]);
        let t = build_centroid(7, "Robotics", &[&m1, &m2]).unwrap();
        assert!(t.cohesion > 0.95);
        assert_eq!(match_topic(&v(&[1.0, 0.05, 0.05]), "Robotics", &[t]).map(|x| x.0), Some(7));
        let t = build_centroid(7, "Robotics", &[&m1, &m2]).unwrap();
        assert!(match_topic(&v(&[0.0, 1.0, 0.0]), "Robotics", &[t]).is_none());
        assert!(build_centroid(1, "x", &[&m1]).is_none());
        let xs = [v(&[1.0, 0.0]), v(&[0.98, 0.1]), v(&[0.0, 1.0]), v(&[0.1, 0.99]), v(&[0.7, 0.7])];
        let refs: Vec<&[f32]> = xs.iter().map(|x| x.as_slice()).collect();
        let cl = cluster(&refs, 0.95, usize::MAX);
        assert_eq!(cl.len(), 2);
        // size cap: 6 near-identical vectors with a cap of 3 → two clusters of 3
        let same: Vec<Vec<f32>> = (0..6).map(|k| v(&[1.0, 0.001 * k as f32])).collect();
        let sr: Vec<&[f32]> = same.iter().map(|x| x.as_slice()).collect();
        let capped = cluster(&sr, 0.9, 3);
        assert_eq!(capped.iter().map(|c| c.len()).collect::<Vec<_>>(), vec![3, 3]);
        let corpus: Vec<String> = ["Smart grid battery storage plan", "Smart grid outage in Texas", "New humanoid robot hands", "LLM agents for code", "Battery recycling plant"]
            .iter().map(|s| s.to_string()).collect();
        assert_eq!(keyword_name(&corpus[..2].to_vec(), &corpus), "Smart Grid");
        assert_eq!(first_sentence("First part here. Second part.", "T"), "First part here.");
        assert_eq!(first_sentence("[HF upvotes: 3] We propose X. More.", "T"), "We propose X.");
        assert_eq!(first_sentence("Hacker News story, 50 points.", "The title"), "The title");
        assert_eq!(importance("repo/x (★812)", ""), 5);
        assert_eq!(importance("t", "Hacker News story, 120 points. Discussion"), 4);
        assert_eq!(importance("t", "plain"), 3);
        assert_eq!(from_blob(&to_blob(&[1.5, -2.0])), vec![1.5, -2.0]);
        assert_eq!(prefix("embeddinggemma:latest"), "task: clustering | query: ");
    }
}
