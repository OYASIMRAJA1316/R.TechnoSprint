//! Google Gemini client (REST `v1beta/models/{model}:generateContent`).
//! Uses the same prompts and JSON schemas as the Claude client so results are interchangeable.
//! - Tagging and article explainers: `generationConfig.responseJsonSchema` (guaranteed JSON).
//!   The app reads the article itself, so no Google Search tool is needed (it is not on the free tier).
use crate::prompts::tag_user_message;
use crate::db::UntaggedItem;
use crate::models::{TagResult, Usage};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::time::Duration;

const API_BASE: &str = "https://generativelanguage.googleapis.com/v1beta/models";
pub const DEFAULT_TAG_MODEL: &str = "gemini-3.5-flash-lite";
/// Flash-Lite: larger free daily limit than 3.8 Flash (3.8 Flash returned 429 on the free tier).
pub const DEFAULT_CARD_MODEL: &str = "gemini-3.5-flash-lite";
/// Models offered in Settings (IDs from the official Gemini models page, 2026-11-27).
pub const MODELS: [&str; 3] = ["gemini-3.5-flash-lite", "gemini-3.8-flash", "gemini-4-hydrogen"];

pub struct Gemini {
    http: reqwest::Client,
    key: String,
    pub tag_model: String,
    pub card_model: String,
}

/// Non-thought text of the first candidate.
pub fn text_of(v: &Value) -> String {
    v["candidates"][0]["content"]["parts"]
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .filter(|p| p["thought"].as_bool() != Some(true))
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

pub fn usage_of(v: &Value) -> Usage {
    let u = &v["usageMetadata"];
    Usage {
        input_tokens: u["promptTokenCount"].as_i64().unwrap_or(0) - u["cachedContentTokenCount"].as_i64().unwrap_or(0),
        output_tokens: u["candidatesTokenCount"].as_i64().unwrap_or(0) + u["thoughtsTokenCount"].as_i64().unwrap_or(0),
        cache_read_tokens: u["cachedContentTokenCount"].as_i64().unwrap_or(0),
        cache_write_tokens: 0,
        web_searches: v["candidates"][0]["groundingMetadata"]["webSearchQueries"].as_array().map(|a| a.len() as i64).unwrap_or(0),
    }
}

fn check_finish(v: &Value, what: &str) -> Result<()> {
    if let Some(reason) = v["promptFeedback"]["blockReason"].as_str() {
        return Err(anyhow!("Gemini blocked the {what} request ({reason})"));
    }
    match v["candidates"][0]["finishReason"].as_str().unwrap_or("STOP") {
        "STOP" | "FINISH_REASON_UNSPECIFIED" => Ok(()),
        "MAX_TOKENS" => Err(anyhow!("Gemini {what} output was cut off (MAX_TOKENS)")),
        other => Err(anyhow!("Gemini stopped the {what} early ({other})")),
    }
}

impl Gemini {
    pub fn new(http: reqwest::Client, key: String, tag_model: String, card_model: String) -> Self {
        Self { http, key, tag_model, card_model }
    }

    async fn generate(&self, model: &str, body: &Value) -> Result<Value> {
        let url = format!("{API_BASE}/{model}:generateContent");
        let mut attempt = 0u32;
        loop {
            attempt += 1;
            let resp = self
                .http
                .post(&url)
                .timeout(Duration::from_secs(300))
                .header("x-goog-api-key", &self.key)
                .header("content-type", "application/json")
                .json(body)
                .send()
                .await;
            let resp = match resp {
                Ok(r) => r,
                Err(e) if attempt < 3 => {
                    tokio::time::sleep(Duration::from_secs(2 * attempt as u64)).await;
                    eprintln!("[warn] Gemini request error, retrying: {e}");
                    continue;
                }
                Err(e) => return Err(anyhow!("Could not reach the Gemini API: {e}")),
            };
            let status = resp.status().as_u16();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            if status == 200 {
                return Ok(v);
            }
            let msg = v["error"]["message"].as_str().unwrap_or("unknown error").to_string();
            // 429 can be a per-minute limit: wait once. 5xx: back off and retry.
            if (status == 429 && attempt < 2) || (status >= 500 && attempt < 3) {
                tokio::time::sleep(Duration::from_secs(if status == 429 { 20 } else { 3 * attempt as u64 })).await;
                continue;
            }
            return Err(match status {
                400 if msg.contains("API key") => anyhow!("Gemini API key was rejected. Check it in Settings."),
                401 | 403 => anyhow!("Gemini API key lacks permission ({status}): {msg}"),
                404 => anyhow!("Gemini model '{model}' was not found (404). Pick another model in Settings."),
                429 => anyhow!("Gemini free-tier quota reached (429). Try again later or switch provider in Settings. ({msg})"),
                _ => anyhow!("Gemini API error {status}: {msg}"),
            });
        }
    }

    pub async fn tag_items(&self, items: &[UntaggedItem], existing: &[String], system: &str, schema: Value) -> Result<(Vec<TagResult>, Usage)> {
        let body = json!({
            "systemInstruction": {"parts": [{"text": system}]},
            "contents": [{"role": "user", "parts": [{"text": tag_user_message(items, existing)}]}],
            "generationConfig": {
                "responseMimeType": "application/json",
                "responseJsonSchema": schema,
                "maxOutputTokens": 16000,
                // MEDIUM: better judgment on which topic an item really belongs to (still free tier).
                "thinkingConfig": {"thinkingLevel": "MEDIUM"}
            }
        });
        let v = self.generate(&self.tag_model, &body).await?;
        let usage = usage_of(&v);
        check_finish(&v, "tagging")?;
        let parsed: Value = serde_json::from_str(&text_of(&v)).map_err(|e| anyhow!("Bad Gemini tagging JSON: {e}"))?;
        let results: Vec<TagResult> = serde_json::from_value(parsed["items"].clone())?;
        Ok((results, usage))
    }

    /// One guaranteed-JSON answer from the explainer model (no search: the app supplies the page text).
    pub async fn json_call(&self, system: &str, user: &str, schema: Value) -> Result<(Value, Usage)> {
        let body = json!({
            "systemInstruction": {"parts": [{"text": system}]},
            "contents": [{"role": "user", "parts": [{"text": user}]}],
            "generationConfig": {
                "responseMimeType": "application/json",
                "responseJsonSchema": schema,
                "maxOutputTokens": 8000,
                "thinkingConfig": {"thinkingLevel": "MEDIUM"}
            }
        });
        let v = self.generate(&self.card_model, &body).await?;
        let usage = usage_of(&v);
        check_finish(&v, "explainer")?;
        let card = serde_json::from_str(&text_of(&v)).map_err(|e| anyhow!("Bad Gemini explainer JSON: {e}"))?;
        Ok((card, usage))
    }

    pub async fn ping(&self) -> Result<()> {
        let body = json!({
            "contents": [{"role": "user", "parts": [{"text": "Reply with: ok"}]}],
            "generationConfig": {"maxOutputTokens": 64, "thinkingConfig": {"thinkingLevel": "LOW"}}
        });
        self.generate(&self.tag_model, &body).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_response_shape() {
        let v = json!({
            "candidates": [{
                "content": {"parts": [{"text": "thinking…", "thought": true}, {"text": "{\"items\": "}, {"text": "[]}"}]},
                "finishReason": "STOP",
                "groundingMetadata": {"webSearchQueries": ["vla models"], "groundingChunks": [{"web": {"uri": "https://x", "title": "x"}}]}
            }],
            "usageMetadata": {"promptTokenCount": 100, "candidatesTokenCount": 20, "thoughtsTokenCount": 5, "cachedContentTokenCount": 10}
        });
        assert_eq!(text_of(&v), "{\"items\": []}");
        let u = usage_of(&v);
        assert_eq!((u.input_tokens, u.output_tokens, u.cache_read_tokens, u.web_searches), (90, 25, 10, 1));
        assert!(check_finish(&v, "t").is_ok());
        let cut = json!({"candidates": [{"finishReason": "MAX_TOKENS"}]});
        assert!(check_finish(&cut, "t").is_err());
        let blocked = json!({"promptFeedback": {"blockReason": "SAFETY"}});
        assert!(check_finish(&blocked, "t").is_err());
    }
}
