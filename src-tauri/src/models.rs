//! Shared data types sent to the UI (serialized as camelCase JSON).
use serde::{Deserialize, Serialize};

/// A user-defined domain (Settings → Domains). The description tells the AI what belongs in it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DomainDef {
    pub name: String,
    pub color: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceDef {
    pub id: String,
    pub name: String,
    /// rss | arxiv | hf_papers | hn | github | json
    pub kind: String,
    pub url: String,
    pub domain_hint: String,
    pub enabled: bool,
    /// Node position in the Settings pipeline graph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    /// Only for kind "json" (Custom JSON API): where the list and fields are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub json_map: Option<JsonMap>,
}

/// Mapping for a Custom JSON API source. Paths use dots; `link` may be a `{path}` template.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct JsonMap {
    pub items: String,
    pub title: String,
    pub link: String,
    pub date: String,
    pub summary: String,
}

/// Result of the last fetch of one source (shown on its graph node).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    pub id: String,
    pub at: i64,
    pub items: i64,
    pub error: Option<String>,
}

/// What deleting a domain removes (shown in the confirmation in Settings → Domains).
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DomainUsage {
    pub sources: i64,
    /// Articles that will be deleted (not counting My Bucket).
    pub articles: i64,
    /// Articles in My Bucket that are kept.
    pub kept_in_bucket: i64,
    pub topics: i64,
}

/// Result of "Test" on a source before it is connected.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceTest {
    pub ok: bool,
    pub count: usize,
    pub sample: Vec<String>,
    pub error: Option<String>,
}

/// An item as fetched from a source, before it is stored.
#[derive(Debug, Clone)]
pub struct RawItem {
    pub url: String,
    pub title: String,
    pub source: String,
    pub published_at: Option<i64>,
    pub snippet: String,
    pub domain_hint: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub source: String,
    pub published_at: Option<i64>,
    pub fetched_at: i64,
    pub domain: Option<String>,
    pub summary: Option<String>,
    pub snippet: String,
    pub importance: Option<i64>,
    pub refresh_id: Option<i64>,
    /// When the user opened it (dimmed in the UI).
    pub read_at: Option<i64>,
    /// When the user marked it Done (it is then in My Bucket and never auto-deleted).
    pub done_at: Option<i64>,
    /// When an explainer was written for this article (None = not explained yet).
    pub explained_at: Option<i64>,
    /// Id of the story's main copy when this is a near-duplicate.
    pub dup_of: Option<i64>,
    /// Number of other copies of the same story (duplicates of this article).
    pub dup_count: i64,
    /// The user's 👍 (1) / 👎 (-1) / none (0).
    pub rating: i64,
    /// "For you" score 0–100 (None until the app has learned enough) and why.
    pub score: Option<f64>,
    pub score_why: Option<String>,
    pub topics: Vec<TopicRef>,
}

/// One page of items plus the total that match the filter.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemPage {
    pub items: Vec<Item>,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicRef {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicSummary {
    pub id: i64,
    pub name: String,
    pub domain: String,
    pub item_count: i64,
    pub first_seen: i64,
    pub last_seen: i64,
    pub is_new: bool,
    pub first_refresh_id: Option<i64>,
    /// Item counts per week, oldest first (8 weeks).
    pub spark: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicDetail {
    pub topic: TopicSummary,
    pub items: Vec<Item>,
}

/// An article with its explainer (if one was written).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemExplainer {
    pub item: Item,
    pub card: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshLog {
    pub id: i64,
    pub started_at: i64,
    pub finished_at: Option<i64>,
    pub new_items: i64,
    pub new_topics: i64,
    pub tagged: i64,
    pub cost_usd: f64,
    pub errors: Vec<String>,
    pub new_topic_list: Vec<TopicRef>,
    /// Domains this refresh covered (empty = all domains).
    pub scope: Vec<String>,
}

/// AI spend grouped by model (from `usage_log`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpendRow {
    pub provider: String,
    pub model: String,
    pub calls: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_usd: f64,
}

/// The AI currently selected in Settings, shown on the Updates tab.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveAi {
    pub provider: String,
    pub label: String,
    pub tag_model: String,
    pub card_model: String,
    pub ready: bool,
    pub free: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub has_key: bool,
    pub total_items: i64,
    pub total_topics: i64,
    pub untagged_items: i64,
    pub unseen_new_topics: Vec<TopicSummary>,
    pub latest_items: Vec<Item>,
    pub history: Vec<RefreshLog>,
    pub domain_counts: Vec<(String, i64)>,
    /// (yyyy-mm-dd, count) for the last 21 days.
    pub per_day: Vec<(String, i64)>,
    pub total_cost_usd: f64,
    pub spend: Vec<SpendRow>,
    /// Best "For you" articles of the last 7 days not yet done (empty until personalised).
    pub for_you: Vec<Item>,
    /// (liked, disliked) articles the ranking has learned from.
    pub ratings: (i64, i64),
    pub active_ai: ActiveAi,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineSeries {
    pub topic_id: i64,
    pub name: String,
    pub domain: String,
    pub counts: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    pub days: Vec<String>,
    pub series: Vec<TimelineSeries>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    pub id: i64,
    pub name: String,
    pub domain: String,
    pub count: i64,
    pub is_new: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphLink {
    pub source: i64,
    pub target: i64,
    pub weight: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub links: Vec<GraphLink>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub stage: String,
    pub message: String,
    pub done: usize,
    pub total: usize,
    pub finished: bool,
}

/// Claude's tagging result for one item.
#[derive(Debug, Clone, Deserialize)]
pub struct TagResult {
    #[serde(rename = "ref")]
    pub reference: i64,
    pub relevant: bool,
    pub domain: String,
    pub summary: String,
    pub importance: i64,
    pub topics: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_read_tokens: i64,
    pub cache_write_tokens: i64,
    pub web_searches: i64,
}

impl Usage {
    pub fn add(&mut self, o: &Usage) {
        self.input_tokens += o.input_tokens;
        self.output_tokens += o.output_tokens;
        self.cache_read_tokens += o.cache_read_tokens;
        self.cache_write_tokens += o.cache_write_tokens;
        self.web_searches += o.web_searches;
    }

    /// Cost in USD from per-million-token prices plus a per-search price.
    pub fn cost(&self, in_per_m: f64, out_per_m: f64, per_search: f64) -> f64 {
        let m = 1_000_000.0;
        self.input_tokens as f64 * in_per_m / m
            + self.cache_write_tokens as f64 * in_per_m * 1.25 / m
            + self.cache_read_tokens as f64 * in_per_m * 0.1 / m
            + self.output_tokens as f64 * out_per_m / m
            + self.web_searches as f64 * per_search
    }
}
