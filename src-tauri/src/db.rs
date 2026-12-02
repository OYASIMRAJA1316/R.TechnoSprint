//! SQLite storage: items, topics, item↔topic links, refresh log, usage.
use crate::models::*;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS items(
  id INTEGER PRIMARY KEY,
  url_key TEXT NOT NULL UNIQUE,
  url TEXT NOT NULL,
  title TEXT NOT NULL,
  source TEXT NOT NULL,
  published_at INTEGER,
  fetched_at INTEGER NOT NULL,
  snippet TEXT NOT NULL DEFAULT '',
  domain_hint TEXT NOT NULL DEFAULT '',
  domain TEXT,
  summary TEXT,
  importance INTEGER,
  tagged INTEGER NOT NULL DEFAULT 0,
  refresh_id INTEGER
);
CREATE INDEX IF NOT EXISTS idx_items_tagged ON items(tagged);
CREATE INDEX IF NOT EXISTS idx_items_refresh ON items(refresh_id);
CREATE TABLE IF NOT EXISTS topics(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  domain TEXT NOT NULL,
  first_seen INTEGER NOT NULL,
  last_seen INTEGER NOT NULL,
  first_refresh_id INTEGER,
  item_count INTEGER NOT NULL DEFAULT 0,
  seen INTEGER NOT NULL DEFAULT 0,
  card_json TEXT,
  card_generated_at INTEGER,
  card_item_count INTEGER
);
CREATE TABLE IF NOT EXISTS item_topics(
  item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
  topic_id INTEGER NOT NULL REFERENCES topics(id) ON DELETE CASCADE,
  PRIMARY KEY(item_id, topic_id)
);
CREATE INDEX IF NOT EXISTS idx_it_topic ON item_topics(topic_id);
CREATE TABLE IF NOT EXISTS refresh_log(
  id INTEGER PRIMARY KEY,
  started_at INTEGER NOT NULL,
  finished_at INTEGER,
  new_items INTEGER NOT NULL DEFAULT 0,
  new_topics INTEGER NOT NULL DEFAULT 0,
  tagged INTEGER NOT NULL DEFAULT 0,
  cost_usd REAL NOT NULL DEFAULT 0,
  errors TEXT NOT NULL DEFAULT '[]'
);
CREATE TABLE IF NOT EXISTS source_status(
  source_id TEXT PRIMARY KEY,
  at INTEGER NOT NULL,
  items INTEGER NOT NULL,
  error TEXT
);
CREATE TABLE IF NOT EXISTS usage_log(
  id INTEGER PRIMARY KEY,
  at INTEGER NOT NULL,
  kind TEXT NOT NULL,
  model TEXT NOT NULL,
  input_tokens INTEGER NOT NULL,
  output_tokens INTEGER NOT NULL,
  web_searches INTEGER NOT NULL DEFAULT 0,
  cost_usd REAL NOT NULL
);
"#;

/// Columns/tables added after the first release; applied to existing databases.
fn migrate(c: &Connection) -> Result<()> {
    let has = |col: &str| -> Result<bool> {
        let mut st = c.prepare("SELECT 1 FROM pragma_table_info('items') WHERE name=?1")?;
        Ok(st.exists(params![col])?)
    };
    if !has("read_at")? {
        c.execute_batch("ALTER TABLE items ADD COLUMN read_at INTEGER")?;
    }
    if !has("done_at")? {
        c.execute_batch("ALTER TABLE items ADD COLUMN done_at INTEGER")?;
    }
    if !has("explainer_json")? {
        c.execute_batch("ALTER TABLE items ADD COLUMN explainer_json TEXT; ALTER TABLE items ADD COLUMN explained_at INTEGER;")?;
    }
    if !has("tag_method")? {
        // 'ai' = grouped by the chat model, 'embed' = grouped by Fast grouping (NULL = older AI grouping)
        c.execute_batch("ALTER TABLE items ADD COLUMN tag_method TEXT;")?;
    }
    let has_col = |table: &str, col: &str| -> Result<bool> {
        let mut st = c.prepare(&format!("SELECT 1 FROM pragma_table_info('{table}') WHERE name=?1"))?;
        Ok(st.exists(params![col])?)
    };
    if !has_col("refresh_log", "scope")? {
        // JSON list of the domains a refresh covered ('[]' = all)
        c.execute_batch("ALTER TABLE refresh_log ADD COLUMN scope TEXT NOT NULL DEFAULT '[]';")?;
    }
    if !has_col("items", "dup_of")? {
        // Near-duplicates: dup_of = id of the story's main copy (NULL = a main article);
        // not_dup = the user said "Not a duplicate" (never merged again).
        c.execute_batch(
            "ALTER TABLE items ADD COLUMN dup_of INTEGER;
             ALTER TABLE items ADD COLUMN not_dup INTEGER NOT NULL DEFAULT 0;
             CREATE INDEX IF NOT EXISTS idx_items_dup_of ON items(dup_of);",
        )?;
    }
    if !has_col("items", "score")? {
        // "For you" score 0–100 (NULL = not personalised yet) and the reason shown with it.
        c.execute_batch("ALTER TABLE items ADD COLUMN score REAL; ALTER TABLE items ADD COLUMN score_why TEXT;")?;
    }
    // Ratings live apart from articles (keyed by link), so they survive delete and the 60-day
    // cleanup. explicit = 👍 1 / 👎 -1 / 0; implicit = sum of Done, Explain, open, delete signals.
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS ratings(
           url_key TEXT PRIMARY KEY,
           item_id INTEGER,
           title TEXT NOT NULL,
           source TEXT NOT NULL,
           topics TEXT NOT NULL DEFAULT '[]',
           vec BLOB,
           explicit INTEGER NOT NULL DEFAULT 0,
           implicit REAL NOT NULL DEFAULT 0,
           at INTEGER NOT NULL);",
    )?;
    if !has_col("usage_log", "provider")? {
        // Provider label that made the call ('' = older rows: inferred from the model name)
        c.execute_batch("ALTER TABLE usage_log ADD COLUMN provider TEXT NOT NULL DEFAULT '';")?;
    }
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS item_vectors(
           item_id INTEGER PRIMARY KEY REFERENCES items(id) ON DELETE CASCADE,
           model TEXT NOT NULL,
           vec BLOB NOT NULL);",
    )?;
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS deleted_urls(url_key TEXT PRIMARY KEY, at INTEGER NOT NULL);
         CREATE INDEX IF NOT EXISTS idx_items_done ON items(done_at);",
    )?;
    Ok(())
}

pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(SCHEMA)?;
    migrate(&conn)?;
    Ok(conn)
}

pub fn open_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(SCHEMA)?;
    migrate(&conn)?;
    Ok(conn)
}

/// Dedupe key for a URL: no scheme, no www, no tracking params, no fragment,
/// no trailing slash; arXiv pdf/versioned links collapse to the abs id.
pub fn url_key(url: &str) -> String {
    let mut u = url.trim().to_lowercase();
    if let Some(i) = u.find('#') {
        u.truncate(i);
    }
    for p in ["https://", "http://"] {
        if let Some(rest) = u.strip_prefix(p) {
            u = rest.to_string();
        }
    }
    if let Some(rest) = u.strip_prefix("www.") {
        u = rest.to_string();
    }
    if let Some(q) = u.find('?') {
        let (base, query) = u.split_at(q);
        let kept: Vec<&str> = query[1..]
            .split('&')
            .filter(|kv| !kv.is_empty() && !kv.starts_with("utm_") && !kv.starts_with("ref="))
            .collect();
        u = if kept.is_empty() { base.to_string() } else { format!("{}?{}", base, kept.join("&")) };
    }
    while u.ends_with('/') {
        u.pop();
    }
    if u.starts_with("arxiv.org/") || u.starts_with("export.arxiv.org/") {
        u = u.replace("export.arxiv.org/", "arxiv.org/").replace("arxiv.org/pdf/", "arxiv.org/abs/");
        if let Some(stripped) = u.strip_suffix(".pdf") {
            u = stripped.to_string();
        }
        // strip version suffix: abs/2611.01234v2 -> abs/2611.01234
        if let Some(pos) = u.rfind('v') {
            if pos > 0 && u[pos + 1..].chars().all(|c| c.is_ascii_digit()) && !u[pos + 1..].is_empty()
                && u[..pos].chars().last().map(|c| c.is_ascii_digit()).unwrap_or(false)
            {
                u.truncate(pos);
            }
        }
    }
    u
}

// ---------- refresh log ----------

pub fn start_refresh(c: &Connection) -> Result<i64> {
    start_refresh_scoped(c, &[])
}

/// Starts a refresh entry; `scope` = the domains it covers (empty = all).
pub fn start_refresh_scoped(c: &Connection, scope: &[String]) -> Result<i64> {
    c.execute("INSERT INTO refresh_log(started_at, scope) VALUES (?1, ?2)", params![now(), serde_json::to_string(scope)?])?;
    Ok(c.last_insert_rowid())
}

pub fn finish_refresh(
    c: &Connection,
    id: i64,
    new_items: i64,
    new_topics: i64,
    tagged: i64,
    cost: f64,
    errors: &[String],
) -> Result<()> {
    c.execute(
        "UPDATE refresh_log SET finished_at=?2, new_items=?3, new_topics=?4, tagged=?5, cost_usd=?6, errors=?7 WHERE id=?1",
        params![id, now(), new_items, new_topics, tagged, cost, serde_json::to_string(errors)?],
    )?;
    Ok(())
}

/// Records one AI call. `provider` is the provider's label (e.g. "DeepSeek").
pub fn log_usage(c: &Connection, provider: &str, kind: &str, model: &str, u: &Usage, cost: f64) -> Result<()> {
    c.execute(
        "INSERT INTO usage_log(at, kind, model, input_tokens, output_tokens, web_searches, cost_usd, provider) VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![now(), kind, model, u.input_tokens + u.cache_read_tokens + u.cache_write_tokens, u.output_tokens, u.web_searches, cost, provider],
    )?;
    Ok(())
}

/// Provider name inferred from the model id, for rows logged before the `provider` column existed.
pub fn provider_of_model(model: &str) -> &'static str {
    if model.starts_with("claude") {
        "Claude"
    } else if model.starts_with("gemini") {
        "Gemini"
    } else if model.starts_with("deepseek") {
        "DeepSeek"
    } else if crate::openai_compat::GROQ_MODELS.contains(&model) {
        "Groq"
    } else {
        "Local / OpenAI-compatible"
    }
}

pub fn spend_by_model(c: &Connection) -> Result<Vec<SpendRow>> {
    // Rows with an empty model were logged when no AI ran (older versions); they hold no usage.
    let mut stmt = c.prepare(
        "SELECT model, provider, COUNT(*), SUM(input_tokens), SUM(output_tokens), SUM(cost_usd) FROM usage_log
         WHERE model<>'' GROUP BY provider, model ORDER BY 6 DESC, 3 DESC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let model: String = r.get(0)?;
            let provider: String = r.get(1)?;
            Ok(SpendRow {
                provider: if provider.is_empty() { provider_of_model(&model).into() } else { provider },
                model,
                calls: r.get(2)?,
                input_tokens: r.get(3)?,
                output_tokens: r.get(4)?,
                cost_usd: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // Old rows (provider inferred) and new rows (provider stored) of the same model: one line each.
    let mut merged: Vec<SpendRow> = vec![];
    for r in rows {
        match merged.iter_mut().find(|m| m.provider == r.provider && m.model == r.model) {
            Some(m) => {
                m.calls += r.calls;
                m.input_tokens += r.input_tokens;
                m.output_tokens += r.output_tokens;
                m.cost_usd += r.cost_usd;
            }
            None => merged.push(r),
        }
    }
    merged.sort_by(|a, b| b.cost_usd.total_cmp(&a.cost_usd).then(b.calls.cmp(&a.calls)));
    Ok(merged)
}

/// Topics that hold at least one article (0 = nothing grouped yet: the first refresh).
pub fn active_topic_count(c: &Connection) -> Result<i64> {
    Ok(c.query_row("SELECT COUNT(*) FROM topics WHERE item_count>0", [], |r| r.get(0))?)
}

/// Clears the AI usage history (Updates → AI provider & usage → Clear usage). Returns rows removed.
pub fn clear_usage(c: &Connection) -> Result<usize> {
    Ok(c.execute("DELETE FROM usage_log", [])?)
}

pub fn total_cost(c: &Connection) -> Result<f64> {
    Ok(c.query_row("SELECT COALESCE(SUM(cost_usd),0) FROM usage_log", [], |r| r.get(0))?)
}

// ---------- source status ----------

pub fn set_source_status(c: &Connection, id: &str, items: i64, error: Option<&str>) -> Result<()> {
    c.execute(
        "INSERT INTO source_status(source_id, at, items, error) VALUES (?1,?2,?3,?4)
         ON CONFLICT(source_id) DO UPDATE SET at=excluded.at, items=excluded.items, error=excluded.error",
        params![id, now(), items, error],
    )?;
    Ok(())
}

pub fn source_statuses(c: &Connection) -> Result<Vec<SourceStatus>> {
    let mut stmt = c.prepare("SELECT source_id, at, items, error FROM source_status")?;
    let rows = stmt
        .query_map([], |r| Ok(SourceStatus { id: r.get(0)?, at: r.get(1)?, items: r.get(2)?, error: r.get(3)? }))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

// ---------- items ----------

/// Insert items that are not already stored. Returns how many were new.
pub fn insert_items(c: &Connection, items: &[RawItem], refresh_id: i64) -> Result<usize> {
    let t = now();
    let mut stmt = c.prepare(
        // Skips URLs the user deleted, so a Refresh does not bring them back.
        "INSERT OR IGNORE INTO items(url_key,url,title,source,published_at,fetched_at,snippet,domain_hint,refresh_id)
         SELECT ?1,?2,?3,?4,?5,?6,?7,?8,?9 WHERE NOT EXISTS (SELECT 1 FROM deleted_urls WHERE url_key=?1)",
    )?;
    let mut n = 0;
    for it in items {
        if it.title.trim().is_empty() || it.url.trim().is_empty() {
            continue;
        }
        // Clamp bogus future dates to the fetch time.
        let published = it.published_at.map(|p| p.min(t));
        n += stmt.execute(params![
            url_key(&it.url),
            it.url,
            it.title.trim(),
            it.source,
            published,
            t,
            it.snippet,
            it.domain_hint,
            refresh_id
        ])?;
    }
    Ok(n)
}

#[derive(Debug, Clone)]
pub struct UntaggedItem {
    pub id: i64,
    pub title: String,
    pub source: String,
    pub snippet: String,
    pub domain_hint: String,
}

/// Waiting articles whose source domain is in `hints` (empty = all), newest first.
pub fn untagged_items_in(c: &Connection, limit: usize, hints: &[String]) -> Result<Vec<UntaggedItem>> {
    if hints.is_empty() {
        return untagged_items(c, limit);
    }
    let mut stmt = c.prepare(
        "SELECT id,title,source,snippet,domain_hint FROM items WHERE tagged=0 AND dup_of IS NULL
         AND domain_hint IN (SELECT value FROM json_each(?2))
         ORDER BY COALESCE(published_at,fetched_at) DESC LIMIT ?1",
    )?;
    let rows = stmt
        .query_map(params![limit as i64, serde_json::to_string(hints)?], |r| {
            Ok(UntaggedItem { id: r.get(0)?, title: r.get(1)?, source: r.get(2)?, snippet: r.get(3)?, domain_hint: r.get(4)? })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn untagged_items(c: &Connection, limit: usize) -> Result<Vec<UntaggedItem>> {
    let mut stmt = c.prepare(
        "SELECT id,title,source,snippet,domain_hint FROM items WHERE tagged=0 AND dup_of IS NULL
         ORDER BY COALESCE(published_at,fetched_at) DESC LIMIT ?1",
    )?;
    let rows = stmt
        .query_map(params![limit as i64], |r| {
            Ok(UntaggedItem { id: r.get(0)?, title: r.get(1)?, source: r.get(2)?, snippet: r.get(3)?, domain_hint: r.get(4)? })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn count_untagged(c: &Connection) -> Result<i64> {
    Ok(c.query_row("SELECT COUNT(*) FROM items WHERE tagged=0 AND dup_of IS NULL", [], |r| r.get(0))?)
}

/// Topic names ordered by size, used to steer Claude toward reusing names.
pub fn topic_names(c: &Connection, limit: usize) -> Result<Vec<String>> {
    let mut stmt = c.prepare("SELECT name FROM topics ORDER BY item_count DESC, name LIMIT ?1")?;
    let rows = stmt.query_map(params![limit as i64], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(rows)
}

pub fn normalize_topic(name: &str) -> String {
    let cleaned: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
    cleaned.trim_matches(|c: char| c == '.' || c == ',' || c == '"' || c == '\'').to_string()
}

/// Matches the AI's answer to a configured domain (case-insensitive); unknown → first domain.
fn normalize_domain(d: &str, domains: &[String]) -> String {
    domains
        .iter()
        .find(|x| x.eq_ignore_ascii_case(d.trim()))
        .or_else(|| domains.first())
        .cloned()
        .unwrap_or_else(|| d.trim().to_string())
}

/// Store Claude's tagging for one item. Returns the number of topics created.
pub fn apply_tag(c: &Connection, item_id: i64, tag: &TagResult, refresh_id: i64, domains: &[String]) -> Result<usize> {
    let t = now();
    if !tag.relevant {
        c.execute(
            "UPDATE items SET tagged=1, tag_method='ai', domain='Other', summary=?2, importance=?3 WHERE id=?1",
            params![item_id, tag.summary, tag.importance.clamp(1, 5)],
        )?;
        return Ok(0);
    }
    let domain = normalize_domain(&tag.domain, domains);
    c.execute(
        "UPDATE items SET tagged=1, tag_method='ai', domain=?2, summary=?3, importance=?4 WHERE id=?1",
        params![item_id, domain, tag.summary, tag.importance.clamp(1, 5)],
    )?;
    let item_time: i64 = c.query_row(
        "SELECT COALESCE(published_at,fetched_at) FROM items WHERE id=?1",
        params![item_id],
        |r| r.get(0),
    )?;
    let mut created = 0;
    for raw in tag.topics.iter().take(3) {
        let name = normalize_topic(raw);
        if name.len() < 2 || name.len() > 60 {
            continue;
        }
        let existing: Option<i64> =
            c.query_row("SELECT id FROM topics WHERE name=?1", params![name], |r| r.get(0)).optional()?;
        let topic_id = match existing {
            Some(id) => id,
            None => {
                c.execute(
                    "INSERT INTO topics(name,domain,first_seen,last_seen,first_refresh_id) VALUES (?1,?2,?3,?3,?4)",
                    params![name, domain, t, refresh_id],
                )?;
                created += 1;
                c.last_insert_rowid()
            }
        };
        let linked = c.execute(
            "INSERT OR IGNORE INTO item_topics(item_id,topic_id) VALUES (?1,?2)",
            params![item_id, topic_id],
        )?;
        if linked > 0 {
            c.execute(
                "UPDATE topics SET item_count=item_count+1, last_seen=MAX(last_seen, ?2) WHERE id=?1",
                params![topic_id, item_time],
            )?;
        }
    }
    Ok(created)
}

// ---------- fast grouping (embeddings) ----------

pub fn vectors(c: &Connection, model: &str) -> Result<HashMap<i64, Vec<f32>>> {
    let mut st = c.prepare("SELECT item_id, vec FROM item_vectors WHERE model=?1")?;
    let rows = st.query_map(params![model], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
    let mut out = HashMap::new();
    for row in rows {
        let (id, b) = row?;
        out.insert(id, crate::embed::from_blob(&b));
    }
    Ok(out)
}

pub fn save_vectors(c: &Connection, model: &str, list: &[(i64, Vec<f32>)]) -> Result<()> {
    let mut st = c.prepare("INSERT OR REPLACE INTO item_vectors(item_id, model, vec) VALUES (?1,?2,?3)")?;
    for (id, v) in list {
        st.execute(params![id, model, crate::embed::to_blob(v)])?;
    }
    Ok(())
}

/// Already-grouped articles: (id, title, snippet, domain, grouped_by_ai).
pub fn labelled(c: &Connection) -> Result<Vec<(i64, String, String, String, bool)>> {
    let mut st = c.prepare("SELECT id, title, snippet, domain, COALESCE(tag_method,'ai')='ai' FROM items WHERE tagged=1 AND domain IS NOT NULL AND dup_of IS NULL")?;
    let rows = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// (topic_id, topic domain, item_id) for every topic link.
pub fn topic_members(c: &Connection) -> Result<Vec<(i64, String, i64)>> {
    let mut st = c.prepare("SELECT t.id, t.domain, it.item_id FROM item_topics it JOIN topics t ON t.id=it.topic_id")?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn recent_titles(c: &Connection, limit: usize) -> Result<Vec<String>> {
    let mut st = c.prepare("SELECT title FROM items ORDER BY fetched_at DESC LIMIT ?1")?;
    let rows = st.query_map(params![limit as i64], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(rows)
}

/// Existing topic id by name, or a new topic. Returns (id, created).
pub fn topic_for_name(c: &Connection, name: &str, domain: &str, refresh_id: i64) -> Result<(i64, bool)> {
    let name = normalize_topic(name);
    if let Some(id) = c.query_row("SELECT id FROM topics WHERE name=?1", params![name], |r| r.get(0)).optional()? {
        return Ok((id, false));
    }
    let t = now();
    c.execute(
        "INSERT INTO topics(name,domain,first_seen,last_seen,first_refresh_id) VALUES (?1,?2,?3,?3,?4)",
        params![name, domain, t, refresh_id],
    )?;
    Ok((c.last_insert_rowid(), true))
}

/// Stores a Fast-grouping result for one article.
pub fn apply_fast(c: &Connection, item_id: i64, domain: &str, summary: &str, importance: i64, topic_ids: &[i64]) -> Result<()> {
    c.execute(
        "UPDATE items SET tagged=1, tag_method='embed', domain=?2, summary=?3, importance=?4 WHERE id=?1",
        params![item_id, domain, summary, importance.clamp(1, 5)],
    )?;
    let item_time: i64 = c.query_row("SELECT COALESCE(published_at,fetched_at) FROM items WHERE id=?1", params![item_id], |r| r.get(0))?;
    for tid in topic_ids {
        if c.execute("INSERT OR IGNORE INTO item_topics(item_id,topic_id) VALUES (?1,?2)", params![item_id, tid])? > 0 {
            c.execute("UPDATE topics SET item_count=item_count+1, last_seen=MAX(last_seen, ?2) WHERE id=?1", params![tid, item_time])?;
        }
    }
    Ok(())
}

// ---------- queries for the UI ----------

const ITEM_COLS: &str =
    "i.id,i.url,i.title,i.source,i.published_at,i.fetched_at,i.domain,i.summary,i.snippet,i.importance,i.refresh_id,i.read_at,i.done_at,i.explained_at,\
     i.dup_of,(SELECT COUNT(*) FROM items d WHERE d.dup_of=i.id),\
     COALESCE((SELECT r.explicit FROM ratings r WHERE r.url_key=i.url_key),0),i.score,i.score_why";

fn row_to_item(r: &rusqlite::Row) -> rusqlite::Result<Item> {
    Ok(Item {
        id: r.get(0)?,
        url: r.get(1)?,
        title: r.get(2)?,
        source: r.get(3)?,
        published_at: r.get(4)?,
        fetched_at: r.get(5)?,
        domain: r.get(6)?,
        summary: r.get(7)?,
        snippet: r.get(8)?,
        importance: r.get(9)?,
        refresh_id: r.get(10)?,
        read_at: r.get(11)?,
        done_at: r.get(12)?,
        explained_at: r.get(13)?,
        dup_of: r.get(14)?,
        dup_count: r.get(15)?,
        rating: r.get(16)?,
        score: r.get(17)?,
        score_why: r.get(18)?,
        topics: vec![],
    })
}

fn attach_topics(c: &Connection, items: &mut [Item]) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    let ids: Vec<String> = items.iter().map(|i| i.id.to_string()).collect();
    let sql = format!(
        "SELECT it.item_id, t.id, t.name FROM item_topics it JOIN topics t ON t.id=it.topic_id WHERE it.item_id IN ({})",
        ids.join(",")
    );
    let mut stmt = c.prepare(&sql)?;
    let mut map: HashMap<i64, Vec<TopicRef>> = HashMap::new();
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, TopicRef { id: r.get(1)?, name: r.get(2)? })))?;
    for row in rows {
        let (iid, t) = row?;
        map.entry(iid).or_default().push(t);
    }
    for it in items.iter_mut() {
        it.topics = map.remove(&it.id).unwrap_or_default();
    }
    Ok(())
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ItemFilter {
    pub domain: Option<String>,
    pub topic_id: Option<i64>,
    pub query: Option<String>,
    pub refresh_id: Option<i64>,
    pub include_other: bool,
    pub limit: usize,
    pub offset: usize,
    /// Source name (as shown in the feed).
    pub source: Option<String>,
    /// Only items from the last N days.
    pub since_days: Option<i64>,
    pub min_importance: Option<i64>,
    /// "unread" | "read" | "done" | "notdone"
    pub status: Option<String>,
    /// "newest" (default) | "importance" | "done" | "foryou"
    pub sort: Option<String>,
    /// Only research papers (see `PAPER_URL`).
    pub papers: bool,
}

/// Links that are research papers: arXiv, Hugging Face papers, DOI pages, OpenReview, Nature articles,
/// IEEE Xplore, bioRxiv / medRxiv.
const PAPER_URL: &str = "(i.url LIKE '%arxiv.org/%' OR i.url LIKE '%huggingface.co/papers/%' OR i.url LIKE '%doi.org/%' \
    OR i.url LIKE '%/doi/%' OR i.url LIKE '%openreview.net/%' OR i.url LIKE '%nature.com/articles/%' \
    OR i.url LIKE '%ieeexplore.ieee.org/%' OR i.url LIKE '%biorxiv.org/%' OR i.url LIKE '%medrxiv.org/%')";

/// FROM/WHERE part shared by list, count and bulk delete.
fn item_where(f: &ItemFilter) -> (String, Vec<rusqlite::types::Value>) {
    let mut sql = String::from(" FROM items i");
    let mut conds: Vec<String> = vec![];
    let mut args: Vec<rusqlite::types::Value> = vec![];
    if let Some(tid) = f.topic_id {
        sql.push_str(" JOIN item_topics x ON x.item_id=i.id");
        conds.push("x.topic_id=?".into());
        args.push(tid.into());
    }
    if let Some(d) = &f.domain {
        conds.push("i.domain=?".into());
        args.push(d.clone().into());
    } else if !f.include_other {
        conds.push("(i.domain IS NULL OR i.domain<>'Other')".into());
    }
    if let Some(q) = f.query.as_ref().filter(|q| !q.trim().is_empty()) {
        conds.push("(i.title LIKE ? OR i.summary LIKE ? OR i.snippet LIKE ?)".into());
        let pat = format!("%{}%", q.trim());
        args.push(pat.clone().into());
        args.push(pat.clone().into());
        args.push(pat.into());
    }
    if let Some(r) = f.refresh_id {
        conds.push("i.refresh_id=?".into());
        args.push(r.into());
    }
    if let Some(src) = f.source.as_ref().filter(|s| !s.is_empty()) {
        conds.push("i.source=?".into());
        args.push(src.clone().into());
    }
    if let Some(days) = f.since_days.filter(|d| *d > 0) {
        conds.push("COALESCE(i.published_at,i.fetched_at) > ?".into());
        args.push((now() - days * 86400).into());
    }
    if let Some(m) = f.min_importance.filter(|m| *m > 0) {
        conds.push("COALESCE(i.importance,0) >= ?".into());
        args.push(m.into());
    }
    match f.status.as_deref() {
        Some("unread") => conds.push("i.read_at IS NULL AND i.done_at IS NULL".into()),
        Some("read") => conds.push("i.read_at IS NOT NULL".into()),
        Some("done") => conds.push("i.done_at IS NOT NULL".into()),
        Some("notdone") => conds.push("i.done_at IS NULL".into()),
        _ => {}
    }
    if f.papers {
        conds.push(PAPER_URL.into());
    }
    // Duplicates are listed under their story's main copy, except when filtering by their source.
    if f.source.as_ref().map_or(true, |s| s.is_empty()) {
        conds.push("i.dup_of IS NULL".into());
    }
    if !conds.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&conds.join(" AND "));
    }
    (sql, args)
}

pub fn list_items(c: &Connection, f: &ItemFilter) -> Result<Vec<Item>> {
    let (from, mut args) = item_where(f);
    let order = match f.sort.as_deref() {
        Some("importance") => "COALESCE(i.importance,0) DESC, COALESCE(i.published_at,i.fetched_at) DESC",
        Some("done") => "i.done_at DESC",
        Some("foryou") => "COALESCE(i.score,-1) DESC, COALESCE(i.published_at,i.fetched_at) DESC",
        _ => "COALESCE(i.published_at,i.fetched_at) DESC",
    };
    let sql = format!("SELECT {ITEM_COLS}{from} ORDER BY {order} LIMIT ? OFFSET ?");
    args.push((if f.limit == 0 { 200 } else { f.limit } as i64).into());
    args.push((f.offset as i64).into());
    let mut stmt = c.prepare(&sql)?;
    let mut items = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), row_to_item)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    attach_topics(c, &mut items)?;
    Ok(items)
}

pub fn count_items(c: &Connection, f: &ItemFilter) -> Result<i64> {
    let (from, args) = item_where(f);
    Ok(c.query_row(&format!("SELECT COUNT(*){from}"), rusqlite::params_from_iter(args.iter()), |r| r.get(0))?)
}

pub fn item_sources(c: &Connection) -> Result<Vec<String>> {
    let mut st = c.prepare("SELECT DISTINCT source FROM items ORDER BY source")?;
    let rows = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(rows)
}

pub fn set_read(c: &Connection, id: i64, read: bool) -> Result<()> {
    c.execute("UPDATE items SET read_at = CASE WHEN ?2 THEN COALESCE(read_at, ?3) ELSE NULL END WHERE id=?1", params![id, read, now()])?;
    Ok(())
}

/// Done = saved in My Bucket (also counts as read).
pub fn set_done(c: &Connection, id: i64, done: bool) -> Result<()> {
    c.execute(
        "UPDATE items SET done_at = CASE WHEN ?2 THEN ?3 ELSE NULL END, read_at = COALESCE(read_at, CASE WHEN ?2 THEN ?3 END) WHERE id=?1",
        params![id, done, now()],
    )?;
    Ok(())
}

// ---------- near-duplicates (stories) ----------

/// Removes duplicates whose main copy no longer exists (deleted or cleaned up).
pub fn delete_orphan_dups(c: &Connection) -> Result<usize> {
    c.execute("DELETE FROM item_topics WHERE item_id IN (SELECT id FROM items WHERE dup_of IS NOT NULL AND dup_of NOT IN (SELECT id FROM items))", [])?;
    Ok(c.execute("DELETE FROM items WHERE dup_of IS NOT NULL AND dup_of NOT IN (SELECT id FROM items)", [])?)
}

/// (id, title, snippet) of the articles stored by one refresh.
pub fn refresh_items(c: &Connection, refresh_id: i64) -> Result<Vec<(i64, String, String)>> {
    let mut st = c.prepare("SELECT id, title, snippet FROM items WHERE refresh_id=?1")?;
    let rows = st.query_map(params![refresh_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Articles from `since` on (plus the main copies of duplicates in that range), for de-duplication.
pub fn dedupe_candidates(c: &Connection, since: i64) -> Result<Vec<crate::dedupe::Cand>> {
    let mut st = c.prepare(
        "SELECT id, source, url, title, COALESCE(published_at,fetched_at), length(snippet), not_dup FROM items
         WHERE (domain IS NULL OR domain<>'Other')
           AND (COALESCE(published_at,fetched_at) >= ?1
                OR id IN (SELECT dup_of FROM items WHERE dup_of IS NOT NULL AND COALESCE(published_at,fetched_at) >= ?1))
         ORDER BY COALESCE(published_at,fetched_at)",
    )?;
    let rows = st
        .query_map(params![since], |r| {
            Ok(crate::dedupe::Cand {
                id: r.get(0)?,
                source: r.get(1)?,
                url: r.get(2)?,
                title: r.get(3)?,
                ts: r.get(4)?,
                snippet_len: r.get::<_, i64>(5)? as usize,
                not_dup: r.get::<_, i64>(6)? != 0,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Existing (duplicate, main) links.
pub fn dup_links(c: &Connection) -> Result<Vec<(i64, i64)>> {
    let mut st = c.prepare("SELECT id, dup_of FROM items WHERE dup_of IS NOT NULL")?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Saves stories as (main, duplicates). When the main copy is not grouped yet but a duplicate is
/// (e.g. a publisher's article arrives after the Google News copy), the duplicate's domain, topics,
/// explainer, Done and read state move to the main copy, so nothing the user or the AI did is lost.
/// Returns how many articles became duplicates.
pub fn apply_stories(c: &Connection, stories: &[(i64, Vec<i64>)]) -> Result<usize> {
    c.execute_batch("BEGIN")?;
    let res = (|| -> Result<usize> {
        let mut changed = 0;
        for (main, dups) in stories {
            c.execute("UPDATE items SET dup_of=NULL WHERE id=?1", params![main])?;
            for d in dups {
                let was: Option<i64> = c.query_row("SELECT dup_of FROM items WHERE id=?1", params![d], |r| r.get(0))?;
                if was != Some(*main) {
                    changed += 1;
                }
                let main_tagged: i64 = c.query_row("SELECT tagged FROM items WHERE id=?1", params![main], |r| r.get(0))?;
                let dup_tagged: i64 = c.query_row("SELECT tagged FROM items WHERE id=?1", params![d], |r| r.get(0))?;
                if main_tagged == 0 && dup_tagged == 1 {
                    c.execute(
                        "UPDATE items SET (domain, summary, importance, tagged, tag_method) =
                           (SELECT domain, summary, importance, 1, tag_method FROM items WHERE id=?2) WHERE id=?1",
                        params![main, d],
                    )?;
                    c.execute("UPDATE OR IGNORE item_topics SET item_id=?1 WHERE item_id=?2", params![main, d])?;
                }
                c.execute(
                    "UPDATE items SET
                       explainer_json = COALESCE(explainer_json, (SELECT explainer_json FROM items WHERE id=?2)),
                       explained_at   = COALESCE(explained_at,   (SELECT explained_at   FROM items WHERE id=?2)),
                       done_at        = COALESCE(done_at,        (SELECT done_at        FROM items WHERE id=?2)),
                       read_at        = COALESCE(read_at,        (SELECT read_at        FROM items WHERE id=?2))
                     WHERE id=?1",
                    params![main, d],
                )?;
                c.execute("UPDATE items SET dup_of=?1 WHERE dup_of=?2", params![main, d])?;
                c.execute("DELETE FROM item_topics WHERE item_id=?1", params![d])?;
                c.execute("UPDATE items SET dup_of=?1 WHERE id=?2", params![main, d])?;
            }
        }
        sync_dups(c)?;
        Ok(changed)
    })();
    c.execute_batch(if res.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
    res
}

/// Duplicates take their main copy's domain once it is grouped (they add no topic links, so topic
/// counts and charts count each story once). Topic counts are refreshed.
pub fn sync_dups(c: &Connection) -> Result<()> {
    c.execute(
        "UPDATE items SET domain=(SELECT m.domain FROM items m WHERE m.id=items.dup_of), tagged=1, tag_method='dup'
         WHERE dup_of IS NOT NULL AND (SELECT m.tagged FROM items m WHERE m.id=items.dup_of)=1",
        [],
    )?;
    recount_topics(c)
}

/// The other copies of a story (shown under "+N sources").
pub fn item_dups(c: &Connection, id: i64) -> Result<Vec<Item>> {
    let mut st = c.prepare(&format!("SELECT {ITEM_COLS} FROM items i WHERE i.dup_of=?1 ORDER BY COALESCE(i.published_at,i.fetched_at)"))?;
    let rows = st.query_map(params![id], row_to_item)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// "Not a duplicate": the article becomes its own story again, is grouped on the next refresh and
/// is never merged again.
pub fn split_dup(c: &Connection, id: i64) -> Result<()> {
    c.execute(
        "UPDATE items SET dup_of=NULL, not_dup=1, tagged=0, domain=NULL, tag_method=NULL WHERE id=?1 AND dup_of IS NOT NULL",
        params![id],
    )?;
    Ok(())
}

// ---------- ratings and "For you" ----------

/// Records a rating signal for an article: `explicit` = Some(1 / -1 / 0) for 👍 / 👎 / clear,
/// `implicit` = a weak signal added to earlier ones (kept within ±2). The article's title, source,
/// topics and vector are copied, so the signal still counts after the article is deleted.
pub fn record_signal(c: &Connection, item_id: i64, explicit: Option<i64>, implicit: f64, model: &str) -> Result<()> {
    c.execute(
        "INSERT INTO ratings(url_key, item_id, title, source, topics, vec, explicit, implicit, at)
         SELECT i.url_key, i.id, i.title, i.source,
                (SELECT COALESCE(json_group_array(t.name), '[]') FROM item_topics it JOIN topics t ON t.id=it.topic_id WHERE it.item_id=i.id),
                (SELECT v.vec FROM item_vectors v WHERE v.item_id=i.id AND v.model=?4),
                COALESCE(?2, 0), max(-2.0, min(2.0, ?3)), ?5
         FROM items i WHERE i.id=?1
         ON CONFLICT(url_key) DO UPDATE SET
           item_id=excluded.item_id, title=excluded.title, source=excluded.source, topics=excluded.topics,
           vec=COALESCE(excluded.vec, ratings.vec),
           explicit=CASE WHEN ?2 IS NULL THEN ratings.explicit ELSE ?2 END,
           implicit=max(-2.0, min(2.0, ratings.implicit + ?3)),
           at=excluded.at",
        params![item_id, explicit, implicit, model, now()],
    )?;
    Ok(())
}

/// Rated examples for training. An explicit 👍/👎 decides; otherwise the implicit sum does
/// (weaker). Vectors come from the rating, or from the article if it still exists.
pub fn rating_examples(c: &Connection, model: &str) -> Result<Vec<crate::rank::Example>> {
    let mut st = c.prepare(
        "SELECT r.title, r.source, r.topics,
                COALESCE(r.vec, (SELECT v.vec FROM item_vectors v WHERE v.item_id=r.item_id AND v.model=?1)),
                r.explicit, r.implicit
         FROM ratings r WHERE r.explicit<>0 OR abs(r.implicit) >= 0.25
         ORDER BY r.at DESC LIMIT 2000",
    )?;
    let rows = st
        .query_map(params![model], |r| {
            let topics: String = r.get(2)?;
            let vec: Option<Vec<u8>> = r.get(3)?;
            let explicit: i64 = r.get(4)?;
            let implicit: f64 = r.get(5)?;
            let label = if explicit != 0 { explicit as f32 } else { (implicit as f32).clamp(-1.0, 1.0) * 0.6 };
            Ok(crate::rank::Example {
                title: r.get(0)?,
                source: r.get(1)?,
                topics: serde_json::from_str(&topics).unwrap_or_default(),
                vec: vec.map(|b| crate::embed::from_blob(&b)),
                label,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Articles to score: main copies (not duplicates), not off-topic.
pub fn score_targets(c: &Connection, model: &str) -> Result<Vec<crate::rank::Target>> {
    let mut st = c.prepare(
        "SELECT i.id, i.source,
                (SELECT COALESCE(json_group_array(t.name), '[]') FROM item_topics it JOIN topics t ON t.id=it.topic_id WHERE it.item_id=i.id),
                (SELECT v.vec FROM item_vectors v WHERE v.item_id=i.id AND v.model=?1), i.title
         FROM items i WHERE i.dup_of IS NULL AND (i.domain IS NULL OR i.domain<>'Other')",
    )?;
    let rows = st
        .query_map(params![model], |r| {
            let topics: String = r.get(2)?;
            let vec: Option<Vec<u8>> = r.get(3)?;
            Ok(crate::rank::Target {
                id: r.get(0)?,
                title: r.get(4)?,
                source: r.get(1)?,
                topics: serde_json::from_str(&topics).unwrap_or_default(),
                vec: vec.map(|b| crate::embed::from_blob(&b)),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Saves "For you" scores; with `None` (not enough ratings yet) all scores are cleared.
pub fn save_scores(c: &Connection, scores: Option<&[(i64, f32, String)]>) -> Result<()> {
    c.execute_batch("BEGIN")?;
    let res = (|| -> Result<()> {
        c.execute("UPDATE items SET score=NULL, score_why=NULL", [])?;
        if let Some(list) = scores {
            let mut st = c.prepare("UPDATE items SET score=?2, score_why=?3 WHERE id=?1")?;
            for (id, s, why) in list {
                st.execute(params![id, *s as f64, why])?;
            }
        }
        Ok(())
    })();
    c.execute_batch(if res.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
    res
}

/// (liked, disliked) counts as the model sees them.
pub fn rating_counts(c: &Connection) -> Result<(i64, i64)> {
    Ok(c.query_row(
        "SELECT COALESCE(SUM(CASE WHEN explicit>0 OR (explicit=0 AND implicit>=0.25) THEN 1 ELSE 0 END),0),
                COALESCE(SUM(CASE WHEN explicit<0 OR (explicit=0 AND implicit<=-0.25) THEN 1 ELSE 0 END),0)
         FROM ratings",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

/// Topic item counts after items were removed.
pub fn recount_topics(c: &Connection) -> Result<()> {
    c.execute_batch("UPDATE topics SET item_count = (SELECT COUNT(*) FROM item_topics WHERE topic_id = topics.id)")?;
    Ok(())
}

/// Deletes items and remembers their URLs so a Refresh will not re-add them.
pub fn delete_items(c: &Connection, ids: &[i64]) -> Result<usize> {
    if ids.is_empty() {
        return Ok(0);
    }
    // Deleting a story deletes all its copies (its duplicates are remembered as deleted too).
    let mut all: Vec<i64> = ids.to_vec();
    let base = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    let mut st = c.prepare(&format!("SELECT id FROM items WHERE dup_of IN ({base})"))?;
    all.extend(st.query_map([], |r| r.get::<_, i64>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
    drop(st);
    let list = all.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    c.execute_batch("BEGIN")?;
    let res = (|| -> Result<usize> {
        c.execute(&format!("INSERT OR IGNORE INTO deleted_urls(url_key, at) SELECT url_key, {} FROM items WHERE id IN ({list})", now()), [])?;
        c.execute(&format!("DELETE FROM item_topics WHERE item_id IN ({list})"), [])?;
        let n = c.execute(&format!("DELETE FROM items WHERE id IN ({list})"), [])?;
        recount_topics(c)?;
        Ok(n)
    })();
    c.execute_batch(if res.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
    res
}

/// Deletes every item matching the filter (the feed's "Delete all shown").
pub fn delete_matching(c: &Connection, f: &ItemFilter) -> Result<usize> {
    let (from, args) = item_where(f);
    let mut st = c.prepare(&format!("SELECT i.id{from}"))?;
    let ids = st.query_map(rusqlite::params_from_iter(args.iter()), |r| r.get(0))?.collect::<rusqlite::Result<Vec<i64>>>()?;
    delete_items(c, &ids)
}

/// Removes items fetched more than `days` ago unless they are in My Bucket. 0 = never.
pub fn cleanup_old(c: &Connection, days: i64) -> Result<usize> {
    if days <= 0 {
        return Ok(0);
    }
    let cutoff = now() - days * 86400;
    c.execute_batch("BEGIN")?;
    let res = (|| -> Result<usize> {
        c.execute("DELETE FROM item_topics WHERE item_id IN (SELECT id FROM items WHERE done_at IS NULL AND fetched_at < ?1)", params![cutoff])?;
        let n = c.execute("DELETE FROM items WHERE done_at IS NULL AND fetched_at < ?1", params![cutoff])?;
        delete_orphan_dups(c)?;
        if n > 0 {
            recount_topics(c)?;
        }
        Ok(n)
    })();
    c.execute_batch(if res.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
    res
}

pub fn bucket_count(c: &Connection) -> Result<i64> {
    Ok(c.query_row("SELECT COUNT(*) FROM items WHERE done_at IS NOT NULL", [], |r| r.get(0))?)
}

fn sparks(c: &Connection) -> Result<HashMap<i64, Vec<i64>>> {
    let t = now();
    let mut stmt = c.prepare(
        "SELECT it.topic_id, (?1 - COALESCE(i.published_at,i.fetched_at)) / 604800 AS wk, COUNT(*)
         FROM item_topics it JOIN items i ON i.id=it.item_id
         WHERE COALESCE(i.published_at,i.fetched_at) > ?1 - 8*604800
         GROUP BY it.topic_id, wk",
    )?;
    let mut map: HashMap<i64, Vec<i64>> = HashMap::new();
    let rows = stmt.query_map(params![t], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)))?;
    for row in rows {
        let (tid, wk, n) = row?;
        if (0..8).contains(&wk) {
            map.entry(tid).or_insert_with(|| vec![0; 8])[(7 - wk) as usize] += n;
        }
    }
    Ok(map)
}

const TOPIC_COLS: &str = "id,name,domain,item_count,first_seen,last_seen,seen,first_refresh_id";

fn row_to_topic(r: &rusqlite::Row) -> rusqlite::Result<TopicSummary> {
    Ok(TopicSummary {
        id: r.get(0)?,
        name: r.get(1)?,
        domain: r.get(2)?,
        item_count: r.get(3)?,
        first_seen: r.get(4)?,
        last_seen: r.get(5)?,
        is_new: r.get::<_, i64>(6)? == 0,
        first_refresh_id: r.get(7)?,
        spark: vec![],
    })
}

pub fn list_topics(c: &Connection, domain: Option<&str>, query: Option<&str>) -> Result<Vec<TopicSummary>> {
    let mut sql = format!("SELECT {TOPIC_COLS} FROM topics WHERE item_count>0");
    let mut args: Vec<rusqlite::types::Value> = vec![];
    if let Some(d) = domain {
        sql.push_str(" AND domain=?");
        args.push(d.to_string().into());
    }
    if let Some(q) = query.filter(|q| !q.trim().is_empty()) {
        sql.push_str(" AND name LIKE ?");
        args.push(format!("%{}%", q.trim()).into());
    }
    sql.push_str(" ORDER BY seen ASC, last_seen DESC, item_count DESC");
    let mut stmt = c.prepare(&sql)?;
    let mut topics = stmt
        .query_map(rusqlite::params_from_iter(args.iter()), row_to_topic)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let sp = sparks(c)?;
    for t in topics.iter_mut() {
        t.spark = sp.get(&t.id).cloned().unwrap_or_else(|| vec![0; 8]);
    }
    Ok(topics)
}

pub fn get_topic(c: &Connection, id: i64) -> Result<TopicDetail> {
    let mut topic = c.query_row(&format!("SELECT {TOPIC_COLS} FROM topics WHERE id=?1"), params![id], row_to_topic)?;
    topic.spark = sparks(c)?.remove(&id).unwrap_or_else(|| vec![0; 8]);
    let items = list_items(
        c,
        &ItemFilter { topic_id: Some(id), include_other: true, limit: 100, ..Default::default() },
    )?;
    Ok(TopicDetail { topic, items })
}

pub fn topic_id_by_name(c: &Connection, name: &str) -> Result<Option<i64>> {
    Ok(c.query_row("SELECT id FROM topics WHERE name=?1", params![normalize_topic(name)], |r| r.get(0)).optional()?)
}

pub fn mark_topic_seen(c: &Connection, id: i64) -> Result<()> {
    c.execute("UPDATE topics SET seen=1 WHERE id=?1", params![id])?;
    Ok(())
}

pub fn mark_all_seen(c: &Connection) -> Result<()> {
    c.execute("UPDATE topics SET seen=1", [])?;
    Ok(())
}

// ---------- article explainers ----------

pub fn get_item(c: &Connection, id: i64) -> Result<Item> {
    let mut items = vec![c.query_row(&format!("SELECT {ITEM_COLS} FROM items i WHERE i.id=?1"), params![id], row_to_item)?];
    attach_topics(c, &mut items)?;
    Ok(items.remove(0))
}

pub fn get_explainer(c: &Connection, id: i64) -> Result<Option<serde_json::Value>> {
    let s: Option<String> = c.query_row("SELECT explainer_json FROM items WHERE id=?1", params![id], |r| r.get(0))?;
    Ok(s.and_then(|s| serde_json::from_str(&s).ok()))
}

pub fn save_explainer(c: &Connection, id: i64, card: &serde_json::Value) -> Result<()> {
    c.execute("UPDATE items SET explainer_json=?2, explained_at=?3 WHERE id=?1", params![id, card.to_string(), now()])?;
    Ok(())
}

// ---------- domains ----------

/// Renames (or merges) a domain on stored articles and topics. Returns articles changed.
pub fn rename_domain(c: &Connection, old: &str, new: &str) -> Result<usize> {
    let n = c.execute("UPDATE items SET domain=?2 WHERE domain=?1", params![old, new])?;
    c.execute("UPDATE topics SET domain=?2 WHERE domain=?1", params![old, new])?;
    Ok(n)
}

/// Articles that belong to a domain: sorted into it, or still waiting to be grouped from its sources.
const DOMAIN_ITEMS: &str = "(domain=?1 OR (domain IS NULL AND domain_hint=?1))";

/// (articles to delete, articles kept in My Bucket, topics to delete) for deleting a domain.
pub fn domain_usage(c: &Connection, name: &str) -> Result<(i64, i64, i64)> {
    let del: i64 = c.query_row(&format!("SELECT COUNT(*) FROM items WHERE {DOMAIN_ITEMS} AND done_at IS NULL"), params![name], |r| r.get(0))?;
    let kept: i64 = c.query_row(&format!("SELECT COUNT(*) FROM items WHERE {DOMAIN_ITEMS} AND done_at IS NOT NULL"), params![name], |r| r.get(0))?;
    let topics: i64 = c.query_row(
        "SELECT COUNT(*) FROM topics t WHERE t.domain=?1 AND NOT EXISTS
           (SELECT 1 FROM item_topics it JOIN items i ON i.id=it.item_id WHERE it.topic_id=t.id AND i.done_at IS NOT NULL)",
        params![name],
        |r| r.get(0),
    )?;
    Ok((del, kept, topics))
}

/// Deleting a domain: removes its articles (except My Bucket), their topic links and vectors, and the
/// domain's topics that no kept article uses. Links are NOT added to `deleted_urls`, so recreating the
/// domain and its sources later can fetch them again. Returns articles deleted.
pub fn delete_domain_data(c: &Connection, name: &str) -> Result<usize> {
    c.execute_batch("BEGIN")?;
    let res = (|| -> Result<usize> {
        let ids = format!("SELECT id FROM items WHERE {DOMAIN_ITEMS} AND done_at IS NULL");
        c.execute(&format!("DELETE FROM item_topics WHERE item_id IN ({ids})"), params![name])?;
        c.execute(&format!("DELETE FROM item_vectors WHERE item_id IN ({ids})"), params![name])?;
        let n = c.execute(&format!("DELETE FROM items WHERE {DOMAIN_ITEMS} AND done_at IS NULL"), params![name])?;
        delete_orphan_dups(c)?;
        recount_topics(c)?;
        c.execute("DELETE FROM topics WHERE domain=?1 AND item_count=0", params![name])?;
        Ok(n)
    })();
    c.execute_batch(if res.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
    res
}

fn history(c: &Connection, limit: usize) -> Result<Vec<RefreshLog>> {
    let mut stmt = c.prepare(
        "SELECT id,started_at,finished_at,new_items,new_topics,tagged,cost_usd,errors,scope FROM refresh_log ORDER BY id DESC LIMIT ?1",
    )?;
    let mut logs = stmt
        .query_map(params![limit as i64], |r| {
            let errs: String = r.get(7)?;
            Ok(RefreshLog {
                id: r.get(0)?,
                started_at: r.get(1)?,
                finished_at: r.get(2)?,
                new_items: r.get(3)?,
                new_topics: r.get(4)?,
                tagged: r.get(5)?,
                cost_usd: r.get(6)?,
                errors: serde_json::from_str(&errs).unwrap_or_default(),
                new_topic_list: vec![],
                scope: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut stmt = c.prepare("SELECT id,name FROM topics WHERE first_refresh_id=?1 ORDER BY item_count DESC LIMIT 24")?;
    for l in logs.iter_mut() {
        l.new_topic_list = stmt
            .query_map(params![l.id], |r| Ok(TopicRef { id: r.get(0)?, name: r.get(1)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
    }
    Ok(logs)
}

pub fn dashboard(c: &Connection, has_key: bool) -> Result<Dashboard> {
    let total_items: i64 =
        c.query_row("SELECT COUNT(*) FROM items WHERE (domain IS NULL OR domain<>'Other') AND dup_of IS NULL", [], |r| r.get(0))?;
    let total_topics: i64 = c.query_row("SELECT COUNT(*) FROM topics WHERE item_count>0", [], |r| r.get(0))?;
    let untagged_items = count_untagged(c)?;
    // All unseen topics: the screen filters by domain first, then shows a limited number of chips.
    let unseen_new_topics: Vec<TopicSummary> = list_topics(c, None, None)?.into_iter().filter(|t| t.is_new).collect();
    let last_id: Option<i64> = c.query_row("SELECT MAX(id) FROM refresh_log", [], |r| r.get(0))?;
    let mut latest_items = list_items(
        c,
        &ItemFilter { refresh_id: last_id, limit: 200, ..Default::default() },
    )?;
    latest_items.sort_by(|a, b| b.importance.unwrap_or(0).cmp(&a.importance.unwrap_or(0)));
    latest_items.truncate(30);

    let mut stmt = c.prepare(
        "SELECT domain, COUNT(*) FROM items WHERE domain IS NOT NULL AND domain<>'Other' AND dup_of IS NULL GROUP BY domain ORDER BY 2 DESC",
    )?;
    let domain_counts = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let days = 21;
    let today = chrono::Utc::now().date_naive();
    let mut per_day: Vec<(String, i64)> =
        (0..days).rev().map(|d| ((today - chrono::Duration::days(d)).to_string(), 0)).collect();
    let mut stmt = c.prepare(
        "SELECT date(COALESCE(published_at,fetched_at),'unixepoch') AS d, COUNT(*) FROM items
         WHERE (domain IS NULL OR domain<>'Other') AND dup_of IS NULL AND COALESCE(published_at,fetched_at) > ?1 GROUP BY d",
    )?;
    let rows = stmt.query_map(params![now() - days * 86400], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    for row in rows {
        let (d, n) = row?;
        if let Some(slot) = per_day.iter_mut().find(|(k, _)| *k == d) {
            slot.1 = n;
        }
    }
    Ok(Dashboard {
        has_key,
        total_items,
        total_topics,
        untagged_items,
        unseen_new_topics,
        latest_items,
        history: history(c, 30)?,
        domain_counts,
        per_day,
        total_cost_usd: total_cost(c)?,
        spend: spend_by_model(c)?,
        for_you: {
            let personalised: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM items WHERE score IS NOT NULL)", [], |r| r.get(0))?;
            if personalised {
                list_items(c, &ItemFilter { sort: Some("foryou".into()), since_days: Some(7), status: Some("notdone".into()), limit: 8, ..Default::default() })?
            } else {
                vec![]
            }
        },
        ratings: rating_counts(c)?,
        active_ai: ActiveAi::default(),
    })
}

pub fn timeline(c: &Connection, days: i64, domain: Option<&str>, top: usize) -> Result<Timeline> {
    let since = now() - days * 86400;
    let mut sql = String::from(
        "SELECT t.id, t.name, t.domain, COUNT(*) AS n FROM topics t JOIN item_topics it ON it.topic_id=t.id
         JOIN items i ON i.id=it.item_id WHERE COALESCE(i.published_at,i.fetched_at) > ?1",
    );
    if domain.is_some() {
        sql.push_str(" AND t.domain=?2");
    }
    sql.push_str(" GROUP BY t.id ORDER BY n DESC LIMIT ");
    sql.push_str(&top.to_string());
    let mut stmt = c.prepare(&sql)?;
    let map_row = |r: &rusqlite::Row| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?));
    let tops: Vec<(i64, String, String)> = match domain {
        Some(d) => stmt.query_map(params![since, d], map_row)?.collect::<rusqlite::Result<_>>()?,
        None => stmt.query_map(params![since], map_row)?.collect::<rusqlite::Result<_>>()?,
    };
    let today = chrono::Utc::now().date_naive();
    let day_list: Vec<String> = (0..days).rev().map(|d| (today - chrono::Duration::days(d)).to_string()).collect();
    let idx: HashMap<&str, usize> = day_list.iter().enumerate().map(|(i, d)| (d.as_str(), i)).collect();
    let mut stmt = c.prepare(
        "SELECT date(COALESCE(i.published_at,i.fetched_at),'unixepoch') AS d, COUNT(*) FROM item_topics it
         JOIN items i ON i.id=it.item_id WHERE it.topic_id=?1 AND COALESCE(i.published_at,i.fetched_at) > ?2 GROUP BY d",
    )?;
    let mut series = vec![];
    for (id, name, dom) in tops {
        let mut counts = vec![0; day_list.len()];
        let rows = stmt.query_map(params![id, since], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (d, n) = row?;
            if let Some(&i) = idx.get(d.as_str()) {
                counts[i] = n;
            }
        }
        series.push(TimelineSeries { topic_id: id, name, domain: dom, counts });
    }
    Ok(Timeline { days: day_list, series })
}

pub fn graph(c: &Connection, domain: Option<&str>, max_nodes: usize) -> Result<Graph> {
    let nodes: Vec<GraphNode> = list_topics(c, domain, None)?
        .into_iter()
        .map(|t| GraphNode { id: t.id, name: t.name, domain: t.domain, count: t.item_count, is_new: t.is_new })
        .collect::<Vec<_>>();
    let mut nodes = nodes;
    nodes.sort_by(|a, b| b.count.cmp(&a.count));
    nodes.truncate(max_nodes);
    let keep: std::collections::HashSet<i64> = nodes.iter().map(|n| n.id).collect();
    let mut stmt = c.prepare(
        "SELECT a.topic_id, b.topic_id, COUNT(*) FROM item_topics a JOIN item_topics b
         ON a.item_id=b.item_id AND a.topic_id<b.topic_id GROUP BY a.topic_id, b.topic_id",
    )?;
    let links = stmt
        .query_map([], |r| Ok(GraphLink { source: r.get(0)?, target: r.get(1)?, weight: r.get(2)? }))?
        .filter_map(|l| l.ok())
        .filter(|l| keep.contains(&l.source) && keep.contains(&l.target))
        .collect();
    Ok(Graph { nodes, links })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_keys_dedupe() {
        assert_eq!(url_key("https://www.Example.com/a/?utm_source=x#frag"), "example.com/a");
        assert_eq!(url_key("http://arxiv.org/abs/2611.01234v2"), "arxiv.org/abs/2611.01234");
        assert_eq!(url_key("https://arxiv.org/pdf/2611.01234v1"), "arxiv.org/abs/2611.01234");
        assert_eq!(url_key("https://x.com/p?id=3&utm_medium=y"), "x.com/p?id=3");
    }

    fn raw(url: &str, title: &str) -> RawItem {
        RawItem {
            url: url.into(),
            title: title.into(),
            source: "test".into(),
            published_at: Some(now() - 3600),
            snippet: "s".into(),
            domain_hint: "AI".into(),
        }
    }

    fn doms() -> Vec<String> {
        vec!["Robotics".into(), "Physical AI".into(), "AI".into()]
    }

    #[test]
    fn insert_dedupes_and_tags_merge_topics() {
        let c = open_memory().unwrap();
        let r = start_refresh(&c).unwrap();
        let n = insert_items(&c, &[raw("https://a.com/1", "One"), raw("https://a.com/1/", "One again"), raw("https://a.com/2", "Two")], r).unwrap();
        assert_eq!(n, 2);
        // second refresh: nothing new
        let r2 = start_refresh(&c).unwrap();
        assert_eq!(insert_items(&c, &[raw("https://www.a.com/1", "One")], r2).unwrap(), 0);

        let items = untagged_items(&c, 10).unwrap();
        assert_eq!(items.len(), 2);
        let tag = |topics: &[&str]| TagResult {
            reference: 1,
            relevant: true,
            domain: "robotics".into(),
            summary: "x".into(),
            importance: 9,
            topics: topics.iter().map(|s| s.to_string()).collect(),
        };
        assert_eq!(apply_tag(&c, items[0].id, &tag(&["Agentic Robotics", "Humanoid Robots"]), r, &doms()).unwrap(), 2);
        // same topic, different case/spacing -> merged, not created
        assert_eq!(apply_tag(&c, items[1].id, &tag(&["agentic  robotics"]), r, &doms()).unwrap(), 0);
        let topics = list_topics(&c, None, None).unwrap();
        let ar = topics.iter().find(|t| t.name == "Agentic Robotics").unwrap();
        assert_eq!(ar.item_count, 2);
        assert_eq!(ar.domain, "Robotics");
        assert!(ar.is_new);
        assert_eq!(count_untagged(&c).unwrap(), 0);

        let d = get_topic(&c, ar.id).unwrap();
        assert_eq!(d.items.len(), 2);
        assert!(d.items[0].explained_at.is_none() && get_explainer(&c, d.items[0].id).unwrap().is_none());
        save_explainer(&c, d.items[0].id, &serde_json::json!({"headline": "x"})).unwrap();
        assert_eq!(get_explainer(&c, d.items[0].id).unwrap().unwrap()["headline"], "x");
        assert!(get_item(&c, d.items[0].id).unwrap().explained_at.is_some());
        mark_topic_seen(&c, ar.id).unwrap();
        let d = get_topic(&c, ar.id).unwrap();
        assert!(!d.topic.is_new);
        // rename a domain on stored data
        assert_eq!(rename_domain(&c, "Robotics", "Field Robotics").unwrap(), 2);
        assert_eq!(list_topics(&c, None, None).unwrap()[0].domain, "Field Robotics");

        let g = graph(&c, None, 50).unwrap();
        assert_eq!(g.nodes.len(), 2);
        assert_eq!(g.links.len(), 1);
        let tl = timeline(&c, 14, None, 10).unwrap();
        assert_eq!(tl.series.len(), 2);
        let dash = dashboard(&c, true).unwrap();
        assert_eq!(dash.total_topics, 2);
    }
}

#[cfg(test)]
mod bucket_tests {
    use super::*;

    fn raw(url: &str) -> RawItem {
        RawItem { url: url.into(), title: format!("T {url}"), source: "S".into(), published_at: Some(now() - 60), snippet: "s".into(), domain_hint: "AI".into() }
    }

    #[test]
    fn read_done_delete_remembered_and_cleanup() {
        let c = open_memory().unwrap();
        let r = start_refresh(&c).unwrap();
        insert_items(&c, &[raw("https://a.com/1"), raw("https://a.com/2"), raw("https://a.com/3"), raw("https://a.com/4")], r).unwrap();
        let ids: Vec<i64> = untagged_items(&c, 10).unwrap().iter().map(|i| i.id).collect();
        let tag = TagResult { reference: 1, relevant: true, domain: "AI".into(), summary: "x".into(), importance: 4, topics: vec!["AI Agents".into()] };
        for id in &ids { apply_tag(&c, *id, &tag, r, &["AI".to_string()]).unwrap(); }
        assert_eq!(list_topics(&c, None, None).unwrap()[0].item_count, 4);

        // read / done + filters
        set_read(&c, ids[0], true).unwrap();
        set_done(&c, ids[1], true).unwrap();
        let f = |status: &str| ItemFilter { status: Some(status.into()), ..Default::default() };
        assert_eq!(count_items(&c, &f("unread")).unwrap(), 2);
        assert_eq!(count_items(&c, &f("read")).unwrap(), 2); // done also counts as read
        assert_eq!(count_items(&c, &f("done")).unwrap(), 1);
        assert_eq!(count_items(&c, &ItemFilter { min_importance: Some(5), ..Default::default() }).unwrap(), 0);

        // delete is remembered: re-inserting the same URL does nothing; topic count drops
        assert_eq!(delete_items(&c, &[ids[2]]).unwrap(), 1);
        assert_eq!(insert_items(&c, &[raw("https://a.com/3")], r).unwrap(), 0);
        assert_eq!(list_topics(&c, None, None).unwrap()[0].item_count, 3);

        // cleanup removes old items except the bucket
        c.execute("UPDATE items SET fetched_at = fetched_at - 61*86400", []).unwrap();
        assert_eq!(cleanup_old(&c, 0).unwrap(), 0);
        assert_eq!(cleanup_old(&c, 60).unwrap(), 2);
        assert_eq!(bucket_count(&c).unwrap(), 1);
        assert_eq!(count_items(&c, &ItemFilter::default()).unwrap(), 1);
        assert_eq!(list_topics(&c, None, None).unwrap()[0].item_count, 1);

        // delete all matching
        assert_eq!(delete_matching(&c, &ItemFilter::default()).unwrap(), 1);
        assert_eq!(count_items(&c, &ItemFilter::default()).unwrap(), 0);
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    #[test]
    fn usage_provider_and_all_new_topics() {
        let c = open_memory().unwrap();
        let u = Usage { input_tokens: 10, output_tokens: 5, ..Usage::default() };
        log_usage(&c, "DeepSeek", "tag", "deepseek-v4-pro", &u, 0.5).unwrap();
        log_usage(&c, "Local / OpenAI-compatible", "tag", "qwen3:8b", &u, 0.0).unwrap();
        // an old row: no provider recorded, empty model (logged when no AI ran)
        c.execute("INSERT INTO usage_log(at,kind,model,input_tokens,output_tokens,cost_usd) VALUES (1,'tag','',0,0,0)", []).unwrap();
        c.execute("INSERT INTO usage_log(at,kind,model,input_tokens,output_tokens,cost_usd) VALUES (1,'tag','openai/gpt-oss-20b',1,1,0)", []).unwrap();
        let rows = spend_by_model(&c).unwrap();
        assert_eq!(rows.len(), 3, "empty-model row is hidden");
        let by = |m: &str| rows.iter().find(|r| r.model == m).unwrap().provider.clone();
        assert_eq!(by("deepseek-v4-pro"), "DeepSeek");
        assert_eq!(by("qwen3:8b"), "Local / OpenAI-compatible");
        assert_eq!(by("openai/gpt-oss-20b"), "Groq");

        // more than 40 unseen topics: the dashboard returns all of them
        let r = start_refresh(&c).unwrap();
        let raws: Vec<RawItem> = (0..45)
            .map(|i| RawItem { url: format!("https://a.com/{i}"), title: format!("T {i}"), source: "S".into(), published_at: Some(now() - 60), snippet: "s".into(), domain_hint: "AI".into() })
            .collect();
        let doms = || vec!["Robotics".to_string(), "AI".to_string()];
        insert_items(&c, &raws, r).unwrap();
        for (i, it) in untagged_items(&c, 100).unwrap().iter().enumerate() {
            let t = TagResult { reference: 1, relevant: true, domain: "Robotics".into(), summary: "x".into(), importance: 3, topics: vec![format!("Topic {i}")] };
            apply_tag(&c, it.id, &t, r, &doms()).unwrap();
        }
        assert_eq!(dashboard(&c, true).unwrap().unseen_new_topics.len(), 45);
    }

    #[test]
    fn stories_keep_user_work_count_once_and_delete_together() {
        let c = open_memory().unwrap();
        let doms = || vec!["Robotics".to_string(), "AI".to_string()];
        let mk = |u: &str, t: &str, src: &str| RawItem { url: u.into(), title: t.into(), source: src.into(), published_at: Some(now() - 3600), snippet: "s".into(), domain_hint: "Robotics".into() };
        let r1 = start_refresh(&c).unwrap();
        insert_items(&c, &[mk("https://news.google.com/rss/articles/A", "Agile Robots raises $500M for production - The Robot Report", "Google News")], r1).unwrap();
        let gn = untagged_items(&c, 10).unwrap()[0].id;
        let tag = TagResult { reference: 1, relevant: true, domain: "Robotics".into(), summary: "x".into(), importance: 4, topics: vec!["Robot Funding".into()] };
        apply_tag(&c, gn, &tag, r1, &doms()).unwrap();
        set_done(&c, gn, true).unwrap();
        save_explainer(&c, gn, &serde_json::json!({"headline": "h"})).unwrap();
        // the publisher's copy arrives later
        let r2 = start_refresh(&c).unwrap();
        insert_items(&c, &[mk("https://www.therobotreport.com/agile", "Agile Robots raises $500M for production", "The Robot Report")], r2).unwrap();
        let cands = dedupe_candidates(&c, 0).unwrap();
        let new: std::collections::HashSet<i64> = refresh_items(&c, r2).unwrap().into_iter().map(|x| x.0).collect();
        let st = crate::dedupe::stories(&cands, Some(&new), &HashMap::new(), &dup_links(&c).unwrap());
        assert_eq!(apply_stories(&c, &st).unwrap(), 1);
        let pubid = *new.iter().next().unwrap();
        // the publisher's copy is the main one and took over topics, Done and the explainer
        let f = ItemFilter { include_other: true, limit: 50, ..Default::default() };
        let items = list_items(&c, &f).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].id, items[0].dup_count), (pubid, 1));
        assert!(items[0].done_at.is_some() && items[0].explained_at.is_some());
        assert_eq!(items[0].topics.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), vec!["Robot Funding"]);
        assert_eq!(count_untagged(&c).unwrap(), 0, "the main copy is grouped; duplicates are not queued");
        let topic_count: i64 = c.query_row("SELECT item_count FROM topics WHERE name='Robot Funding'", [], |r| r.get(0)).unwrap();
        assert_eq!(topic_count, 1, "the story counts once");
        assert_eq!(item_dups(&c, pubid).unwrap()[0].id, gn);
        // filtering by the duplicate's source still finds it
        let by_src = ItemFilter { source: Some("Google News".into()), include_other: true, limit: 50, ..Default::default() };
        assert_eq!(count_items(&c, &by_src).unwrap(), 1);
        // "Not a duplicate": its own story again, regrouped, never merged again
        split_dup(&c, gn).unwrap();
        assert_eq!(count_items(&c, &f).unwrap(), 2);
        assert_eq!(count_untagged(&c).unwrap(), 1);
        let st = crate::dedupe::stories(&dedupe_candidates(&c, 0).unwrap(), None, &HashMap::new(), &dup_links(&c).unwrap());
        assert!(st.is_empty());
        // deleting a story deletes all its copies
        c.execute("UPDATE items SET dup_of=?1, not_dup=0 WHERE id=?2", params![pubid, gn]).unwrap();
        delete_items(&c, &[pubid]).unwrap();
        assert_eq!(c.query_row("SELECT COUNT(*) FROM items", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn ratings_survive_delete_and_for_you_sort() {
        let c = open_memory().unwrap();
        let r = start_refresh(&c).unwrap();
        let mk = |u: &str| RawItem { url: u.into(), title: format!("T {u}"), source: "S".into(), published_at: Some(now() - 60), snippet: "s".into(), domain_hint: "AI".into() };
        insert_items(&c, &[mk("https://a.com/1"), mk("https://a.com/2"), mk("https://a.com/3")], r).unwrap();
        let ids: Vec<i64> = untagged_items(&c, 10).unwrap().iter().map(|x| x.id).collect();
        record_signal(&c, ids[0], Some(1), 0.0, "m").unwrap();
        record_signal(&c, ids[1], None, 0.3, "m").unwrap();
        record_signal(&c, ids[1], None, 0.3, "m").unwrap(); // implicit adds up
        record_signal(&c, ids[2], None, -0.7, "m").unwrap();
        assert_eq!(rating_counts(&c).unwrap(), (2, 1));
        // 👍 shows on the article; implicit stays within ±2
        let f = ItemFilter { include_other: true, limit: 10, ..Default::default() };
        let rated = list_items(&c, &f).unwrap().into_iter().find(|i| i.id == ids[0]).unwrap();
        assert_eq!(rated.rating, 1);
        for _ in 0..10 {
            record_signal(&c, ids[1], None, 0.5, "m").unwrap();
        }
        let imp: f64 = c.query_row("SELECT implicit FROM ratings WHERE item_id=?1", params![ids[1]], |r| r.get(0)).unwrap();
        assert!((imp - 2.0).abs() < 1e-9);
        // the rating survives deleting the article
        delete_items(&c, &[ids[2]]).unwrap();
        assert_eq!(rating_counts(&c).unwrap(), (2, 1));
        assert_eq!(rating_examples(&c, "m").unwrap().len(), 3);
        // "For you" order follows the saved scores
        save_scores(&c, Some(&[(ids[0], 10.0, "a".into()), (ids[1], 90.0, "b".into())])).unwrap();
        let fy = list_items(&c, &ItemFilter { sort: Some("foryou".into()), include_other: true, limit: 10, ..Default::default() }).unwrap();
        assert_eq!(fy[0].id, ids[1]);
        assert_eq!(fy[0].score_why.as_deref(), Some("b"));
        save_scores(&c, None).unwrap();
        assert!(list_items(&c, &f).unwrap().iter().all(|i| i.score.is_none()));
    }

    #[test]
    fn usage_rows_merge_and_clear_and_papers_filter() {
        let c = open_memory().unwrap();
        let u = Usage { input_tokens: 10, output_tokens: 5, ..Usage::default() };
        // old row (no provider) + new row (provider stored) of the same model → one line
        c.execute("INSERT INTO usage_log(at,kind,model,input_tokens,output_tokens,cost_usd) VALUES (1,'tag','deepseek-v4-pro',100,50,0.1)", []).unwrap();
        log_usage(&c, "DeepSeek", "explain", "deepseek-v4-pro", &u, 0.05).unwrap();
        let rows = spend_by_model(&c).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].calls, rows[0].input_tokens), (2, 110));
        assert!((rows[0].cost_usd - 0.15).abs() < 1e-9);
        assert_eq!(clear_usage(&c).unwrap(), 2);
        assert!(spend_by_model(&c).unwrap().is_empty());
        assert_eq!(total_cost(&c).unwrap(), 0.0);

        let r = start_refresh(&c).unwrap();
        let mk = |u: &str| RawItem { url: u.into(), title: u.into(), source: "S".into(), published_at: Some(now() - 60), snippet: "s".into(), domain_hint: "AI".into() };
        insert_items(&c, &[mk("https://arxiv.org/abs/2611.00001"), mk("https://huggingface.co/papers/2611.00002"),
            mk("https://www.science.org/doi/abs/10.1126/x"), mk("https://github.com/a/b"), mk("https://techcrunch.com/story")], r).unwrap();
        let f = ItemFilter { papers: true, include_other: true, limit: 50, ..Default::default() };
        assert_eq!(count_items(&c, &f).unwrap(), 3);
    }

    #[test]
    fn old_usage_log_gets_provider_column() {
        let path = std::env::temp_dir().join(format!("rts-usage-migration-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(
                "CREATE TABLE usage_log(id INTEGER PRIMARY KEY, at INTEGER NOT NULL, kind TEXT NOT NULL, model TEXT NOT NULL,
                   input_tokens INTEGER NOT NULL, output_tokens INTEGER NOT NULL, web_searches INTEGER NOT NULL DEFAULT 0, cost_usd REAL NOT NULL);
                 INSERT INTO usage_log(at,kind,model,input_tokens,output_tokens,cost_usd) VALUES (1,'tag','deepseek-v4-pro',20434,9888,0.0661);",
            )
            .unwrap();
        }
        let c = open(&path).unwrap();
        let rows = spend_by_model(&c).unwrap();
        assert_eq!((rows.len(), rows[0].provider.as_str(), rows[0].input_tokens), (1, "DeepSeek", 20434));
        drop(c);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn scoped_queue_and_log() {
        let c = open_memory().unwrap();
        let r = start_refresh_scoped(&c, &["Robotics".to_string()]).unwrap();
        let mk = |u: &str, hint: &str| RawItem { url: u.into(), title: u.into(), source: "s".into(), published_at: Some(now()), snippet: String::new(), domain_hint: hint.into() };
        insert_items(&c, &[mk("https://a/1", "Robotics"), mk("https://a/2", "AI"), mk("https://a/3", "Robotics")], r).unwrap();
        assert_eq!(untagged_items_in(&c, 10, &["Robotics".to_string()]).unwrap().len(), 2);
        assert_eq!(untagged_items_in(&c, 10, &["AI".to_string(), "Robotics".to_string()]).unwrap().len(), 3);
        assert_eq!(untagged_items_in(&c, 10, &[]).unwrap().len(), 3);
        let h = history(&c, 5).unwrap();
        assert_eq!(h[0].scope, vec!["Robotics".to_string()]);
        start_refresh(&c).unwrap();
        assert!(history(&c, 5).unwrap()[0].scope.is_empty());
    }
}
