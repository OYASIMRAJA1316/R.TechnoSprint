//! Claude Messages API client (raw HTTP: there is no official Rust SDK).
//! - Item tagging: Claude Haiku 5.5 with structured outputs (guaranteed JSON).
//! - Article explainers: Claude Sonnet 5.5 with structured outputs; the app supplies the page text.
use crate::db::UntaggedItem;
use crate::models::{TagResult, Usage};
use crate::prompts::tag_user_message;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::time::Duration;

const API_URL: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2026-10-21";
pub const TAG_MODEL: &str = "claude-haiku-5-5";
pub const CARD_MODEL: &str = "claude-sonnet-5-5";

pub struct Claude {
    http: reqwest::Client,
    key: String,
}

fn usage_of(v: &Value) -> Usage {
    let u = &v["usage"];
    Usage {
        input_tokens: u["input_tokens"].as_i64().unwrap_or(0),
        output_tokens: u["output_tokens"].as_i64().unwrap_or(0),
        cache_read_tokens: u["cache_read_input_tokens"].as_i64().unwrap_or(0),
        cache_write_tokens: u["cache_creation_input_tokens"].as_i64().unwrap_or(0),
        web_searches: u["server_tool_use"]["web_search_requests"].as_i64().unwrap_or(0),
    }
}

pub fn text_of(v: &Value) -> String {
    v["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

/// Pull the JSON object out of free text (tolerates ``` fences and prose around it).
pub fn extract_json(s: &str) -> Option<Value> {
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str(&s[start..=end]).ok()
}

impl Claude {
    pub fn new(http: reqwest::Client, key: String) -> Self {
        Self { http, key }
    }

    async fn post(&self, body: &Value, beta: Option<&str>) -> Result<Value> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut req = self
                .http
                .post(API_URL)
                .timeout(Duration::from_secs(600))
                .header("x-api-key", &self.key)
                .header("anthropic-version", API_VERSION)
                .header("content-type", "application/json")
                .json(body);
            if let Some(b) = beta {
                req = req.header("anthropic-beta", b);
            }
            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) if attempt < 3 => {
                    tokio::time::sleep(Duration::from_secs(2 * attempt)).await;
                    log::warn(&format!("Claude request error, retrying: {e}"));
                    continue;
                }
                Err(e) => return Err(anyhow!("Could not reach the Claude API: {e}")),
            };
            let status = resp.status().as_u16();
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if status == 200 {
                return Ok(v);
            }
            let msg = v["error"]["message"].as_str().unwrap_or("unknown error").to_string();
            let retryable = status == 429 || status == 529 || status >= 500 || status == 408;
            if retryable && attempt < 4 {
                let wait = retry_after.unwrap_or(2u64.pow(attempt as u32)).min(60);
                tokio::time::sleep(Duration::from_secs(wait)).await;
                continue;
            }
            return Err(match status {
                401 => anyhow!("Claude API key was rejected (401). Check it in Settings."),
                403 => anyhow!("Claude API key lacks permission (403): {msg}"),
                429 => anyhow!("Claude API rate limit reached (429). Try again in a minute."),
                _ => anyhow!("Claude API error {status}: {msg}"),
            });
        }
    }

    /// Tag a batch of items: relevance, domain, one-line summary, importance, 1–3 topics.
    pub async fn tag_items(&self, items: &[UntaggedItem], existing: &[String], system: &str, schema: Value) -> Result<(Vec<TagResult>, Usage)> {
        let body = json!({
            "model": TAG_MODEL,
            "max_tokens": 12000,
            "output_config": {"effort": "low", "format": {"type": "json_schema", "schema": schema}},
            "system": [{"type": "text", "text": system, "cache_control": {"type": "ephemeral"}}],
            "messages": [{"role": "user", "content": tag_user_message(items, existing)}]
        });
        let v = self.post(&body, None).await?;
        let usage = usage_of(&v);
        match v["stop_reason"].as_str() {
            Some("refusal") => return Err(anyhow!("Claude declined to tag this batch")),
            Some("max_tokens") => return Err(anyhow!("Tagging output was cut off (max_tokens)")),
            _ => {}
        }
        let parsed: Value = serde_json::from_str(&text_of(&v)).map_err(|e| anyhow!("Bad tagging JSON: {e}"))?;
        let results: Vec<TagResult> = serde_json::from_value(parsed["items"].clone())?;
        Ok((results, usage))
    }

    /// One guaranteed-JSON answer from the explainer model (Sonnet 5.5, with server-side refusal fallback).
    pub async fn json_call(&self, system: &str, user: &str, schema: Value) -> Result<(Value, Usage)> {
        let body = json!({
            "model": CARD_MODEL,
            "max_tokens": 8000,
            "output_config": {"effort": "medium", "format": {"type": "json_schema", "schema": schema}},
            "fallbacks": "default",
            "system": [{"type": "text", "text": system, "cache_control": {"type": "ephemeral"}}],
            "messages": [{"role": "user", "content": user}]
        });
        let v = self.post(&body, Some("server-side-fallback-2026-07-01")).await?;
        let usage = usage_of(&v);
        match v["stop_reason"].as_str() {
            Some("refusal") => return Err(anyhow!("Claude declined to explain this article")),
            Some("max_tokens") => return Err(anyhow!("The explainer was cut off (max_tokens)")),
            _ => {}
        }
        let card = serde_json::from_str(&text_of(&v)).map_err(|e| anyhow!("Bad explainer JSON: {e}"))?;
        Ok((card, usage))
    }

    /// Cheap call to validate a key from Settings.
    pub async fn ping(&self) -> Result<()> {
        let body = json!({
            "model": TAG_MODEL,
            "max_tokens": 16,
            "output_config": {"effort": "low"},
            "messages": [{"role": "user", "content": "Reply with: ok"}]
        });
        self.post(&body, None).await.map(|_| ())
    }
}

/// Tiny logging shim so the core stays dependency-free.
pub mod log {
    pub fn warn(msg: &str) {
        eprintln!("[warn] {msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_json_from_fenced_text() {
        let s = "Here you go:\n```json\n{\"whatIsIt\": \"x\", \"areas\": [\"a\"]}\n```\nDone.";
        let v = extract_json(s).unwrap();
        assert_eq!(v["whatIsIt"], "x");
        assert!(extract_json("no json").is_none());
    }

    #[test]
    fn tag_result_deserializes() {
        let v = serde_json::json!({"items": [{"ref": 1, "relevant": true, "domain": "AI", "summary": "s", "importance": 3, "topics": ["AI Agents"]}]});
        let r: Vec<TagResult> = serde_json::from_value(v["items"].clone()).unwrap();
        assert_eq!(r[0].reference, 1);
    }
}
