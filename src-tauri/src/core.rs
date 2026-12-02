//! App core, independent of the GUI: settings, refresh pipeline, topic cards.
use crate::ai::{Ai, Provider};
use crate::claude::Claude;
use crate::gemini::{self, Gemini};
use crate::openai_compat::{self, OpenAiCompat};
use crate::db;
use crate::models::*;
use crate::prompts;
use crate::reader;
use crate::sources;
use anyhow::{anyhow, Result};
use futures::StreamExt;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Version of the near-duplicate rule. 2: Google News copies from different publishers can merge.
pub const DEDUPE_PASS: u32 = 2;

/// Price of one model in USD per million tokens (editable in Settings).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPrice {
    pub model: String,
    pub input: f64,
    pub output: f64,
}

/// Defaults verified 2026-11-28 (Claude: API docs; Gemini: official pricing page, paid Standard tier;
/// gemini-3.8-flash doubles to $1.50/$7.50 on 2027-01-01). Output prices include thinking tokens.
/// Groq and DeepSeek checked 2026-11-29 on their official pages; DeepSeek uses its peak rates
/// (off-peak is half), so recorded spend is never lower than the bill.
pub fn default_prices() -> Vec<ModelPrice> {
    [
        ("claude-haiku-5-5", 0.10, 0.50),
        ("claude-sonnet-5-5", 2.00, 10.00),
        ("gemini-3.5-flash-lite", 0.30, 2.50),
        ("gemini-3.8-flash", 0.75, 3.75),
        ("gemini-4-hydrogen", 1.50, 7.50),
        ("openai/gpt-oss-20b", 0.075, 0.30),
        ("openai/gpt-oss-120b", 0.15, 0.60),
        ("deepseek-flash", 0.30, 1.20),
        ("deepseek-v4-pro", 1.32, 3.96),
    ]
    .iter()
    .map(|(m, i, o)| ModelPrice { model: m.to_string(), input: *i, output: *o })
    .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub max_items_per_refresh: usize,
    /// "claude" | "gemini" | "local" | "groq" | "deepseek"
    pub provider: String,
    pub gemini_tag_model: String,
    pub gemini_card_model: String,
    /// When true, Gemini usage is recorded as $0.
    pub gemini_free_tier: bool,
    /// OpenAI-compatible server (Ollama default) and model names.
    pub local_base_url: String,
    pub local_tag_model: String,
    pub local_card_model: String,
    /// Groq and DeepSeek models (their server addresses are fixed).
    pub groq_tag_model: String,
    pub groq_card_model: String,
    pub deepseek_tag_model: String,
    pub deepseek_card_model: String,
    pub prices: Vec<ModelPrice>,
    /// Articles not in My Bucket are deleted this many days after they were fetched (0 = keep forever).
    pub retention_days: i64,
    /// The user's domains (Settings → Domains). Drive tagging, filters, colours and titles.
    pub domains: Vec<DomainDef>,
    /// Instructions for article explainers (Settings → Explainer). Empty = default.
    pub explainer_prompt: String,
    /// How new articles are grouped: "fast" (embeddings), "hybrid" (embeddings + AI for the least
    /// certain share) or "ai" (chat model for everything).
    pub grouping_mode: String,
    /// Ollama server and model used for embeddings (Fast / Hybrid).
    pub embed_base_url: String,
    pub embed_model: String,
    /// Hybrid: share of new articles (least certain first) sent to the AI.
    pub hybrid_ai_share: f64,
    /// Ask Qwen3-style local models to skip their hidden reasoning when grouping.
    pub ai_no_think: bool,
    /// Domains the Refresh button covers (empty = all). Chosen in the Refresh ▾ menu.
    pub refresh_domains: Vec<String>,
    /// Version of the near-duplicate pass last run over all stored articles (re-run when the rule
    /// improves; see `DEDUPE_PASS`).
    pub dedupe_pass: u32,
    /// Set after earlier Done / read / explained articles were turned into rating signals (once).
    pub ratings_seeded: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_items_per_refresh: 150,
            provider: "claude".into(),
            gemini_tag_model: gemini::DEFAULT_TAG_MODEL.into(),
            gemini_card_model: gemini::DEFAULT_CARD_MODEL.into(),
            gemini_free_tier: true,
            local_base_url: openai_compat::DEFAULT_BASE_URL.into(),
            local_tag_model: openai_compat::DEFAULT_MODEL.into(),
            local_card_model: openai_compat::DEFAULT_MODEL.into(),
            groq_tag_model: openai_compat::GROQ_TAG_MODEL.into(),
            groq_card_model: openai_compat::GROQ_CARD_MODEL.into(),
            deepseek_tag_model: openai_compat::DEEPSEEK_TAG_MODEL.into(),
            deepseek_card_model: openai_compat::DEEPSEEK_CARD_MODEL.into(),
            prices: default_prices(),
            retention_days: 60,
            domains: prompts::default_domains(),
            explainer_prompt: prompts::DEFAULT_EXPLAINER_PROMPT.into(),
            grouping_mode: "hybrid".into(),
            embed_base_url: crate::embed::DEFAULT_BASE.into(),
            embed_model: crate::embed::DEFAULT_MODEL.into(),
            hybrid_ai_share: 0.3,
            ai_no_think: true,
            refresh_domains: vec![],
            dedupe_pass: 0,
            ratings_seeded: false,
        }
    }
}

impl Settings {
    /// (input, output, per web search) in USD for a provider/model.
    pub fn price_for(&self, p: Provider, model: &str) -> (f64, f64, f64) {
        if p == Provider::Gemini && self.gemini_free_tier {
            return (0.0, 0.0, 0.0);
        }
        let per_search = match p {
            Provider::Claude => 0.010, // $10 / 1,000 searches
            Provider::Gemini => 0.014, // $14 / 1,000 after 5,000 free per month (not tracked)
            Provider::Local | Provider::Groq | Provider::DeepSeek => 0.0,
        };
        // The user's price list first; then the built-in defaults, so models added in a newer
        // version (e.g. Groq, DeepSeek) are priced even in an older saved price list.
        let found = self.prices.iter().find(|x| x.model.eq_ignore_ascii_case(model)).cloned().or_else(|| {
            if p == Provider::Local {
                None // local models stay $0 unless the user adds a price
            } else {
                default_prices().into_iter().find(|x| x.model.eq_ignore_ascii_case(model))
            }
        });
        match found {
            Some(mp) => (mp.input, mp.output, per_search),
            None => (0.0, 0.0, per_search),
        }
    }

    pub fn cost(&self, p: Provider, model: &str, u: &Usage) -> f64 {
        let (i, o, s) = self.price_for(p, model);
        u.cost(i, o, s)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyStatus {
    pub has_key: bool,
    pub from_env: bool,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub settings: Settings,
    /// True when the active provider has a key.
    pub has_key: bool,
    pub provider_label: String,
    pub claude_key: KeyStatus,
    pub gemini_key: KeyStatus,
    pub local_key: KeyStatus,
    pub groq_key: KeyStatus,
    pub deepseek_key: KeyStatus,
    pub gemini_models: Vec<String>,
    pub groq_models: Vec<String>,
    pub deepseek_models: Vec<String>,
    pub default_explainer_prompt: String,
    pub palette: Vec<String>,
    pub max_domains: usize,
    pub sources: Vec<SourceDef>,
    pub data_dir: String,
    pub tag_model: String,
    pub card_model: String,
    pub total_cost_usd: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshSummary {
    pub refresh_id: i64,
    pub new_items: usize,
    pub new_topics: usize,
    pub tagged: usize,
    pub cost_usd: f64,
    pub errors: Vec<String>,
    /// Old articles removed by the retention cleanup after this refresh.
    pub cleaned: usize,
    /// New articles recognised as another copy of a story already in the feed.
    pub duplicates: usize,
}

struct FastOutcome {
    tagged: usize,
    new_topics: usize,
    to_ai: Vec<db::UntaggedItem>,
}

pub struct Core {
    pub db: Mutex<Connection>,
    pub data_dir: PathBuf,
    pub http: reqwest::Client,
    refreshing: AtomicBool,
}

struct RefreshGuard<'a>(&'a AtomicBool);
impl Drop for RefreshGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Core {
    pub fn open(data_dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(data_dir)?;
        let conn = db::open(&data_dir.join("rtechnosprint.sqlite"))?;
        let core = Self {
            db: Mutex::new(conn),
            data_dir: data_dir.to_path_buf(),
            http: sources::http_client(),
            refreshing: AtomicBool::new(false),
        };
        // Retention cleanup at startup (articles in My Bucket are never removed).
        let _ = core.cleanup();
        // One time: find near-duplicates among articles stored before de-duplication existed
        // (stored vectors and titles only; no network).
        let _ = core.backfill_dedupe();
        // One time: earlier Done / read / explained articles become rating signals, so "For you"
        // starts from what the user already did.
        let _ = core.seed_ratings();
        Ok(core)
    }

    pub fn seed_ratings(&self) -> Result<()> {
        let mut s = self.settings();
        if s.ratings_seeded {
            return Ok(());
        }
        let model = s.embed_model.clone();
        self.with_db(|c| {
            let mut st = c.prepare(
                "SELECT id, (CASE WHEN done_at IS NOT NULL THEN 1.0 ELSE 0 END)
                          + (CASE WHEN explained_at IS NOT NULL THEN 0.5 ELSE 0 END)
                          + (CASE WHEN read_at IS NOT NULL AND done_at IS NULL THEN 0.3 ELSE 0 END)
                 FROM items WHERE dup_of IS NULL AND (done_at IS NOT NULL OR explained_at IS NOT NULL OR read_at IS NOT NULL)",
            )?;
            let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
            for (id, w) in rows {
                db::record_signal(c, id, None, w, &model)?;
            }
            Ok(())
        })?;
        s.ratings_seeded = true;
        self.save_settings(&s)?;
        self.recompute_scores()
    }

    /// Records a rating signal and re-ranks "For you" (cheap: no AI, runs on stored vectors).
    pub fn signal(&self, item_id: i64, explicit: Option<i64>, implicit: f64) -> Result<()> {
        let model = self.settings().embed_model;
        self.with_db(|c| db::record_signal(c, item_id, explicit, implicit, &model))?;
        self.recompute_scores()
    }

    /// Re-trains the preference model from all ratings and scores every article.
    pub fn recompute_scores(&self) -> Result<()> {
        let model = self.settings().embed_model;
        self.with_db(|c| {
            let examples = db::rating_examples(c, &model)?;
            match crate::rank::train(&examples) {
                Some(m) => {
                    let targets = db::score_targets(c, &model)?;
                    let scores = crate::rank::score_all(&m, &targets);
                    db::save_scores(c, Some(&scores))
                }
                None => db::save_scores(c, None),
            }
        })
    }

    /// De-duplication pass over all stored articles, once per rule version (`DEDUPE_PASS`).
    pub fn backfill_dedupe(&self) -> Result<usize> {
        let mut s = self.settings();
        if s.dedupe_pass >= DEDUPE_PASS {
            return Ok(0);
        }
        let model = s.embed_model.clone();
        let n = self.with_db(|c| {
            let cands = db::dedupe_candidates(c, 0)?;
            let vecs = db::vectors(c, &model)?;
            let links = db::dup_links(c)?;
            let stories = crate::dedupe::stories(&cands, None, &vecs, &links);
            db::apply_stories(c, &stories)
        })?;
        s.dedupe_pass = DEDUPE_PASS;
        self.save_settings(&s)?;
        Ok(n)
    }

    /// Recognises new articles of a refresh that are another copy of a story (same story from a
    /// different source within a few days). Vectors for the new articles are made here when the
    /// embedding server is reachable (they are reused by Fast grouping); without it, titles alone
    /// decide. Returns how many new articles became duplicates.
    async fn dedupe_refresh(&self, rid: i64) -> Result<usize> {
        use crate::embed::{self, Embedder};
        let s = self.settings();
        let new = self.with_db(|c| db::refresh_items(c, rid))?;
        if new.is_empty() {
            return Ok(0);
        }
        let model = s.embed_model.clone();
        let mut vecs = self.with_db(|c| db::vectors(c, &model))?;
        let missing: Vec<&(i64, String, String)> = new.iter().filter(|n| !vecs.contains_key(&n.0)).collect();
        if !missing.is_empty() {
            let emb = Embedder::new(self.http.clone(), &s.embed_base_url, &s.embed_model);
            let texts: Vec<String> = missing.iter().map(|n| embed::item_text(&n.1, &n.2)).collect();
            if let Ok(vs) = emb.embed(&texts).await {
                let pairs: Vec<(i64, Vec<f32>)> = missing.iter().map(|n| n.0).zip(vs).collect();
                self.with_db(|c| db::save_vectors(c, &model, &pairs))?;
                vecs.extend(pairs);
            }
        }
        let new_ids: std::collections::HashSet<i64> = new.iter().map(|n| n.0).collect();
        self.with_db(|c| {
            let since = c.query_row(
                "SELECT MIN(COALESCE(published_at,fetched_at)) FROM items WHERE refresh_id=?1",
                rusqlite::params![rid],
                |r| r.get::<_, i64>(0),
            )? - crate::dedupe::WINDOW_DAYS * 86400;
            let cands = db::dedupe_candidates(c, since)?;
            let links = db::dup_links(c)?;
            let stories = crate::dedupe::stories(&cands, Some(&new_ids), &vecs, &links);
            db::apply_stories(c, &stories)
        })
    }

    pub fn with_db<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let c = self.db.lock().map_err(|_| anyhow!("database lock poisoned"))?;
        f(&c)
    }

    // ---------- settings / key / sources ----------

    fn key_path(&self, p: Provider) -> PathBuf {
        self.data_dir.join(p.key_file())
    }

    fn file_key(&self, p: Provider) -> Option<String> {
        std::fs::read_to_string(self.key_path(p)).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
    }

    /// Saved key first, then the provider's env var.
    pub fn provider_key(&self, p: Provider) -> Option<String> {
        self.file_key(p).or_else(|| std::env::var(p.env_var()).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty()))
    }

    /// Claude key (kept for callers that only care about Claude).
    pub fn api_key(&self) -> Option<String> {
        self.provider_key(Provider::Claude)
    }

    pub fn save_api_key(&self, p: Provider, key: &str) -> Result<()> {
        let path = self.key_path(p);
        let key = key.trim();
        if key.is_empty() {
            let _ = std::fs::remove_file(&path);
            return Ok(());
        }
        std::fs::write(&path, key)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    fn client_for(&self, p: Provider, key: Option<String>) -> Ai {
        let s = self.settings();
        let k = key.unwrap_or_default();
        match p {
            Provider::Claude => Ai::Claude(Claude::new(self.http.clone(), k)),
            Provider::Gemini => Ai::Gemini(Gemini::new(self.http.clone(), k, s.gemini_tag_model, s.gemini_card_model)),
            Provider::Local => {
                let mut c = OpenAiCompat::new(
                    self.http.clone(),
                    s.local_base_url,
                    Some(k).filter(|k| !k.is_empty()),
                    s.local_tag_model,
                    s.local_card_model,
                );
                c.no_think = s.ai_no_think;
                Ai::Compat(Provider::Local, c)
            }
            Provider::Groq => Ai::Compat(p, OpenAiCompat::groq(self.http.clone(), k, s.groq_tag_model, s.groq_card_model)),
            Provider::DeepSeek => Ai::Compat(p, OpenAiCompat::deepseek(self.http.clone(), k, s.deepseek_tag_model, s.deepseek_card_model)),
        }
    }

    /// Provider + models currently selected, for the Updates tab.
    pub fn active_ai_info(&self) -> ActiveAi {
        let p = self.active_provider();
        let s = self.settings();
        let (tag_model, card_model) = match p {
            Provider::Claude => (crate::claude::TAG_MODEL.to_string(), crate::claude::CARD_MODEL.to_string()),
            Provider::Gemini => (s.gemini_tag_model.clone(), s.gemini_card_model.clone()),
            Provider::Local => (s.local_tag_model.clone(), s.local_card_model.clone()),
            Provider::Groq => (s.groq_tag_model.clone(), s.groq_card_model.clone()),
            Provider::DeepSeek => (s.deepseek_tag_model.clone(), s.deepseek_card_model.clone()),
        };
        let free = s.price_for(p, &tag_model).0 == 0.0 && s.price_for(p, &card_model).0 == 0.0;
        ActiveAi {
            provider: p.id().into(),
            label: p.label().into(),
            tag_model,
            card_model,
            ready: !p.key_required() || self.provider_key(p).is_some(),
            free,
        }
    }

    pub fn active_provider(&self) -> Provider {
        Provider::parse(&self.settings().provider)
    }

    /// Client for the provider selected in Settings, if it has a key.
    pub fn active_ai(&self) -> Result<Ai> {
        let p = self.active_provider();
        let key = self.provider_key(p);
        if key.is_none() && p.key_required() {
            return Err(anyhow!("No {} API key: add one in Settings.", p.label()));
        }
        Ok(self.client_for(p, key))
    }

    pub async fn test_api_key(&self, p: Provider, key: Option<String>) -> Result<()> {
        let key = key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).or_else(|| self.provider_key(p));
        if key.is_none() && p.key_required() {
            return Err(anyhow!("No {} API key set", p.label()));
        }
        self.client_for(p, key).ping().await
    }

    fn key_status(&self, p: Provider) -> KeyStatus {
        let key = self.provider_key(p);
        KeyStatus {
            has_key: key.is_some(),
            from_env: self.file_key(p).is_none() && key.is_some(),
            hint: key.map(|k| {
                let tail: String = k.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
                format!("…{tail}")
            }),
        }
    }

    pub fn settings(&self) -> Settings {
        std::fs::read_to_string(self.data_dir.join("settings.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        std::fs::write(self.data_dir.join("settings.json"), serde_json::to_string_pretty(s)?)?;
        Ok(())
    }

    fn sources_path(&self) -> PathBuf {
        self.data_dir.join("sources.json")
    }

    /// Editable copy in the data folder; created from the bundled list on first use.
    pub fn sources(&self) -> Vec<SourceDef> {
        if let Some(list) = std::fs::read_to_string(self.sources_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<SourceDef>>(&s).ok())
        {
            return list;
        }
        let list = sources::default_sources();
        let _ = self.write_sources(&list);
        list
    }

    pub fn write_sources(&self, list: &[SourceDef]) -> Result<()> {
        std::fs::write(self.sources_path(), serde_json::to_string_pretty(list)?)?;
        Ok(())
    }

    pub fn set_source_enabled(&self, id: &str, enabled: bool) -> Result<Vec<SourceDef>> {
        let mut list = self.sources();
        for s in list.iter_mut().filter(|s| s.id == id) {
            s.enabled = enabled;
        }
        self.write_sources(&list)?;
        Ok(list)
    }

    fn validate_source(s: &SourceDef) -> Result<()> {
        if s.name.trim().is_empty() {
            return Err(anyhow!("Give the source a name"));
        }
        if !(s.url.starts_with("https://") || s.url.starts_with("http://")) {
            return Err(anyhow!("The URL must start with https:// or http://"));
        }
        if !sources::KINDS.contains(&s.kind.as_str()) {
            return Err(anyhow!("Unknown source type '{}'", s.kind));
        }
        if s.kind == "json" {
            let m = s.json_map.as_ref().ok_or_else(|| anyhow!("Set the JSON mapping (or click Auto-detect)"))?;
            if m.title.trim().is_empty() || m.link.trim().is_empty() {
                return Err(anyhow!("The JSON mapping needs at least a title and a link field"));
            }
        }
        Ok(())
    }

    /// Adds a source (unconnected by default; connecting it in the graph enables it).
    pub fn add_source(&self, mut s: SourceDef) -> Result<Vec<SourceDef>> {
        Self::validate_source(&s)?;
        let mut list = self.sources();
        let base: String = s
            .name
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>()
            .split('-')
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let mut id = if base.is_empty() { "source".to_string() } else { base };
        let mut n = 2;
        while list.iter().any(|x| x.id == id) {
            id = format!("{}-{n}", id.trim_end_matches(char::is_numeric).trim_end_matches('-'));
            n += 1;
        }
        s.id = id;
        list.push(s);
        self.write_sources(&list)?;
        Ok(list)
    }

    /// Replaces a source by id (name, URL, kind, domain, enabled, position).
    pub fn update_source(&self, s: SourceDef) -> Result<Vec<SourceDef>> {
        Self::validate_source(&s)?;
        let mut list = self.sources();
        let slot = list.iter_mut().find(|x| x.id == s.id).ok_or_else(|| anyhow!("Source '{}' not found", s.id))?;
        *slot = s;
        self.write_sources(&list)?;
        Ok(list)
    }

    pub fn delete_source(&self, id: &str) -> Result<Vec<SourceDef>> {
        self.delete_sources(&[id.to_string()])
    }

    /// Removes several sources in one write (Settings → Sources pipeline → Remove sources).
    /// Articles already collected from them are kept.
    pub fn delete_sources(&self, ids: &[String]) -> Result<Vec<SourceDef>> {
        let mut list = self.sources();
        list.retain(|x| !ids.contains(&x.id));
        self.write_sources(&list)?;
        Ok(list)
    }

    /// Fetches a source once without storing anything.
    pub async fn test_source(&self, s: SourceDef) -> SourceTest {
        if let Err(e) = Self::validate_source(&s) {
            return SourceTest { ok: false, count: 0, sample: vec![], error: Some(e.to_string()) };
        }
        match sources::fetch(&self.http, &s).await {
            Ok(items) => SourceTest {
                ok: !items.is_empty(),
                count: items.len(),
                sample: items.iter().take(5).map(|i| i.title.clone()).collect(),
                error: if items.is_empty() { Some("Reached the URL but found no items in the last 30 days".into()) } else { None },
            },
            Err(e) => SourceTest { ok: false, count: 0, sample: vec![], error: Some(e.to_string()) },
        }
    }

    /// Adds several sources at once (connected), e.g. from the "Paste table" importer.
    pub fn add_sources(&self, list: Vec<SourceDef>) -> Result<Vec<SourceDef>> {
        let mut out = self.sources();
        for mut s in list {
            s.enabled = true;
            out = self.add_source(s)?;
        }
        Ok(out)
    }

    /// Downloads a JSON URL once and suggests a mapping for the Custom JSON API type.
    pub async fn inspect_json(&self, url: &str) -> Result<crate::json_source::JsonInspect> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(anyhow!("The URL must start with https:// or http://"));
        }
        let resp = self
            .http
            .get(sources::expand_url(url))
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| anyhow!("Could not open the URL ({e})"))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(anyhow!("The API answered HTTP {}", status.as_u16()));
        }
        let v: serde_json::Value = serde_json::from_slice(&resp.bytes().await?).map_err(|e| anyhow!("The URL did not return JSON ({e})"))?;
        crate::json_source::inspect(&v)
    }

    pub fn reset_sources(&self) -> Result<Vec<SourceDef>> {
        let list = sources::default_sources();
        self.write_sources(&list)?;
        Ok(list)
    }

    pub fn settings_view(&self) -> Result<SettingsView> {
        let p = self.active_provider();
        let settings = self.settings();
        let info = self.active_ai_info();
        let (tag_model, card_model) = (info.tag_model.clone(), info.card_model.clone());
        Ok(SettingsView {
            settings,
            has_key: info.ready,
            provider_label: p.label().into(),
            claude_key: self.key_status(Provider::Claude),
            gemini_key: self.key_status(Provider::Gemini),
            local_key: self.key_status(Provider::Local),
            groq_key: self.key_status(Provider::Groq),
            deepseek_key: self.key_status(Provider::DeepSeek),
            gemini_models: gemini::MODELS.iter().map(|m| m.to_string()).collect(),
            groq_models: openai_compat::GROQ_MODELS.iter().map(|m| m.to_string()).collect(),
            deepseek_models: openai_compat::DEEPSEEK_MODELS.iter().map(|m| m.to_string()).collect(),
            default_explainer_prompt: prompts::DEFAULT_EXPLAINER_PROMPT.into(),
            palette: prompts::PALETTE.iter().map(|c| c.to_string()).collect(),
            max_domains: prompts::MAX_DOMAINS,
            sources: self.sources(),
            data_dir: self.data_dir.display().to_string(),
            tag_model,
            card_model,
            total_cost_usd: self.with_db(db::total_cost)?,
        })
    }

    /// Deletes articles older than the retention period that are not in My Bucket.
    pub fn cleanup(&self) -> Result<usize> {
        let days = self.settings().retention_days;
        self.with_db(|c| db::cleanup_old(c, days))
    }

    // ---------- refresh pipeline ----------

    /// Fetch → dedupe/store → tag with the selected AI → merge topics.
    pub async fn refresh(&self, progress: impl Fn(Progress) + Send + Sync) -> Result<RefreshSummary> {
        if self.refreshing.swap(true, Ordering::SeqCst) {
            return Err(anyhow!("A refresh is already running"));
        }
        let _guard = RefreshGuard(&self.refreshing);
        let emit = |stage: &str, message: String, done: usize, total: usize| {
            progress(Progress { stage: stage.into(), message, done, total, finished: false })
        };

        // Domains to refresh: the saved choice, ignoring names that no longer exist (empty = all).
        let scope: Vec<String> = {
            let s = self.settings();
            s.refresh_domains.into_iter().filter(|d| s.domains.iter().any(|x| &x.name == d)).collect()
        };
        let rid = self.with_db(|c| db::start_refresh_scoped(c, &scope))?;
        let srcs: Vec<SourceDef> = self
            .sources()
            .into_iter()
            .filter(|s| s.enabled && (scope.is_empty() || scope.contains(&s.domain_hint)))
            .collect();
        let total = srcs.len();
        emit("fetch", format!("Fetching {total} sources…"), 0, total);

        let mut errors: Vec<String> = vec![];
        let mut raw: Vec<RawItem> = vec![];
        // Owned, boxed futures keep the whole refresh future `Send` (required by Tauri commands).
        type Fetch = std::pin::Pin<Box<dyn std::future::Future<Output = (String, Result<Vec<RawItem>>)> + Send>>;
        let futs: Vec<Fetch> = srcs
            .iter()
            .cloned()
            .map(|s| {
                let http = self.http.clone();
                Box::pin(async move {
                    let res = sources::fetch(&http, &s).await;
                    // id + name packed so the status can be stored per source
                    (format!("{}\u{1f}{}", s.id, s.name), res)
                }) as Fetch
            })
            .collect();
        let mut stream = futures::stream::iter(futs).buffer_unordered(6);
        let mut done = 0;
        while let Some((key, res)) = stream.next().await {
            done += 1;
            let (sid, name) = key.split_once('\u{1f}').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
            let _ = self.with_db(|c| match &res {
                Ok(items) => db::set_source_status(c, &sid, items.len() as i64, None),
                Err(e) => db::set_source_status(c, &sid, 0, Some(&e.to_string())),
            });
            match res {
                Ok(items) => {
                    emit("fetch", format!("{name}: {} items", items.len()), done, total);
                    raw.extend(items);
                }
                Err(e) => {
                    emit("fetch", format!("{name}: failed"), done, total);
                    errors.push(e.to_string());
                }
            }
        }
        let new_items = self.with_db(|c| db::insert_items(c, &raw, rid))?;
        emit("store", format!("{new_items} new items stored"), total, total);
        let duplicates = if new_items > 0 {
            emit("store", "Checking for the same story from several sources…".into(), total, total);
            match self.dedupe_refresh(rid).await {
                Ok(n) => n,
                Err(e) => {
                    errors.push(format!("Duplicate check skipped ({e})."));
                    0
                }
            }
        } else {
            0
        };

        let mut tagged = 0usize;
        let mut new_topics = 0usize;
        let mut usage = Usage::default();
        let ai = self.active_ai();
        let label = self.active_provider().label();
        let settings = self.settings();
        let domains = settings.domains.clone();
        let domain_names: Vec<String> = domains.iter().map(|d| d.name.clone()).collect();
        let cap = settings.max_items_per_refresh.max(8);
        // Only articles from the refreshed domains' sources are grouped; the rest stays queued.
        let pending = self.with_db(|c| db::untagged_items_in(c, cap, &scope))?;
        let mut to_ai: Vec<db::UntaggedItem> = pending.clone();
        let mode = settings.grouping_mode.as_str();
        // First refresh (no topics yet) with an AI set up: the AI groups everything, so the first
        // topics are good starting points; Fast / Hybrid take over from the next refresh.
        let first_refresh = self.with_db(db::active_topic_count)? == 0;
        let ai_first = first_refresh && ai.is_ok() && (mode == "fast" || mode == "hybrid");
        if ai_first && !pending.is_empty() {
            emit("tag", format!("First refresh: {label} creates the first topics…"), 0, 1);
        }
        if !pending.is_empty() && !ai_first && (mode == "fast" || mode == "hybrid") {
            // Hybrid sends the least certain share to the AI; without a working AI everything is grouped fast.
            let ai_share = if mode == "hybrid" && ai.is_ok() { settings.hybrid_ai_share.clamp(0.0, 1.0) } else { 0.0 };
            match self.fast_group(&pending, rid, &domains, ai_share, &emit).await {
                Ok(out) => {
                    tagged += out.tagged;
                    new_topics += out.new_topics;
                    to_ai = out.to_ai;
                }
                Err(e) => errors.push(format!("Fast grouping unavailable ({e}); used AI grouping instead.")),
            }
        }
        match &ai {
            Err(e) if !to_ai.is_empty() => errors.push(format!("{e} Items were stored but not grouped into topics.")),
            Err(_) => {}
            Ok(ai) if !to_ai.is_empty() => {
                let batch_size = ai.provider().tag_batch();
                let tag_system = prompts::tag_system(&domains);
                let tag_schema = prompts::tag_schema(&domains);
                let batches: Vec<&[db::UntaggedItem]> = to_ai.chunks(batch_size).collect();
                let nb = batches.len();
                for (bi, batch) in batches.into_iter().enumerate() {
                    emit("tag", format!("{label} is grouping articles (batch {} of {nb})…", bi + 1), bi, nb);
                    let names = self.with_db(|c| db::topic_names(c, 250))?;
                    match ai.tag_items(batch, &names, &tag_system, tag_schema.clone()).await {
                        Ok((results, u)) => {
                            usage.add(&u);
                            let created = self.with_db(|c| {
                                let mut created = 0;
                                for r in &results {
                                    let idx = (r.reference - 1) as usize;
                                    if let Some(item) = batch.get(idx) {
                                        created += db::apply_tag(c, item.id, r, rid, &domain_names)?;
                                    }
                                }
                                Ok(created)
                            })?;
                            tagged += results.len();
                            new_topics += created;
                        }
                        Err(e) => {
                            errors.push(format!("Tagging: {e}"));
                            // Auth / quota problems will not fix themselves mid-run.
                            let s = e.to_string();
                            if s.contains("401") || s.contains("403") || s.contains("429") || s.contains("rejected") {
                                break;
                            }
                        }
                    }
                }
            }
            Ok(_) => {}
        }
        let (cost, tag_model) = match &ai {
            Ok(ai) => (self.settings().cost(ai.provider(), &ai.tag_model(), &usage), ai.tag_model()),
            Err(_) => (0.0, String::new()),
        };
        // Duplicates take the domain of their (now grouped) main copy.
        self.with_db(db::sync_dups)?;
        // New articles get a "For you" score (when the app has learned enough).
        if let Err(e) = self.recompute_scores() {
            errors.push(format!("For you ranking skipped ({e})."));
        }
        self.with_db(|c| {
            // Only when the AI actually ran (Fast grouping alone uses no AI tokens).
            if !tag_model.is_empty() && usage.input_tokens + usage.output_tokens > 0 {
                let label = ai.as_ref().map(|a| a.provider().label()).unwrap_or_default();
                db::log_usage(c, label, "tag", &tag_model, &usage, cost)?;
            }
            db::finish_refresh(c, rid, new_items as i64, new_topics as i64, tagged as i64, cost, &errors)
        })?;
        let cleaned = self.cleanup().unwrap_or(0);
        progress(Progress {
            stage: "done".into(),
            message: format!("+{new_items} items · +{new_topics} new topics"),
            done: 1,
            total: 1,
            finished: true,
        });
        Ok(RefreshSummary { refresh_id: rid, new_items, new_topics, tagged, cost_usd: cost, errors, cleaned, duplicates })
    }

    // ---------- topic cards ----------

    /// Fast grouping with embeddings. Returns how many articles it grouped, new topics, and the
    /// articles left for the AI (Hybrid: the least certain share).
    async fn fast_group(
        &self,
        pending: &[db::UntaggedItem],
        rid: i64,
        domains: &[DomainDef],
        ai_share: f64,
        emit: &(dyn Fn(&str, String, usize, usize) + Sync),
    ) -> Result<FastOutcome> {
        use crate::embed::{self, Embedder};
        let s = self.settings();
        let emb = Embedder::new(self.http.clone(), &s.embed_base_url, &s.embed_model);
        let model = emb.model.clone();
        let names: Vec<String> = domains.iter().map(|d| d.name.clone()).collect();

        // 1. Vectors for already-grouped articles (one time per model), used as examples.
        let labelled = self.with_db(db::labelled)?;
        let mut vecs = self.with_db(|c| db::vectors(c, &model))?;
        let missing: Vec<&(i64, String, String, String, bool)> = labelled.iter().filter(|l| !vecs.contains_key(&l.0)).take(2000).collect();
        if !missing.is_empty() {
            emit("tag", format!("Preparing fast grouping: reading {} grouped articles (one time)…", missing.len()), 0, 1);
            let texts: Vec<String> = missing.iter().map(|l| embed::item_text(&l.1, &l.2)).collect();
            let vs = emb.embed(&texts).await?;
            let pairs: Vec<(i64, Vec<f32>)> = missing.iter().map(|l| l.0).zip(vs).collect();
            self.with_db(|c| db::save_vectors(c, &model, &pairs))?;
            vecs.extend(pairs);
        }

        // 2. Vectors for the new articles and the domain descriptions.
        emit("tag", format!("Fast grouping {} new articles…", pending.len()), 0, 1);
        // (The duplicate check usually made them already; only missing ones are embedded.)
        let todo: Vec<&db::UntaggedItem> = pending.iter().filter(|p| !vecs.contains_key(&p.id)).collect();
        if !todo.is_empty() {
            let texts: Vec<String> = todo.iter().map(|p| embed::item_text(&p.title, &p.snippet)).collect();
            let fresh = emb.embed(&texts).await?;
            let pairs: Vec<(i64, Vec<f32>)> = todo.iter().map(|p| p.id).zip(fresh).collect();
            self.with_db(|c| db::save_vectors(c, &model, &pairs))?;
            vecs.extend(pairs);
        }
        let pv: Vec<Vec<f32>> = pending.iter().map(|p| vecs.get(&p.id).cloned().unwrap_or_default()).collect();
        let dtexts: Vec<String> = domains.iter().map(|d| format!("{}: {}", d.name, d.description)).collect();
        let protos: Vec<(String, Vec<f32>)> = names.iter().cloned().zip(emb.embed(&dtexts).await?).collect();

        // 3. Domain for each new article (examples from AI grouping preferred).
        let valid = |d: &str| d == "Other" || names.iter().any(|n| n == d);
        let pick = |ai_only: bool| -> Vec<(&[f32], &str)> {
            labelled
                .iter()
                .filter(|l| (!ai_only || l.4) && valid(&l.3))
                .filter_map(|l| vecs.get(&l.0).map(|v| (v.as_slice(), l.3.as_str())))
                .collect()
        };
        let mut refs = pick(true);
        if refs.len() < 50 {
            refs = pick(false);
        }
        let hint_w = embed::HINT_WEIGHT;
        let decided: Vec<(String, f32)> = pv
            .iter()
            .zip(pending)
            .map(|(v, p)| embed::classify_domain(v, &refs, &protos, Some(p.domain_hint.as_str()), hint_w))
            .collect();

        // Hybrid: the least certain share goes to the AI.
        let mut order: Vec<usize> = (0..pending.len()).collect();
        order.sort_by(|a, b| decided[*a].1.partial_cmp(&decided[*b].1).unwrap_or(std::cmp::Ordering::Equal));
        let n_ai = ((pending.len() as f64) * ai_share).round() as usize;
        let to_ai: Vec<db::UntaggedItem> = order[..n_ai].iter().map(|&i| pending[i].clone()).collect();
        let fast: Vec<usize> = order[n_ai..].to_vec();

        // 4. Topics: nearest existing topic, else cluster leftovers into new topics.
        let members = self.with_db(db::topic_members)?;
        let mut by_topic: HashMap<i64, (String, Vec<&[f32]>)> = HashMap::new();
        for (tid, tdom, iid) in &members {
            if let Some(v) = vecs.get(iid) {
                by_topic.entry(*tid).or_insert_with(|| (tdom.clone(), vec![])).1.push(v.as_slice());
            }
        }
        let cents: Vec<embed::TopicCentroid> = by_topic.iter().filter_map(|(id, (d, ms))| embed::build_centroid(*id, d, ms)).collect();
        let mut coh: Vec<f32> = cents.iter().map(|c| c.cohesion).collect();
        coh.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        // No topics yet (first refresh without an AI): stricter threshold and a size cap.
        let (cluster_thresh, max_size) = if cents.is_empty() {
            (embed::COLD_THRESH, embed::COLD_MAX_SIZE)
        } else {
            (coh.get(coh.len() / 2).copied().unwrap_or(0.7).clamp(0.55, 0.9), usize::MAX)
        };

        let mut topic_of: HashMap<usize, Vec<i64>> = HashMap::new();
        let mut leftovers: Vec<usize> = vec![];
        for &i in &fast {
            if decided[i].0 == "Other" {
                continue;
            }
            match embed::match_topic(&pv[i], &decided[i].0, &cents) {
                Some((tid, _)) => {
                    topic_of.insert(i, vec![tid]);
                }
                None => leftovers.push(i),
            }
        }
        let mut new_topics = 0;
        if leftovers.len() >= 2 {
            let lv: Vec<&[f32]> = leftovers.iter().map(|&i| pv[i].as_slice()).collect();
            let corpus = self.with_db(|c| db::recent_titles(c, 600))?;
            for cl in embed::cluster(&lv, cluster_thresh, max_size) {
                let idxs: Vec<usize> = cl.iter().map(|&k| leftovers[k]).collect();
                let titles: Vec<String> = idxs.iter().map(|&i| pending[i].title.clone()).collect();
                let name = embed::keyword_name(&titles, &corpus);
                let mut count: HashMap<&str, usize> = HashMap::new();
                for &i in &idxs {
                    *count.entry(decided[i].0.as_str()).or_default() += 1;
                }
                let dom = count.into_iter().max_by_key(|(_, n)| *n).map(|(d, _)| d.to_string()).unwrap_or_default();
                let (tid, created) = self.with_db(|c| db::topic_for_name(c, &name, &dom, rid))?;
                if created {
                    new_topics += 1;
                }
                for i in idxs {
                    topic_of.insert(i, vec![tid]);
                }
            }
        }

        // 5. Save.
        self.with_db(|c| {
            for &i in &fast {
                let p = &pending[i];
                let summary = embed::first_sentence(&p.snippet, &p.title);
                let topics = topic_of.get(&i).cloned().unwrap_or_default();
                db::apply_fast(c, p.id, &decided[i].0, &summary, embed::importance(&p.title, &p.snippet), &topics)?;
            }
            Ok(())
        })?;
        Ok(FastOutcome { tagged: fast.len(), new_topics, to_ai })
    }

    pub async fn test_embedder(&self, base: &str, model: &str) -> Result<String> {
        let emb = crate::embed::Embedder::new(self.http.clone(), base, model);
        let t = std::time::Instant::now();
        let v = emb.embed(&["Robot arm picks up a cup".to_string()]).await?;
        Ok(format!("{} answered in {} ms ({} numbers per article)", emb.model, t.elapsed().as_millis(), v[0].len()))
    }

    /// Explains one article: the app reads the link, then the active AI writes the card.
    /// Cached; `force` rewrites it.
    pub async fn explain_item(&self, id: i64, force: bool) -> Result<ItemExplainer> {
        // Opening an explainer is a weak "interested" signal.
        let _ = self.signal(id, None, 0.5);
        let item = self.with_db(|c| db::get_item(c, id))?;
        if !force {
            if let Some(card) = self.with_db(|c| db::get_explainer(c, id))? {
                return Ok(ItemExplainer { item, card: Some(card) });
            }
        }
        let ai = self.active_ai()?;
        let settings = self.settings();
        let page = reader::read(&self.http, &item.url).await;
        let facts = prompts::ItemFacts {
            title: &item.title,
            url: &item.url,
            source: &item.source,
            domain: item.domain.as_deref().unwrap_or("-"),
            topics: item.topics.iter().map(|t| t.name.clone()).collect(),
            snippet: item.summary.as_deref().unwrap_or(&item.snippet),
        };
        let system = prompts::explainer_system(&settings.explainer_prompt, &settings.domains);
        let user = prompts::explainer_user_message(&facts, &page);
        let (mut card, usage) = ai.json_call(&system, &user, prompts::explainer_schema()).await?;
        if let Some(obj) = card.as_object_mut() {
            obj.insert("_provider".into(), serde_json::json!(format!("{} · {}", ai.provider().label(), ai.card_model())));
            obj.insert("_readFrom".into(), serde_json::json!(page.kind));
            obj.insert("_readNote".into(), serde_json::json!(page.note));
        }
        let model = ai.card_model();
        let cost = settings.cost(ai.provider(), &model, &usage);
        self.with_db(|c| {
            db::save_explainer(c, id, &card)?;
            db::log_usage(c, ai.provider().label(), "explain", &model, &usage, cost)?;
            Ok(ItemExplainer { item: db::get_item(c, id)?, card: Some(card) })
        })
    }

    pub fn item_explainer(&self, id: i64) -> Result<ItemExplainer> {
        self.with_db(|c| Ok(ItemExplainer { item: db::get_item(c, id)?, card: db::get_explainer(c, id)? }))
    }

    /// Saves the domain list. `renames` (old → new) are applied to stored articles, topics and
    /// sources; a deleted domain is passed as a rename to the domain that takes over its articles.
    /// What deleting `name` would remove (for the confirmation dialog).
    pub fn domain_usage(&self, name: &str) -> Result<DomainUsage> {
        let (articles, kept_in_bucket, topics) = self.with_db(|c| db::domain_usage(c, name))?;
        let sources = self.sources().iter().filter(|s| s.domain_hint == name).count() as i64;
        Ok(DomainUsage { sources, articles, kept_in_bucket, topics })
    }

    /// Saves the domain list. `renames` (old → new) relabel stored data; `deletes` (original names)
    /// remove that domain's sources, articles (except My Bucket) and topics.
    pub fn save_domains(&self, domains: Vec<DomainDef>, renames: Vec<(String, String)>, deletes: Vec<String>) -> Result<Settings> {
        if domains.is_empty() || domains.len() > prompts::MAX_DOMAINS {
            return Err(anyhow!("Keep between 1 and {} domains", prompts::MAX_DOMAINS));
        }
        let mut seen = std::collections::HashSet::new();
        for d in &domains {
            let n = d.name.trim();
            if n.is_empty() || n.len() > 40 {
                return Err(anyhow!("Domain names must be 1–40 characters"));
            }
            if n.eq_ignore_ascii_case("Other") {
                return Err(anyhow!("\"Other\" is reserved for off-topic articles"));
            }
            if !seen.insert(n.to_lowercase()) {
                return Err(anyhow!("Two domains are both called \"{n}\""));
            }
        }
        let clean: Vec<DomainDef> = domains
            .into_iter()
            .map(|d| DomainDef { name: d.name.trim().into(), color: d.color, description: d.description.trim().into() })
            .collect();
        // Never delete the data of a domain that is still in the list (e.g. deleted, then re-added).
        let deletes: Vec<String> = deletes.into_iter().filter(|n| !clean.iter().any(|d| d.name == *n)).collect();
        self.with_db(|c| {
            for (old, new) in &renames {
                if old != new {
                    db::rename_domain(c, old, new)?;
                }
            }
            Ok(())
        })?;
        if !renames.is_empty() {
            let mut list = self.sources();
            for s in list.iter_mut() {
                if let Some((_, new)) = renames.iter().find(|(old, _)| *old == s.domain_hint) {
                    s.domain_hint = new.clone();
                }
            }
            self.write_sources(&list)?;
        }
        if !deletes.is_empty() {
            self.with_db(|c| {
                for d in &deletes {
                    db::delete_domain_data(c, d)?;
                }
                Ok(())
            })?;
            let mut list = self.sources();
            list.retain(|s| !deletes.contains(&s.domain_hint));
            self.write_sources(&list)?;
        }
        let mut s = self.settings();
        s.domains = clean;
        s.refresh_domains.retain(|d| !deletes.contains(d));
        self.save_settings(&s)?;
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pricing_per_provider() {
        let mut s = Settings::default();
        let u = Usage { input_tokens: 1_000_000, output_tokens: 1_000_000, ..Usage::default() };
        // Gemini free tier → $0; paid → official Standard prices.
        assert_eq!(s.cost(Provider::Gemini, "gemini-3.5-flash-lite", &u), 0.0);
        s.gemini_free_tier = false;
        assert!((s.cost(Provider::Gemini, "gemini-3.5-flash-lite", &u) - 2.80).abs() < 1e-9);
        assert!((s.cost(Provider::Claude, "claude-haiku-5-5", &u) - 0.60).abs() < 1e-9);
        // Local / unknown models default to $0 until a price is added.
        assert_eq!(s.cost(Provider::Local, "qwen3:8b", &u), 0.0);
        s.prices.push(ModelPrice { model: "kimi-k2".into(), input: 0.6, output: 2.5 });
        assert!((s.cost(Provider::Local, "kimi-k2", &u) - 3.1).abs() < 1e-9);
        // Old settings.json without the new fields still loads with defaults.
        let old: Settings = serde_json::from_str(r#"{"maxItemsPerRefresh":150,"provider":"gemini"}"#).unwrap();
        assert!(old.gemini_free_tier && old.prices.len() == 9 && old.local_base_url.contains("11434"));
        assert_eq!(old.deepseek_tag_model, "deepseek-flash");
        // Groq / DeepSeek: official prices; DeepSeek at peak rates.
        assert!((s.cost(Provider::Groq, "openai/gpt-oss-20b", &u) - 0.375).abs() < 1e-9);
        assert!((s.cost(Provider::DeepSeek, "deepseek-flash", &u) - 1.50).abs() < 1e-9);
        // A price list saved by an older version (no DeepSeek row) still prices DeepSeek.
        let mut older = Settings::default();
        older.prices.retain(|x| !x.model.starts_with("deepseek"));
        assert!((older.cost(Provider::DeepSeek, "deepseek-v4-pro", &u) - 5.28).abs() < 1e-9);
    }
}

#[cfg(test)]
mod source_tests {
    use super::*;

    #[test]
    fn delete_several_sources_at_once() {
        let dir = std::env::temp_dir().join(format!("rts-bulk-del-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = Core::open(&dir).unwrap();
        let all = core.sources();
        assert!(all.len() >= 3);
        let ids: Vec<String> = all.iter().take(2).map(|s| s.id.clone()).chain(["no-such-id".to_string()]).collect();
        let left = core.delete_sources(&ids).unwrap();
        assert_eq!(left.len(), all.len() - 2);
        assert!(left.iter().all(|s| !ids.contains(&s.id)));
        assert_eq!(core.sources().len(), left.len(), "saved to sources.json");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_update_delete_sources() {
        let dir = std::env::temp_dir().join(format!("tu-test-{}", std::process::id()));
        let core = Core::open(&dir).unwrap();
        let n0 = core.sources().len();
        let mk = |name: &str, url: &str| SourceDef {
            id: String::new(), name: name.into(), kind: "rss".into(), url: url.into(),
            domain_hint: "Robotics".into(), enabled: false, x: Some(10.0), y: Some(20.0), json_map: None,
        };
        assert!(core.add_source(mk("Bad", "ftp://x")).is_err());
        let list = core.add_source(mk("My Robot Blog", "https://example.com/feed")).unwrap();
        assert_eq!(list.len(), n0 + 1);
        let added = list.last().unwrap().clone();
        assert_eq!(added.id, "my-robot-blog");
        let list = core.add_source(mk("My Robot Blog", "https://example.com/feed2")).unwrap();
        assert_eq!(list.last().unwrap().id, "my-robot-blog-2");
        let mut upd = added.clone();
        upd.enabled = true;
        upd.x = Some(99.0);
        let list = core.update_source(upd).unwrap();
        let got = list.iter().find(|s| s.id == "my-robot-blog").unwrap();
        assert!(got.enabled && got.x == Some(99.0));
        let list = core.delete_source("my-robot-blog").unwrap();
        assert_eq!(list.len(), n0 + 1);
        core.with_db(|c| db::set_source_status(c, "arxiv-ro", 40, None)).unwrap();
        core.with_db(|c| db::set_source_status(c, "arxiv-ro", 0, Some("HTTP 500"))).unwrap();
        let st = core.with_db(db::source_statuses).unwrap();
        assert_eq!(st.len(), 1);
        assert_eq!(st[0].error.as_deref(), Some("HTTP 500"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod domain_tests {
    use super::*;

    #[test]
    fn save_domains_validates_and_renames() {
        let dir = std::env::temp_dir().join(format!("tu-dom-{}", std::process::id()));
        let core = Core::open(&dir).unwrap();
        let d = |n: &str| DomainDef { name: n.into(), color: prompts::PALETTE[0].into(), description: "x".into() };
        assert!(core.save_domains(vec![], vec![], vec![]).is_err());
        assert!(core.save_domains(vec![d("A"), d("a")], vec![], vec![]).is_err());
        assert!(core.save_domains(vec![d("Other")], vec![], vec![]).is_err());
        assert!(core.save_domains((0..9).map(|i| d(&format!("D{i}"))).collect(), vec![], vec![]).is_err());
        // rename Robotics → Field Robotics updates sources' domain
        let s = core.save_domains(vec![d("Field Robotics"), d("Physical AI"), d("AI"), d("Biotech")], vec![("Robotics".into(), "Field Robotics".into())], vec![]).unwrap();
        assert_eq!(s.domains.len(), 4);
        assert!(core.sources().iter().any(|x| x.domain_hint == "Field Robotics"));
        assert!(!core.sources().iter().any(|x| x.domain_hint == "Robotics"));
        assert_eq!(core.settings().domains[3].name, "Biotech");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleting_a_domain_deletes_its_sources_articles_and_topics() {
        let dir = std::env::temp_dir().join(format!("rts-domdel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let core = Core::open(&dir).unwrap();
        let d = |n: &str| DomainDef { name: n.into(), color: prompts::PALETTE[0].into(), description: "x".into() };
        let raw = |u: &str, hint: &str| RawItem { url: u.into(), title: u.into(), source: "S".into(), published_at: Some(db::now() - 60), snippet: "s".into(), domain_hint: hint.into() };
        let tag = |dom: &str, t: &str| TagResult { reference: 1, relevant: true, domain: dom.into(), summary: "x".into(), importance: 3, topics: vec![t.into()] };
        let names = vec!["Robotics".to_string(), "Physical AI".to_string(), "AI".to_string()];
        core.with_db(|c| {
            let r = db::start_refresh(c)?;
            db::insert_items(c, &[raw("https://r.com/1", "Robotics"), raw("https://r.com/2", "Robotics"), raw("https://r.com/3", "Robotics"),
                raw("https://a.com/1", "AI"), raw("https://r.com/waiting", "Robotics")], r)?;
            let items = db::untagged_items(c, 10)?;
            let id = |u: &str| items.iter().find(|i| i.title == u).unwrap().id;
            db::apply_tag(c, id("https://r.com/1"), &tag("Robotics", "Robot Arms"), r, &names)?;
            db::apply_tag(c, id("https://r.com/2"), &tag("Robotics", "Bucket Topic"), r, &names)?;
            db::apply_tag(c, id("https://r.com/3"), &tag("AI", "Agents"), r, &names)?; // Robotics source, sorted into AI: kept
            db::apply_tag(c, id("https://a.com/1"), &tag("AI", "Agents"), r, &names)?;
            db::set_done(c, id("https://r.com/2"), true)?; // in My Bucket: kept
            Ok(())
        }).unwrap();
        let robotics_sources = core.sources().iter().filter(|s| s.domain_hint == "Robotics").count() as i64;
        assert!(robotics_sources > 0);
        let u = core.domain_usage("Robotics").unwrap();
        assert_eq!((u.sources, u.articles, u.kept_in_bucket, u.topics), (robotics_sources, 2, 1, 1));

        core.save_domains(vec![d("Physical AI"), d("AI")], vec![], vec!["Robotics".into()]).unwrap();
        assert!(!core.sources().iter().any(|s| s.domain_hint == "Robotics"), "sources removed");
        let (urls, topics): (Vec<String>, Vec<String>) = core.with_db(|c| {
            let urls = c.prepare("SELECT url FROM items ORDER BY url")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            let topics = c.prepare("SELECT name FROM topics ORDER BY name")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
            Ok((urls, topics))
        }).unwrap();
        assert_eq!(urls, vec!["https://a.com/1", "https://r.com/2", "https://r.com/3"]);
        assert_eq!(topics, vec!["Agents", "Bucket Topic"], "Robot Arms deleted; the bucket item's topic kept");
        // Not remembered as deleted: the same links can be fetched again later.
        let again = core.with_db(|c| { let r = db::start_refresh(c)?; db::insert_items(c, &[raw("https://r.com/1", "AI")], r) }).unwrap();
        assert_eq!(again, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod dedupe_live {
    use super::*;

    /// Runs the one-time duplicate pass on a COPY of real data and lists every merged story.
    /// `TU_LIVE_DIR=… cargo test --no-default-features live_dedupe -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_dedupe() {
        let dir = std::env::var("TU_LIVE_DIR").expect("TU_LIVE_DIR (a copy of the data folder)");
        let core = Core::open(std::path::Path::new(&dir)).unwrap(); // runs backfill_dedupe
        let rows: Vec<(i64, String, String, i64, String, String)> = core
            .with_db(|c| {
                let mut st = c.prepare(
                    "SELECT m.id, m.source, m.title, d.id, d.source, d.title FROM items d JOIN items m ON m.id=d.dup_of ORDER BY m.id",
                )?;
                let r = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(r)
            })
            .unwrap();
        let total: i64 = core.with_db(|c| Ok(c.query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))?)).unwrap();
        println!("articles: {total}  duplicates merged: {}", rows.len());
        for (mid, ms, mt, did, ds, dt) in &rows {
            println!("MAIN {mid} [{ms}] {mt}\n  DUP {did} [{ds}] {dt}");
        }
    }
}

#[cfg(test)]
mod rank_live {
    use super::*;

    /// Leave-one-out on a COPY of real data: for each Done article, train without it and report
    /// where it ranks among all articles (random ≈ 50th percentile). Also prints the top 10.
    /// `TU_LIVE_DIR=… cargo test --no-default-features live_rank -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_rank() {
        let dir = std::env::var("TU_LIVE_DIR").expect("TU_LIVE_DIR (a copy of the data folder)");
        let core = Core::open(std::path::Path::new(&dir)).unwrap(); // seeds ratings, scores
        let model = core.settings().embed_model;
        let (liked, disliked) = core.with_db(db::rating_counts).unwrap();
        println!("signals: {liked} liked, {disliked} disliked");
        let done: Vec<(i64, String)> = core
            .with_db(|c| {
                let mut st = c.prepare("SELECT r.item_id, r.url_key FROM ratings r JOIN items i ON i.id=r.item_id WHERE i.done_at IS NOT NULL")?;
                let r = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(r)
            })
            .unwrap();
        let targets = core.with_db(|c| db::score_targets(c, &model)).unwrap();
        let mut pcts = vec![];
        for (id, key) in &done {
            let ex: Vec<crate::rank::Example> = core
                .with_db(|c| {
                    c.execute("CREATE TEMP TABLE IF NOT EXISTS held(k TEXT)", [])?;
                    c.execute("DELETE FROM held", [])?;
                    c.execute("INSERT INTO held VALUES (?1)", rusqlite::params![key])?;
                    c.execute("UPDATE ratings SET url_key='held:'||url_key WHERE url_key IN (SELECT k FROM held)", [])?;
                    let r = db::rating_examples(c, &model);
                    // put it back unchanged: the held-out rating must not be used
                    c.execute("UPDATE ratings SET url_key=substr(url_key,6) WHERE url_key LIKE 'held:%'", [])?;
                    r
                })
                .unwrap();
            // drop the held-out example (matched by its stored title)
            let title: String = core.with_db(|c| Ok(c.query_row("SELECT title FROM items WHERE id=?1", rusqlite::params![id], |r| r.get(0))?)).unwrap();
            let ex: Vec<_> = ex.into_iter().filter(|e| e.title != title).collect();
            if let Some(m) = crate::rank::train(&ex) {
                let s = crate::rank::score_all(&m, &targets);
                if let Some(x) = s.iter().find(|x| x.0 == *id) {
                    pcts.push(x.1);
                    println!("  Done article {id}: percentile {}", x.1);
                }
            }
        }
        if !pcts.is_empty() {
            let mut p = pcts.clone();
            p.sort_by(|a, b| a.total_cmp(b));
            println!("held-out Done articles: {}  mean percentile {:.1}  median {:.1}  (random ≈ 50)", p.len(), p.iter().sum::<f32>() / p.len() as f32, p[p.len() / 2]);
        }
        let top = core
            .with_db(|c| db::list_items(c, &db::ItemFilter { sort: Some("foryou".into()), limit: 10, ..Default::default() }))
            .unwrap();
        println!("top 10 For you:");
        for it in top {
            println!("  {:>3} {} | {}", it.score.unwrap_or(-1.0), it.title.chars().take(60).collect::<String>(), it.score_why.unwrap_or_default());
        }
    }
}

#[cfg(test)]
mod grouping_live {
    use super::*;
    use rusqlite::params;

    /// Replays grouping on a COPY of real data: un-groups the N most recent AI-grouped articles,
    /// groups them again with TU_MODE (fast | hybrid | ai), and compares with the AI's original domain.
    /// `TU_LIVE_DIR=… TU_MODE=fast TU_N=100 cargo test --no-default-features live_grouping -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_grouping() {
        let dir = std::env::var("TU_LIVE_DIR").unwrap();
        let mode = std::env::var("TU_MODE").unwrap_or("fast".into());
        let n: usize = std::env::var("TU_N").ok().and_then(|x| x.parse().ok()).unwrap_or(100);
        let core = Core::open(std::path::Path::new(&dir)).unwrap();
        let picked: Vec<(i64, String)> = core
            .with_db(|c| {
                // TU_SAMPLE=spread → every ~6th grouped article (all domains) instead of the most recent
                let order = if std::env::var("TU_SAMPLE").as_deref() == Ok("spread") { "(id*7919)%997" } else { "id DESC" };
                let mut st = c.prepare(&format!("SELECT id, domain FROM items WHERE tagged=1 AND domain IS NOT NULL AND COALESCE(tag_method,'ai')='ai' ORDER BY {order} LIMIT ?1"))?;
                let rows = st.query_map(params![n as i64], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
                for (id, _) in &rows {
                    c.execute("DELETE FROM item_topics WHERE item_id=?1", params![id])?;
                    c.execute("UPDATE items SET tagged=0, domain=NULL, tag_method=NULL WHERE id=?1", params![id])?;
                    c.execute("DELETE FROM item_vectors WHERE item_id=?1", params![id])?;
                }
                db::recount_topics(c)?;
                Ok(rows)
            })
            .unwrap();
        let ids: std::collections::HashSet<i64> = picked.iter().map(|p| p.0).collect();
        let pending: Vec<db::UntaggedItem> = core.with_db(|c| db::untagged_items(c, 100_000)).unwrap().into_iter().filter(|p| ids.contains(&p.id)).collect();
        let s = core.settings();
        let domains = s.domains.clone();
        let names: Vec<String> = domains.iter().map(|d| d.name.clone()).collect();
        let emit = |_: &str, m: String, _: usize, _: usize| println!("  · {m}");
        let t = std::time::Instant::now();
        let (mut fast_n, mut new_t, mut to_ai) = (0, 0, pending.clone());
        if mode != "ai" {
            let share = if mode == "hybrid" { s.hybrid_ai_share } else { 0.0 };
            let out = core.fast_group(&pending, 9999, &domains, share, &emit).await.unwrap();
            fast_n = out.tagged;
            new_t = out.new_topics;
            to_ai = out.to_ai;
        }
        let t_fast = t.elapsed();
        if !to_ai.is_empty() {
            let ai = core.active_ai().unwrap();
            let sys = prompts::tag_system(&domains);
            let sch = prompts::tag_schema(&domains);
            for b in to_ai.chunks(ai.provider().tag_batch()) {
                let topics = core.with_db(|c| db::topic_names(c, 250)).unwrap();
                match ai.tag_items(b, &topics, &sys, sch.clone()).await {
                    Ok((res, _)) => core
                        .with_db(|c| {
                            for r in &res {
                                if let Some(it) = b.get((r.reference - 1) as usize) {
                                    db::apply_tag(c, it.id, r, 9999, &names)?;
                                }
                            }
                            Ok(())
                        })
                        .unwrap(),
                    Err(e) => println!("  AI batch error: {e}"),
                }
            }
        }
        let total = t.elapsed();
        let now: std::collections::HashMap<i64, Option<String>> = core
            .with_db(|c| {
                let mut st = c.prepare("SELECT id, domain FROM items WHERE id IN (SELECT value FROM json_each(?1))")?;
                let j = serde_json::to_string(&ids.iter().collect::<Vec<_>>()).unwrap();
                let r = st.query_map(params![j], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
                Ok(r)
            })
            .unwrap();
        let agree = picked.iter().filter(|(id, d)| now.get(id).and_then(|x| x.as_ref()) == Some(d)).count();
        let grouped = now.values().filter(|d| d.is_some()).count();
        let with_topic: i64 = core
            .with_db(|c| Ok(c.query_row(&format!("SELECT COUNT(DISTINCT item_id) FROM item_topics WHERE item_id IN ({})", ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")), [], |r| r.get(0))?))
            .unwrap();
        let new_names: Vec<String> = core
            .with_db(|c| {
                let mut st = c.prepare("SELECT name FROM topics WHERE first_refresh_id=9999")?;
                let names: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
                Ok(names)
            })
            .unwrap();
        println!(
            "\nMODE={mode} N={n}: total {:.1}s (fast part {:.1}s) · grouped {grouped}/{n} · fast={fast_n} ai={} · domain agreement with original AI {:.1}% · with a topic {with_topic} · new topics {new_t}: {:?}",
            total.as_secs_f32(), t_fast.as_secs_f32(), to_ai.len(), agree as f32 * 100.0 / n as f32, new_names
        );
    }
}
