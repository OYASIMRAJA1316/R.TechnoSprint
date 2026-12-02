//! "For you" ranking learned from the user's ratings (👍/👎) and implicit signals (Done, Explain,
//! open, delete). No AI calls: it runs on the stored embedding vectors and on topic / source counts.
//!
//! Two parts, combined after normalising each:
//! 1. Meaning (embeddings): similarity to liked articles minus similarity to disliked ones
//!    (like zotero-arxiv-daily). With enough examples of both kinds, a small logistic-regression
//!    model on the vectors replaces it (like Scholar Inbox's per-user model).
//! 2. Transparent weights per topic and source (like NewsBlur's trainer), which also work without
//!    embeddings and give the "why" text.
//! The result is ranked into a 0–100 score among the scored articles.
use std::collections::HashMap;

/// Below this many liked articles the app keeps its normal order (cold start).
pub const MIN_POSITIVE: usize = 5;
/// From this many rated articles (with at least `MIN_EACH` of each kind) logistic regression is used.
pub const LOGIT_MIN: usize = 30;
pub const MIN_EACH: usize = 5;
/// Weight of the meaning part vs the topic/source part.
const W_EMB: f32 = 0.7;
const W_FEAT: f32 = 0.3;

/// One rated article. `label` > 0 = liked, < 0 = disliked; its size is the strength.
#[derive(Debug, Clone)]
pub struct Example {
    pub title: String,
    pub source: String,
    pub topics: Vec<String>,
    pub vec: Option<Vec<f32>>,
    pub label: f32,
}

/// One article to score.
#[derive(Debug, Clone)]
pub struct Target {
    pub id: i64,
    pub title: String,
    pub source: String,
    pub topics: Vec<String>,
    pub vec: Option<Vec<f32>>,
}

pub struct Model {
    pos: Vec<(Vec<f32>, f32, String)>,
    neg: Vec<(Vec<f32>, f32)>,
    /// Logistic-regression weights (last element = bias) when there are enough examples.
    logit: Option<Vec<f32>>,
    topic_w: HashMap<String, (f32, usize)>,
    source_w: HashMap<String, (f32, usize)>,
}

pub fn unit(v: &[f32]) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n == 0.0 { v.to_vec() } else { v.iter().map(|x| x / n).collect() }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Smoothed weight in (-1, 1): the sum of signals, shrunk when there are few.
fn smooth(sum: f32, n: usize) -> f32 {
    sum / (n as f32 + 2.0)
}

/// Trains the model, or returns None while there are fewer than `MIN_POSITIVE` liked articles.
pub fn train(examples: &[Example]) -> Option<Model> {
    let n_pos = examples.iter().filter(|e| e.label > 0.0).count();
    if n_pos < MIN_POSITIVE {
        return None;
    }
    let mut pos = vec![];
    let mut neg = vec![];
    let mut topic_acc: HashMap<String, (f32, usize, usize)> = HashMap::new();
    let mut source_acc: HashMap<String, (f32, usize, usize)> = HashMap::new();
    for e in examples {
        if let Some(v) = &e.vec {
            if e.label > 0.0 {
                pos.push((unit(v), e.label, e.title.clone()));
            } else if e.label < 0.0 {
                neg.push((unit(v), -e.label));
            }
        }
        for t in &e.topics {
            let a = topic_acc.entry(t.clone()).or_insert((0.0, 0, 0));
            a.0 += e.label;
            a.1 += 1;
            if e.label > 0.0 {
                a.2 += 1;
            }
        }
        let a = source_acc.entry(e.source.clone()).or_insert((0.0, 0, 0));
        a.0 += e.label;
        a.1 += 1;
        if e.label > 0.0 {
            a.2 += 1;
        }
    }
    let topic_w = topic_acc.into_iter().map(|(k, (s, n, p))| (k, (smooth(s, n), p))).collect();
    let source_w = source_acc.into_iter().map(|(k, (s, n, p))| (k, (smooth(s, n), p))).collect();
    let logit = if pos.len() + neg.len() >= LOGIT_MIN && pos.len() >= MIN_EACH && neg.len() >= MIN_EACH {
        Some(logistic(&pos, &neg))
    } else {
        None
    };
    Some(Model { pos, neg, logit, topic_w, source_w })
}

/// L2-regularised logistic regression by gradient descent (small data: a few hundred examples).
fn logistic(pos: &[(Vec<f32>, f32, String)], neg: &[(Vec<f32>, f32)]) -> Vec<f32> {
    let dim = pos[0].0.len();
    let data: Vec<(&[f32], f32, f32)> = pos
        .iter()
        .map(|(v, w, _)| (v.as_slice(), 1.0, *w))
        .chain(neg.iter().map(|(v, w)| (v.as_slice(), 0.0, *w)))
        .collect();
    let total_w: f32 = data.iter().map(|d| d.2).sum();
    let mut w = vec![0f32; dim + 1];
    let (lr, l2) = (1.0f32, 0.01f32);
    for _ in 0..300 {
        let mut g = vec![0f32; dim + 1];
        for (x, y, sw) in &data {
            let z = dot(&w[..dim], x) + w[dim];
            let p = 1.0 / (1.0 + (-z).exp());
            let e = (p - y) * sw;
            for i in 0..dim {
                g[i] += e * x[i];
            }
            g[dim] += e;
        }
        for i in 0..dim {
            w[i] -= lr * (g[i] / total_w + l2 * w[i]);
        }
        w[dim] -= lr * g[dim] / total_w;
    }
    w
}

impl Model {
    /// Meaning part and the closest liked article (similarity, title). The article itself (when it
    /// is one of the liked ones) is left out, so it is never "similar to itself".
    fn emb(&self, v: &[f32], own_title: &str) -> (f32, Option<(f32, &str)>) {
        let sims: Vec<(f32, &str)> =
            self.pos.iter().filter(|(_, _, t)| t != own_title).map(|(p, _, t)| (dot(v, p), t.as_str())).collect();
        let best = sims.iter().cloned().max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(w) = &self.logit {
            let dim = w.len() - 1;
            return (dot(&w[..dim], v) + w[dim], best);
        }
        let top = |mut s: Vec<f32>| {
            s.sort_by(|a, b| b.total_cmp(a));
            let k = s.len().min(3);
            if k == 0 { 0.0 } else { s[..k].iter().sum::<f32>() / k as f32 }
        };
        let sp = top(sims.iter().map(|s| s.0).collect());
        let sn = top(self.neg.iter().map(|(n, _)| dot(v, n)).collect());
        (sp - 0.5 * sn, best)
    }

    /// Topic/source part and the strongest liked topic or source behind it.
    fn feat(&self, t: &Target) -> (f32, Option<String>) {
        let tw: Vec<(f32, usize, &str)> =
            t.topics.iter().filter_map(|x| self.topic_w.get(x).map(|(w, n)| (*w, *n, x.as_str()))).collect();
        let topic_part = if tw.is_empty() { 0.0 } else { tw.iter().map(|x| x.0).sum::<f32>() / tw.len() as f32 };
        let (sw, sn) = self.source_w.get(&t.source).copied().unwrap_or((0.0, 0));
        let why = tw
            .iter()
            .filter(|x| x.0 > 0.2 && x.1 >= 2)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| format!("You liked {} articles about {}", x.1, x.2))
            .or_else(|| (sw > 0.3 && sn >= 3).then(|| format!("You often like articles from {}", t.source)));
        (topic_part + 0.5 * sw, why)
    }
}

fn zscores(xs: &[f32]) -> Vec<f32> {
    let n = xs.len().max(1) as f32;
    let mean = xs.iter().sum::<f32>() / n;
    let sd = (xs.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt();
    xs.iter().map(|x| if sd > 1e-6 { (x - mean) / sd } else { 0.0 }).collect()
}

/// Scores all targets: (id, 0–100 score, why). Scores are ranks among the targets, so 90 means
/// "better than 90% of the current articles for you".
pub fn score_all(model: &Model, targets: &[Target]) -> Vec<(i64, f32, String)> {
    let emb: Vec<(Option<f32>, Option<(f32, &str)>)> = targets
        .iter()
        .map(|t| match &t.vec {
            Some(v) if !model.pos.is_empty() => {
                let (s, best) = model.emb(&unit(v), &t.title);
                (Some(s), best)
            }
            _ => (None, None),
        })
        .collect();
    let feats: Vec<(f32, Option<String>)> = targets.iter().map(|t| model.feat(t)).collect();
    let emb_vals: Vec<f32> = emb.iter().filter_map(|e| e.0).collect();
    let emb_z = zscores(&emb_vals);
    let feat_z = zscores(&feats.iter().map(|f| f.0).collect::<Vec<_>>());
    let mut k = 0;
    let raws: Vec<f32> = emb
        .iter()
        .zip(&feat_z)
        .map(|(e, fz)| match e.0 {
            Some(_) => {
                let r = W_EMB * emb_z[k] + W_FEAT * fz;
                k += 1;
                r
            }
            None => *fz,
        })
        .collect();
    // rank → 0..100
    let mut order: Vec<usize> = (0..raws.len()).collect();
    order.sort_by(|a, b| raws[*a].total_cmp(&raws[*b]));
    let mut pct = vec![0f32; raws.len()];
    let denom = (raws.len().max(2) - 1) as f32;
    for (rank, &i) in order.iter().enumerate() {
        pct[i] = (rank as f32 / denom * 100.0).round();
    }
    targets
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let why = match (&emb[i].1, &feats[i].1) {
                (Some((s, title)), _) if *s >= 0.8 => format!("Similar to “{}”, which you liked", short(title)),
                (_, Some(w)) => w.clone(),
                (Some((_, title)), None) => format!("Closest to “{}”, which you liked", short(title)),
                _ => "Based on the topics and sources you like".to_string(),
            };
            (t.id, pct[i], why)
        })
        .collect()
}

fn short(t: &str) -> String {
    let t = t.trim();
    if t.chars().count() > 70 { format!("{}…", t.chars().take(70).collect::<String>()) } else { t.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(title: &str, v: [f32; 3], topic: &str, source: &str, label: f32) -> Example {
        Example { title: title.into(), source: source.into(), topics: vec![topic.into()], vec: Some(v.to_vec()), label }
    }
    fn tg(id: i64, v: [f32; 3], topic: &str, source: &str) -> Target {
        Target { id, title: format!("target {id}"), source: source.into(), topics: vec![topic.into()], vec: Some(v.to_vec()) }
    }

    #[test]
    fn cold_start_until_five_likes() {
        let few: Vec<Example> = (0..4).map(|i| ex(&format!("a{i}"), [1.0, 0.0, 0.0], "Arms", "S", 1.0)).collect();
        assert!(train(&few).is_none());
    }

    #[test]
    fn liked_meaning_and_topics_rank_higher() {
        let mut ex_list: Vec<Example> = (0..6).map(|i| ex(&format!("Robot arm {i}"), [1.0, 0.05 * i as f32, 0.0], "Robot Arms", "Lab Blog", 1.0)).collect();
        ex_list.extend((0..4).map(|i| ex(&format!("Crypto {i}"), [0.0, 0.0, 1.0], "Crypto", "Hype News", -1.0)));
        let m = train(&ex_list).unwrap();
        let targets = vec![tg(1, [0.95, 0.1, 0.0], "Robot Arms", "Lab Blog"), tg(2, [0.0, 0.1, 0.95], "Crypto", "Hype News"), tg(3, [0.4, 0.6, 0.4], "Other", "X")];
        let s = score_all(&m, &targets);
        let by: HashMap<i64, f32> = s.iter().map(|x| (x.0, x.1)).collect();
        assert!(by[&1] > by[&3] && by[&3] > by[&2]);
        assert_eq!(by[&1], 100.0);
        let why1 = &s.iter().find(|x| x.0 == 1).unwrap().2;
        // a liked article is not "similar to itself"
        let own = score_all(&m, &[Target { id: 9, title: "Robot arm 0".into(), source: "Lab Blog".into(), topics: vec![], vec: Some(vec![1.0, 0.0, 0.0]) }]);
        assert!(!own[0].2.contains("Robot arm 0"), "{}", own[0].2);
        assert!(why1.contains("you liked") || why1.contains("You liked"), "{why1}");
    }

    #[test]
    fn works_without_vectors_from_topics_and_sources() {
        let ex_list: Vec<Example> = (0..6)
            .map(|i| Example { title: format!("t{i}"), source: "Lab Blog".into(), topics: vec!["Robot Arms".into()], vec: None, label: 1.0 })
            .collect();
        let m = train(&ex_list).unwrap();
        let targets = vec![
            Target { id: 1, title: "x".into(), source: "Lab Blog".into(), topics: vec!["Robot Arms".into()], vec: None },
            Target { id: 2, title: "y".into(), source: "Other".into(), topics: vec!["Crypto".into()], vec: None },
        ];
        let s = score_all(&m, &targets);
        assert!(s[0].1 > s[1].1);
        assert_eq!(s[0].2, "You liked 6 articles about Robot Arms");
    }

    #[test]
    fn logistic_regression_with_enough_examples() {
        let mut ex_list = vec![];
        for i in 0..20 {
            ex_list.push(ex(&format!("p{i}"), [1.0, 0.02 * i as f32, 0.1], "A", "S", 1.0));
            ex_list.push(ex(&format!("n{i}"), [0.1, 0.02 * i as f32, 1.0], "B", "T", -1.0));
        }
        let m = train(&ex_list).unwrap();
        assert!(m.logit.is_some());
        let s = score_all(&m, &[tg(1, [1.0, 0.2, 0.1], "C", "U"), tg(2, [0.1, 0.2, 1.0], "C", "U")]);
        assert!(s[0].1 > s[1].1);
    }
}
