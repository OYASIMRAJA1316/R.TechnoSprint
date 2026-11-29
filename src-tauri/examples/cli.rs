//! Headless refresh for testing without the GUI:
//!   cargo run --no-default-features --example cli -- [data_dir]
//! Uses ANTHROPIC_API_KEY (or the key saved by the app in data_dir) when present.
use r_technosprint_lib::core::Core;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let dir = std::env::args().nth(1).unwrap_or_else(|| "/tmp/rtechnosprint-cli".into());
    let core = Core::open(std::path::Path::new(&dir))?;
    let s = core.refresh(|p| println!("[{}] {} ({}/{})", p.stage, p.message, p.done, p.total)).await?;
    println!("\nsummary: {}", serde_json::to_string_pretty(&s)?);
    let dash = core.with_db(|c| r_technosprint_lib::db::dashboard(c, core.active_ai().is_ok()))?;
    println!("items={} topics={} untagged={}", dash.total_items, dash.total_topics, dash.untagged_items);
    for t in dash.unseen_new_topics.iter().take(15) {
        println!("  NEW topic: {} [{}] x{}", t.name, t.domain, t.item_count);
    }
    Ok(())
}
