pub mod ai;
pub mod claude;
pub mod core;
pub mod gemini;
pub mod json_source;
pub mod openai_compat;
pub mod prompts;
pub mod rank;
pub mod reader;
pub mod db;
pub mod dedupe;
pub mod embed;
pub mod models;
pub mod sources;

#[cfg(feature = "gui")]
mod commands {
    use crate::ai::Provider;
    use crate::core::{Core, RefreshSummary, Settings, SettingsView};
    use crate::db::{self, ItemFilter};
    use crate::models::*;
    use std::sync::Arc;
    use tauri::{Emitter, State};

    type R<T> = Result<T, String>;
    fn e<E: std::fmt::Display>(err: E) -> String {
        err.to_string()
    }

    #[tauri::command]
    pub fn get_dashboard(core: State<'_, Arc<Core>>) -> R<Dashboard> {
        let has_key = core.active_ai().is_ok();
        let mut d = core.with_db(|c| db::dashboard(c, has_key)).map_err(e)?;
        d.active_ai = core.active_ai_info();
        Ok(d)
    }

    #[tauri::command]
    pub fn list_topics(core: State<'_, Arc<Core>>, domain: Option<String>, query: Option<String>) -> R<Vec<TopicSummary>> {
        core.with_db(|c| db::list_topics(c, domain.as_deref(), query.as_deref())).map_err(e)
    }

    #[tauri::command]
    pub fn get_topic(core: State<'_, Arc<Core>>, id: i64) -> R<TopicDetail> {
        core.with_db(|c| {
            let d = db::get_topic(c, id)?;
            db::mark_topic_seen(c, id)?;
            Ok(d)
        })
        .map_err(e)
    }

    #[tauri::command]
    pub fn find_topic(core: State<'_, Arc<Core>>, name: String) -> R<Option<i64>> {
        core.with_db(|c| db::topic_id_by_name(c, &name)).map_err(e)
    }

    #[tauri::command]
    pub fn clear_usage(core: State<'_, Arc<Core>>) -> R<usize> {
        core.with_db(db::clear_usage).map_err(e)
    }

    #[tauri::command]
    pub fn mark_all_seen(core: State<'_, Arc<Core>>) -> R<()> {
        core.with_db(db::mark_all_seen).map_err(e)
    }

    #[tauri::command]
    pub fn list_items(core: State<'_, Arc<Core>>, filter: ItemFilter) -> R<ItemPage> {
        core.with_db(|c| Ok(ItemPage { items: db::list_items(c, &filter)?, total: db::count_items(c, &filter)? })).map_err(e)
    }

    #[tauri::command]
    pub fn item_sources(core: State<'_, Arc<Core>>) -> R<Vec<String>> {
        core.with_db(db::item_sources).map_err(e)
    }

    #[tauri::command]
    pub fn item_dups(core: State<'_, Arc<Core>>, id: i64) -> R<Vec<Item>> {
        core.with_db(|c| db::item_dups(c, id)).map_err(e)
    }

    #[tauri::command]
    pub fn split_dup(core: State<'_, Arc<Core>>, id: i64) -> R<()> {
        core.with_db(|c| db::split_dup(c, id)).map_err(e)
    }

    #[tauri::command]
    pub fn set_item_read(core: State<'_, Arc<Core>>, id: i64, read: bool) -> R<()> {
        core.with_db(|c| db::set_read(c, id, read)).map_err(e)?;
        if read {
            core.signal(id, None, 0.3).map_err(e)?; // opened: weak interest
        }
        Ok(())
    }

    #[tauri::command]
    pub fn set_item_done(core: State<'_, Arc<Core>>, id: i64, done: bool) -> R<()> {
        core.with_db(|c| db::set_done(c, id, done)).map_err(e)?;
        core.signal(id, None, if done { 1.0 } else { -1.0 }).map_err(e) // Done: strong interest (undo removes it)
    }

    #[tauri::command]
    pub fn delete_items(core: State<'_, Arc<Core>>, ids: Vec<i64>) -> R<usize> {
        // Deleting one article is a weak "not interested" signal. Bulk deletes are housekeeping, not taste.
        if ids.len() == 1 {
            core.signal(ids[0], None, -0.7).map_err(e)?;
        }
        let n = core.with_db(|c| db::delete_items(c, &ids)).map_err(e)?;
        core.recompute_scores().map_err(e)?;
        Ok(n)
    }

    /// 👍 (1), 👎 (-1) or clear (0).
    #[tauri::command]
    pub fn rate_item(core: State<'_, Arc<Core>>, id: i64, value: i64) -> R<()> {
        core.signal(id, Some(value.clamp(-1, 1)), 0.0).map_err(e)
    }

    #[tauri::command]
    pub fn delete_matching(core: State<'_, Arc<Core>>, filter: ItemFilter) -> R<usize> {
        core.with_db(|c| db::delete_matching(c, &filter)).map_err(e)
    }

    #[tauri::command]
    pub fn get_timeline(core: State<'_, Arc<Core>>, days: Option<i64>, domain: Option<String>) -> R<Timeline> {
        core.with_db(|c| db::timeline(c, days.unwrap_or(45), domain.as_deref(), 12)).map_err(e)
    }

    #[tauri::command]
    pub fn get_graph(core: State<'_, Arc<Core>>, domain: Option<String>) -> R<Graph> {
        core.with_db(|c| db::graph(c, domain.as_deref(), 90)).map_err(e)
    }

    #[tauri::command]
    pub async fn refresh(app: tauri::AppHandle, core: State<'_, Arc<Core>>) -> R<RefreshSummary> {
        let core = core.inner().clone();
        core.refresh(|p| {
            let _ = app.emit("refresh-progress", p);
        })
        .await
        .map_err(e)
    }

    #[tauri::command]
    pub async fn explain_item(core: State<'_, Arc<Core>>, id: i64, force: bool) -> R<ItemExplainer> {
        let core = core.inner().clone();
        core.explain_item(id, force).await.map_err(e)
    }

    #[tauri::command]
    pub fn item_explainer(core: State<'_, Arc<Core>>, id: i64) -> R<ItemExplainer> {
        core.item_explainer(id).map_err(e)
    }

    #[tauri::command]
    pub fn save_domains(core: State<'_, Arc<Core>>, domains: Vec<DomainDef>, renames: Vec<(String, String)>, deletes: Vec<String>) -> R<SettingsView> {
        core.save_domains(domains, renames, deletes).map_err(e)?;
        core.settings_view().map_err(e)
    }

    #[tauri::command]
    pub fn domain_usage(core: State<'_, Arc<Core>>, name: String) -> R<DomainUsage> {
        core.domain_usage(&name).map_err(e)
    }

    #[tauri::command]
    pub fn get_settings(core: State<'_, Arc<Core>>) -> R<SettingsView> {
        core.settings_view().map_err(e)
    }

    #[tauri::command]
    pub fn save_settings(core: State<'_, Arc<Core>>, settings: Settings) -> R<SettingsView> {
        core.save_settings(&settings).map_err(e)?;
        core.settings_view().map_err(e)
    }

    #[tauri::command]
    pub fn save_api_key(core: State<'_, Arc<Core>>, provider: String, key: String) -> R<SettingsView> {
        core.save_api_key(Provider::parse(&provider), &key).map_err(e)?;
        core.settings_view().map_err(e)
    }

    #[tauri::command]
    pub async fn test_api_key(core: State<'_, Arc<Core>>, provider: String, key: Option<String>) -> R<()> {
        let core = core.inner().clone();
        core.test_api_key(Provider::parse(&provider), key).await.map_err(e)
    }

    #[tauri::command]
    pub fn set_source_enabled(core: State<'_, Arc<Core>>, id: String, enabled: bool) -> R<SettingsView> {
        core.set_source_enabled(&id, enabled).map_err(e)?;
        core.settings_view().map_err(e)
    }

    #[tauri::command]
    pub fn add_source(core: State<'_, Arc<Core>>, source: SourceDef) -> R<Vec<SourceDef>> {
        core.add_source(source).map_err(e)
    }

    #[tauri::command]
    pub fn update_source(core: State<'_, Arc<Core>>, source: SourceDef) -> R<Vec<SourceDef>> {
        core.update_source(source).map_err(e)
    }

    #[tauri::command]
    pub fn delete_source(core: State<'_, Arc<Core>>, id: String) -> R<Vec<SourceDef>> {
        core.delete_source(&id).map_err(e)
    }

    #[tauri::command]
    pub fn delete_sources(core: State<'_, Arc<Core>>, ids: Vec<String>) -> R<Vec<SourceDef>> {
        core.delete_sources(&ids).map_err(e)
    }

    #[tauri::command]
    pub async fn test_source(core: State<'_, Arc<Core>>, source: SourceDef) -> R<SourceTest> {
        let core = core.inner().clone();
        Ok(core.test_source(source).await)
    }

    /// Saves a text file (e.g. the "AI prompt for sources") to the user's Downloads folder.
    #[tauri::command]
    pub fn save_text_file(app: tauri::AppHandle, name: String, content: String) -> R<String> {
        use tauri::Manager;
        let dir = app.path().download_dir().map_err(e)?;
        let safe: String = name
            .chars()
            .map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '_' })
            .collect();
        let safe = safe.trim().trim_start_matches('.').to_string();
        let path = dir.join(if safe.is_empty() { "R.TechnoSprint.md".into() } else { safe });
        std::fs::write(&path, content).map_err(e)?;
        Ok(path.display().to_string())
    }

    /// Checks the embedding server/model used by Fast and Hybrid grouping.
    #[tauri::command]
    pub async fn test_embedder(core: State<'_, Arc<Core>>, base: String, model: String) -> R<String> {
        let core = core.inner().clone();
        core.test_embedder(&base, &model).await.map_err(e)
    }

    #[tauri::command]
    pub fn add_sources(core: State<'_, Arc<Core>>, sources: Vec<SourceDef>) -> R<Vec<SourceDef>> {
        core.add_sources(sources).map_err(e)
    }

    #[tauri::command]
    pub async fn inspect_json(core: State<'_, Arc<Core>>, url: String) -> R<crate::json_source::JsonInspect> {
        let core = core.inner().clone();
        core.inspect_json(&url).await.map_err(e)
    }

    #[tauri::command]
    pub fn source_statuses(core: State<'_, Arc<Core>>) -> R<Vec<SourceStatus>> {
        core.with_db(db::source_statuses).map_err(e)
    }

    #[tauri::command]
    pub fn reset_sources(core: State<'_, Arc<Core>>) -> R<SettingsView> {
        core.reset_sources().map_err(e)?;
        core.settings_view().map_err(e)
    }
}

#[cfg(feature = "gui")]
pub fn run() {
    use std::sync::Arc;
    use tauri::Manager;

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let core = core::Core::open(&dir).map_err(|e| e.to_string())?;
            app.manage(Arc::new(core));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_dashboard,
            commands::list_topics,
            commands::get_topic,
            commands::find_topic,
            commands::mark_all_seen,
            commands::clear_usage,
            commands::list_items,
            commands::get_timeline,
            commands::get_graph,
            commands::refresh,
            commands::explain_item,
            commands::item_explainer,
            commands::save_domains,
            commands::domain_usage,
            commands::get_settings,
            commands::save_settings,
            commands::save_api_key,
            commands::test_api_key,
            commands::set_source_enabled,
            commands::reset_sources,
            commands::add_source,
            commands::update_source,
            commands::delete_source,
            commands::delete_sources,
            commands::test_source,
            commands::source_statuses,
            commands::inspect_json,
            commands::add_sources,
            commands::test_embedder,
            commands::save_text_file,
            commands::item_sources,
            commands::item_dups,
            commands::split_dup,
            commands::rate_item,
            commands::set_item_read,
            commands::set_item_done,
            commands::delete_items,
            commands::delete_matching,
        ])
        .run(tauri::generate_context!())
        .expect("error while running R.TechnoSprint");
}
