//! Near-duplicate detection: the same story from several sources becomes one "story" with a main
//! copy (shown in the feed) and duplicates (shown under "+N sources").
//!
//! Thresholds were measured on real data (400 recent articles, embeddinggemma, 2026-12-02):
//! embedding similarity >= 0.95 caught only true duplicates, but at 0.90 most pairs were different
//! papers on similar subjects. So a pair needs a close title match, or a very high embedding
//! similarity together with a partial title match, and both copies must come from different sources
//! within a few days.
use std::collections::{HashMap, HashSet};

/// Only articles published within this many days of each other can be duplicates.
pub const WINDOW_DAYS: i64 = 5;
/// Word overlap (Jaccard) of the normalised titles that alone makes a duplicate.
pub const TITLE_SAME: f32 = 0.7;
/// Embedding similarity that makes a duplicate together with `TITLE_WITH_VEC` word overlap.
pub const VEC_SAME: f32 = 0.93;
pub const TITLE_WITH_VEC: f32 = 0.4;

const STOP: &[&str] = &["the", "a", "an", "of", "to", "in", "on", "for", "and", "with", "is", "at", "by", "as", "its", "from", "how", "new"];

/// One article considered for de-duplication.
#[derive(Debug, Clone)]
pub struct Cand {
    pub id: i64,
    pub source: String,
    pub url: String,
    pub title: String,
    /// Published (or fetched) time, Unix seconds.
    pub ts: i64,
    pub snippet_len: usize,
    /// The user said "Not a duplicate": never merged again.
    pub not_dup: bool,
}

/// Title words for comparison: lower case, without a trailing " - Publisher" / " | Publisher"
/// (news aggregators append it), without very common words.
pub fn title_words(title: &str) -> HashSet<String> {
    let mut t = title.trim().to_string();
    for sep in [" - ", " | ", " — ", " – "] {
        if let Some(pos) = t.rfind(sep) {
            let tail = &t[pos + sep.len()..];
            // A publisher name is short; keep long tails (they are part of the title).
            if !tail.is_empty() && tail.split_whitespace().count() <= 5 && pos > 0 {
                t.truncate(pos);
            }
        }
    }
    t.to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|w| w.len() >= 2 && !STOP.contains(w))
        .map(String::from)
        .collect()
}

/// Jaccard overlap of two word sets; 0 when either title has fewer than 3 words (too short to judge).
pub fn overlap(a: &HashSet<String>, b: &HashSet<String>) -> f32 {
    if a.len() < 3 || b.len() < 3 {
        return if !a.is_empty() && a == b { 1.0 } else { 0.0 };
    }
    let inter = a.intersection(b).count() as f32;
    let union = a.union(b).count() as f32;
    inter / union
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let (mut d, mut na, mut nb) = (0f32, 0f32, 0f32);
    for (x, y) in a.iter().zip(b) {
        d += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 { 0.0 } else { d / (na.sqrt() * nb.sqrt()) }
}

/// Where the article really comes from. A Google News feed mixes many publishers, so for its links
/// the publisher named at the end of the title (" - Reuters") is the source; otherwise the feed.
pub fn origin(c: &Cand) -> String {
    if c.url.contains("news.google.com") {
        if let Some(pos) = c.title.rfind(" - ") {
            let tail = c.title[pos + 3..].trim();
            if !tail.is_empty() && tail.split_whitespace().count() <= 6 {
                return format!("publisher:{}", tail.to_lowercase());
            }
        }
    }
    c.source.clone()
}

/// Same story? Different sources, close in time, and similar titles (or very similar meaning).
pub fn is_dup(a: &Cand, wa: &HashSet<String>, va: Option<&[f32]>, b: &Cand, wb: &HashSet<String>, vb: Option<&[f32]>) -> bool {
    if a.not_dup || b.not_dup || origin(a) == origin(b) || (a.ts - b.ts).abs() > WINDOW_DAYS * 86400 {
        return false;
    }
    let o = overlap(wa, wb);
    if o >= TITLE_SAME {
        return true;
    }
    match (va, vb) {
        (Some(x), Some(y)) => o >= TITLE_WITH_VEC && cosine(x, y) >= VEC_SAME,
        _ => false,
    }
}

/// Which copy is shown: a publisher's own link over Google News (its links can't be read by Explain),
/// then the longer summary, then the earlier one.
pub fn better_main(a: &Cand, b: &Cand) -> bool {
    let gn = |c: &Cand| c.url.contains("news.google.com");
    (!gn(a), a.snippet_len, -a.ts, -a.id) > (!gn(b), b.snippet_len, -b.ts, -b.id)
}

/// Groups articles into stories. Only pairs that involve at least one of `new_ids` are compared
/// (`None` = compare all, for a one-time pass over existing data). `links` are existing
/// (duplicate, main) pairs, so a new copy joins its whole story. Returns (main, [duplicates]) for
/// every story with 2+ copies.
pub fn stories(cands: &[Cand], new_ids: Option<&HashSet<i64>>, vecs: &HashMap<i64, Vec<f32>>, links: &[(i64, i64)]) -> Vec<(i64, Vec<i64>)> {
    let mut cands: Vec<&Cand> = cands.iter().collect();
    cands.sort_by_key(|c| (c.ts, c.id));
    let words: Vec<HashSet<String>> = cands.iter().map(|c| title_words(&c.title)).collect();
    let n = cands.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut Vec<usize>, i: usize) -> usize {
        let mut r = i;
        while p[r] != r {
            r = p[r];
        }
        let mut i = i;
        while p[i] != r {
            let next = p[i];
            p[i] = r;
            i = next;
        }
        r
    }
    let is_new = |c: &Cand| new_ids.map_or(true, |s| s.contains(&c.id));
    let pos: HashMap<i64, usize> = cands.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
    for (d, m) in links {
        if let (Some(&i), Some(&j)) = (pos.get(d), pos.get(m)) {
            let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
            if ri != rj {
                parent[ri] = rj;
            }
        }
    }
    for i in 0..n {
        for j in (i + 1)..n {
            // sorted by time: later articles are only further away
            if cands[j].ts - cands[i].ts > WINDOW_DAYS * 86400 {
                break;
            }
            if !is_new(cands[i]) && !is_new(cands[j]) {
                continue;
            }
            let (vi, vj) = (vecs.get(&cands[i].id).map(|v| v.as_slice()), vecs.get(&cands[j].id).map(|v| v.as_slice()));
            if is_dup(cands[i], &words[i], vi, cands[j], &words[j], vj) {
                let (ri, rj) = (find(&mut parent, i), find(&mut parent, j));
                if ri != rj {
                    parent[ri] = rj;
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..n {
        let r = find(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    let mut out = vec![];
    for (_, members) in groups.into_iter().filter(|(_, m)| m.len() >= 2) {
        let mut main = members[0];
        for &m in &members[1..] {
            if better_main(cands[m], cands[main]) {
                main = m;
            }
        }
        let mut dups: Vec<i64> = members.iter().filter(|&&m| m != main).map(|&m| cands[m].id).collect();
        dups.sort_unstable();
        out.push((cands[main].id, dups));
    }
    out.sort_by_key(|(m, _)| *m);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: i64, source: &str, url: &str, title: &str, day: i64, snip: usize) -> Cand {
        Cand { id, source: source.into(), url: url.into(), title: title.into(), ts: 1_800_000_000 + day * 86400, snippet_len: snip, not_dup: false }
    }

    #[test]
    fn publisher_suffix_is_removed_and_titles_match() {
        let a = title_words("FCC should focus on robot security, not country of origin");
        let b = title_words("FCC should focus on robot security, not country of origin - The Robot Report");
        assert_eq!(a, b);
        assert!(overlap(&a, &b) > 0.99);
        // A long tail after " - " is part of the title, not a publisher
        let long = title_words("Robots - a very long subtitle that explains the whole story here");
        assert!(long.contains("subtitle"));
    }

    #[test]
    fn stories_merge_same_story_and_prefer_publisher() {
        let cands = vec![
            c(1, "Google News: humanoids", "https://news.google.com/rss/articles/X", "Agile Robots raises $500M to increase production capacity - The Robot Report", 0, 40),
            c(2, "The Robot Report", "https://www.therobotreport.com/agile", "Agile Robots raises $500M to increase production capacity", 0, 30),
            c(3, "arXiv cs.RO", "https://arxiv.org/abs/1", "Learning dexterous manipulation with tactile feedback", 0, 200),
            c(4, "arXiv cs.LG", "https://arxiv.org/abs/2", "Learning locomotion policies from video demonstrations", 0, 200),
            // same title, same source → not merged
            c(5, "The Robot Report", "https://www.therobotreport.com/agile-2", "Agile Robots raises $500M to increase production capacity", 0, 30),
            // same title, 10 days later → not merged
            c(6, "IEEE Spectrum", "https://spectrum.ieee.org/agile", "Agile Robots raises $500M to increase production capacity", 10, 30),
        ];
        let s = stories(&cands, None, &HashMap::new(), &[]);
        assert_eq!(s.len(), 1);
        let (main, dups) = &s[0];
        assert_eq!(*main, 2, "the publisher's copy is the main one, not Google News");
        assert!(dups.contains(&1));
        assert!(!dups.contains(&3) && !dups.contains(&4) && !dups.contains(&6));
    }

    #[test]
    fn vectors_need_a_partial_title_match_too() {
        let v = |x: f32| {
            let n = (x * x + 1.0f32).sqrt();
            vec![x / n, 1.0 / n]
        };
        // near-identical meaning, partly different titles → merged
        let a = c(1, "A", "https://a.com/1", "Gemini Omni 1.2 Flash fast and cost-effective model", 0, 10);
        // word overlap 0.5: below TITLE_SAME, above TITLE_WITH_VEC
        let b = c(2, "B", "https://b.com/1", "Gemini Omni 1.2 Flash model: longer context, lower cost", 0, 10);
        assert!((overlap(&title_words(&a.title), &title_words(&b.title)) - 0.5).abs() < 1e-6);
        let mut vecs = HashMap::new();
        vecs.insert(1, v(10.0));
        vecs.insert(2, v(10.0));
        assert_eq!(stories(&[a.clone(), b.clone()], None, &vecs, &[]).len(), 1);
        // very similar meaning but unrelated titles (two different papers) → not merged
        let d = c(3, "C", "https://c.com/1", "Temporal difference learning of value functions", 0, 10);
        vecs.insert(3, v(10.0));
        assert!(stories(&[a.clone(), d], None, &vecs, &[]).is_empty());
        // "Not a duplicate" is respected
        let mut b2 = b;
        b2.not_dup = true;
        assert!(stories(&[a, b2], None, &vecs, &[]).is_empty());
    }

    #[test]
    fn google_news_copies_from_different_publishers_merge() {
        let gn = "Google News: humanoids";
        let u = "https://news.google.com/rss/articles/";
        let cands = vec![
            c(1, gn, &format!("{u}1"), "Samsung to debut its first humanoid robot at CES 2027 - The Korea Times", 0, 10),
            c(2, gn, &format!("{u}2"), "Samsung to debut its first humanoid robot at CES 2027 - Forbes Middle East", 0, 10),
            // same feed AND same publisher: a repost, not merged
            c(3, gn, &format!("{u}3"), "Samsung to debut its first humanoid robot at CES 2027 - The Korea Times", 0, 10),
        ];
        let s = stories(&cands, None, &HashMap::new(), &[]);
        assert_eq!(s.len(), 1);
        let all: Vec<i64> = std::iter::once(s[0].0).chain(s[0].1.iter().copied()).collect();
        assert!(all.contains(&1) && all.contains(&2));
        assert_eq!(origin(&cands[0]), "publisher:the korea times");
    }

    #[test]
    fn only_pairs_with_a_new_article_are_compared() {
        let cands = vec![
            c(1, "A", "https://a.com", "Same old story about warehouse robots today", 0, 10),
            c(2, "B", "https://b.com", "Same old story about warehouse robots today", 0, 10),
        ];
        let new: HashSet<i64> = [7].into_iter().collect();
        assert!(stories(&cands, Some(&new), &HashMap::new(), &[]).is_empty());
        let new: HashSet<i64> = [2].into_iter().collect();
        assert_eq!(stories(&cands, Some(&new), &HashMap::new(), &[]).len(), 1);
    }
}
