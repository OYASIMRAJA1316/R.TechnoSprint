//! Client for any OpenAI-compatible `/v1/chat/completions` server:
//! local (Ollama, LM Studio, vLLM — e.g. Qwen) or hosted (Kimi/Moonshot, OpenRouter, Groq…).
//! Same prompts and JSON schemas as the other providers.
use crate::claude;
use crate::prompts::tag_user_message;
use crate::db::UntaggedItem;
use crate::models::{TagResult, Usage};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::time::Duration;

pub const DEFAULT_BASE_URL: &str = "http://localhost:11434/v1";
pub const DEFAULT_MODEL: &str = "qwen3:8b";

/// Groq (checked 2026-11-29 on console.groq.com/docs/models): production chat models.
/// gpt-oss supports strict `json_schema`; the Llama models fall back to `json_object`.
pub const GROQ_BASE_URL: &str = "https://api.groq.com/openai/v1";
pub const GROQ_MODELS: [&str; 4] = ["openai/gpt-oss-20b", "openai/gpt-oss-120b", "llama-3.3-70b-versatile", "llama-3.1-8b-instant"];
pub const GROQ_TAG_MODEL: &str = "openai/gpt-oss-20b";
pub const GROQ_CARD_MODEL: &str = "openai/gpt-oss-120b";

/// DeepSeek (checked 2026-11-29 on api-docs.deepseek.com): `json_object` only (no `json_schema`),
/// the word "json" must be in the prompt, and thinking is on by default (toggled per request).
pub const DEEPSEEK_BASE_URL: &str = "https://api.deepseek.com";
pub const DEEPSEEK_MODELS: [&str; 2] = ["deepseek-flash", "deepseek-v4-pro"];
pub const DEEPSEEK_TAG_MODEL: &str = "deepseek-flash";
pub const DEEPSEEK_CARD_MODEL: &str = "deepseek-flash";

pub struct OpenAiCompat {
    http: reqwest::Client,
    base_url: String,
    key: Option<String>,
    pub tag_model: String,
    pub card_model: String,
    /// Ask Qwen3-style models to skip hidden reasoning when grouping (much faster).
    pub no_think: bool,
    /// Name used in error messages ("Groq", "DeepSeek"); None = a local / custom server.
    pub service: Option<&'static str>,
    /// Try `json_schema` before `json_object` (DeepSeek does not support it).
    pub json_schema: bool,
    /// Extra body fields for grouping calls and for explainer calls (e.g. DeepSeek's thinking switch).
    pub tag_extra: Value,
    pub card_extra: Value,
    /// Max output tokens for explainers (reasoning models need room for their thinking).
    pub card_max_tokens: u32,
}

/// Remove `<think>…</think>` blocks that reasoning models (e.g. Qwen3) put in the content.
pub fn strip_think(s: &str) -> String {
    let mut out = s.to_string();
    while let (Some(a), Some(b)) = (out.find("<think>"), out.find("</think>")) {
        if b < a {
            break;
        }
        out.replace_range(a..b + "</think>".len(), "");
    }
    out.trim().to_string()
}

pub fn usage_of(v: &Value) -> Usage {
    Usage {
        input_tokens: v["usage"]["prompt_tokens"].as_i64().unwrap_or(0),
        output_tokens: v["usage"]["completion_tokens"].as_i64().unwrap_or(0),
        ..Usage::default()
    }
}

impl OpenAiCompat {
    pub fn new(http: reqwest::Client, base_url: String, key: Option<String>, tag_model: String, card_model: String) -> Self {
        Self {
            http,
            base_url: base_url.trim_end_matches('/').to_string(),
            key,
            tag_model,
            card_model,
            no_think: false,
            service: None,
            json_schema: true,
            tag_extra: Value::Null,
            card_extra: Value::Null,
            card_max_tokens: 8000,
        }
    }

    /// Groq cloud: strict JSON schema where the model supports it, smaller requests.
    pub fn groq(http: reqwest::Client, key: String, tag_model: String, card_model: String) -> Self {
        let mut c = Self::new(http, GROQ_BASE_URL.into(), Some(key), tag_model, card_model);
        c.service = Some("Groq");
        c
    }

    /// DeepSeek: JSON mode only; thinking off for grouping (fast, cheap), on for explainers.
    pub fn deepseek(http: reqwest::Client, key: String, tag_model: String, card_model: String) -> Self {
        let mut c = Self::new(http, DEEPSEEK_BASE_URL.into(), Some(key), tag_model, card_model);
        c.service = Some("DeepSeek");
        c.json_schema = false;
        c.tag_extra = json!({"thinking": {"type": "disabled"}});
        c.card_extra = json!({"thinking": {"type": "enabled"}});
        c.card_max_tokens = 32000;
        c
    }

    fn name(&self) -> String {
        self.service.map(String::from).unwrap_or_else(|| format!("The model server at {}", self.base_url))
    }

    async fn post(&self, body: &Value) -> Result<(u16, Value)> {
        let mut req = self
            .http
            .post(format!("{}/chat/completions", self.base_url))
            .timeout(Duration::from_secs(900))
            .header("content-type", "application/json")
            .json(body);
        if let Some(k) = self.key.as_ref().filter(|k| !k.is_empty()) {
            req = req.bearer_auth(k);
        }
        let resp = req.send().await.map_err(|e| match (self.service, e.is_connect(), e.is_timeout()) {
            (Some(s), true, _) => anyhow!("Can't reach {s}. Check your internet connection."),
            (Some(s), _, true) => anyhow!("{s} timed out. Try again, or pick a smaller model."),
            (None, true, _) => anyhow!("Can't reach the model server at {}. If you use Ollama, start it with `ollama serve`.", self.base_url),
            (None, _, true) => anyhow!("The model server at {} timed out (local models can be slow; try a smaller model).", self.base_url),
            _ => anyhow!("{} request failed: {e}", self.name()),
        })?;
        let status = resp.status().as_u16();
        let v: Value = resp.json().await.unwrap_or(Value::Null);
        Ok((status, v))
    }

    fn error_for(&self, model: &str, status: u16, v: &Value) -> anyhow::Error {
        let msg = v["error"]["message"].as_str().or_else(|| v["error"].as_str()).unwrap_or("unknown error");
        let who = self.name();
        match status {
            401 | 403 => anyhow!("{who} rejected the API key ({status}): {msg}"),
            402 => anyhow!("{who}: insufficient balance (402). Top up your account. {msg}"),
            404 if self.service.is_none() => anyhow!("Model '{model}' not found ({msg}). For Ollama run: ollama pull {model}"),
            404 => anyhow!("{who}: model '{model}' not found ({msg})"),
            429 => anyhow!("{who}: rate limit or quota reached (429). Remaining articles wait for the next refresh. {msg}"),
            _ => anyhow!("{who} error {status}: {msg}"),
        }
    }

    /// One chat call. With a schema, asks for JSON (json_schema → json_object → plain fallback,
    /// because servers differ in what they support). Returns (text, usage).
    /// Request body for one call; `extra` fields (if an object) are merged in.
    pub fn body(model: &str, system: &str, user: &str, max_tokens: u32, extra: &Value) -> Value {
        let mut base = json!({
            "model": model,
            "max_tokens": max_tokens,
            "stream": false,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}]
        });
        if let Some(m) = extra.as_object() {
            for (k, v) in m {
                base[k] = v.clone();
            }
        }
        base
    }

    async fn chat(&self, model: &str, system: &str, user: &str, schema: Option<(&str, Value)>, max_tokens: u32, extra: &Value) -> Result<(String, Usage)> {
        let base = Self::body(model, system, user, max_tokens, extra);
        let mut formats: Vec<Option<Value>> = vec![];
        if let Some((name, s)) = schema {
            if self.json_schema {
                formats.push(Some(json!({"type": "json_schema", "json_schema": {"name": name, "schema": s, "strict": true}})));
            }
            formats.push(Some(json!({"type": "json_object"})));
        }
        formats.push(None);
        let mut last_err = None;
        for fmt in formats {
            let mut body = base.clone();
            if let Some(f) = fmt.clone() {
                body["response_format"] = f;
            }
            let (mut status, mut v) = self.post(&body).await?;
            // DeepSeek JSON mode can answer with blank content (invalid JSON blanked out): retry once.
            if status == 200 && fmt.is_some() && v["choices"][0]["message"]["content"].as_str().map_or(true, |t| t.trim().is_empty()) {
                (status, v) = self.post(&body).await?;
            }
            if status == 200 {
                if v["choices"][0]["finish_reason"].as_str() == Some("length") {
                    return Err(anyhow!("The model's answer was cut off (max tokens or context too small). With Ollama, raise OLLAMA_CONTEXT_LENGTH."));
                }
                let text = v["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string();
                return Ok((strip_think(&text), usage_of(&v)));
            }
            // Unsupported response_format → try the next, simpler format.
            if (status == 400 || status == 422) && fmt.is_some() {
                last_err = Some(self.error_for(model, status, &v));
                continue;
            }
            return Err(self.error_for(model, status, &v));
        }
        Err(last_err.unwrap_or_else(|| anyhow!("Model server returned no answer")))
    }

    pub async fn tag_items(&self, items: &[UntaggedItem], existing: &[String], system: &str, schema: Value) -> Result<(Vec<TagResult>, Usage)> {
        let mut user = tag_user_message(items, existing);
        if !self.json_schema {
            user.push_str("\n\nReply with JSON only."); // JSON mode requires the word "json" in the prompt
        }
        if self.no_think && self.tag_model.to_lowercase().contains("qwen3") {
            user.push_str("\n\n/no_think"); // Qwen3 soft switch: answer without the hidden reasoning step
        }
        let (text, usage) = self.chat(&self.tag_model, system, &user, Some(("tagging", schema)), 8000, &self.tag_extra).await?;
        let parsed = claude::extract_json(&text).ok_or_else(|| anyhow!("The model did not return valid tagging JSON"))?;
        let results: Vec<TagResult> = serde_json::from_value(parsed["items"].clone())
            .map_err(|e| anyhow!("Tagging JSON had the wrong shape: {e}"))?;
        Ok((results, usage))
    }

    /// One JSON answer from the explainer model.
    pub async fn json_call(&self, system: &str, user: &str, schema: Value) -> Result<(Value, Usage)> {
        let user = if self.json_schema { user.to_string() } else { format!("{user}\n\nReply with JSON only.") };
        let (text, usage) = self.chat(&self.card_model, system, &user, Some(("explainer", schema)), self.card_max_tokens, &self.card_extra).await?;
        let card = claude::extract_json(&text).ok_or_else(|| anyhow!("The model did not return a valid explainer"))?;
        Ok((card, usage))
    }

    pub async fn ping(&self) -> Result<()> {
        self.chat(&self.tag_model, "Reply with the single word ok.", "ok?", None, 256, &self.tag_extra).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_think_and_reads_usage() {
        assert_eq!(strip_think("<think>hmm\nmore</think>\n{\"a\":1}"), "{\"a\":1}");
        assert_eq!(strip_think("plain"), "plain");
        let v = json!({"usage": {"prompt_tokens": 12, "completion_tokens": 5}});
        let u = usage_of(&v);
        assert_eq!((u.input_tokens, u.output_tokens), (12, 5));
    }

    #[test]
    fn service_presets_and_body() {
        let http = reqwest::Client::new();
        let d = OpenAiCompat::deepseek(http.clone(), "k".into(), DEEPSEEK_TAG_MODEL.into(), DEEPSEEK_CARD_MODEL.into());
        assert_eq!(d.base_url, "https://api.deepseek.com");
        assert!(!d.json_schema);
        let b = OpenAiCompat::body("deepseek-flash", "s", "u", 100, &d.tag_extra);
        assert_eq!(b["thinking"]["type"], "disabled");
        assert_eq!(b["model"], "deepseek-flash");
        let b = OpenAiCompat::body("m", "s", "u", 100, &Value::Null);
        assert!(b.get("thinking").is_none());
        let g = OpenAiCompat::groq(http, "k".into(), GROQ_TAG_MODEL.into(), GROQ_CARD_MODEL.into());
        assert_eq!(g.base_url, "https://api.groq.com/openai/v1");
        assert!(g.json_schema && g.tag_extra.is_null());
    }
}
