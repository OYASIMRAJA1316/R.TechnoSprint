//! Provider switch: the refresh pipeline and topic cards talk to `Ai`, not to a vendor client.
use crate::claude::{self, Claude};
use crate::db::UntaggedItem;
use crate::gemini::Gemini;
use crate::models::{TagResult, Usage};
use crate::openai_compat::OpenAiCompat;
use anyhow::Result;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Claude,
    Gemini,
    /// Any OpenAI-compatible server: local (Ollama/LM Studio/vLLM) or hosted (Kimi, OpenRouter…).
    Local,
    /// Groq cloud (OpenAI-compatible, fast inference).
    Groq,
    /// DeepSeek API (OpenAI-compatible).
    DeepSeek,
}

impl Provider {
    pub const ALL: [Provider; 5] = [Provider::Claude, Provider::Gemini, Provider::Local, Provider::Groq, Provider::DeepSeek];

    pub fn parse(s: &str) -> Provider {
        match s.to_ascii_lowercase().as_str() {
            "gemini" => Provider::Gemini,
            "local" => Provider::Local,
            "groq" => Provider::Groq,
            "deepseek" => Provider::DeepSeek,
            _ => Provider::Claude,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Gemini => "gemini",
            Provider::Local => "local",
            Provider::Groq => "groq",
            Provider::DeepSeek => "deepseek",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::Gemini => "Gemini",
            Provider::Local => "Local / OpenAI-compatible",
            Provider::Groq => "Groq",
            Provider::DeepSeek => "DeepSeek",
        }
    }
    /// Key file in the data folder, and the env var used as a fallback.
    pub fn key_file(self) -> &'static str {
        match self {
            Provider::Claude => "api_key",
            Provider::Gemini => "gemini_key",
            Provider::Local => "local_key",
            Provider::Groq => "groq_key",
            Provider::DeepSeek => "deepseek_key",
        }
    }
    pub fn env_var(self) -> &'static str {
        match self {
            Provider::Claude => "ANTHROPIC_API_KEY",
            Provider::Gemini => "GEMINI_API_KEY",
            Provider::Local => "OPENAI_COMPAT_API_KEY",
            Provider::Groq => "GROQ_API_KEY",
            Provider::DeepSeek => "DEEPSEEK_API_KEY",
        }
    }
    /// Local servers usually need no key.
    pub fn key_required(self) -> bool {
        !matches!(self, Provider::Local)
    }
    /// Items per tagging request. Local models often run with a small context window;
    /// Groq's per-minute token limits can be low, so its batches are smaller too.
    pub fn tag_batch(self) -> usize {
        match self {
            Provider::Local => 8,
            Provider::Groq => 10,
            _ => 20,
        }
    }
}

pub enum Ai {
    Claude(Claude),
    Gemini(Gemini),
    /// Local, Groq and DeepSeek: all OpenAI-compatible.
    Compat(Provider, OpenAiCompat),
}

impl Ai {
    pub fn provider(&self) -> Provider {
        match self {
            Ai::Claude(_) => Provider::Claude,
            Ai::Gemini(_) => Provider::Gemini,
            Ai::Compat(p, _) => *p,
        }
    }
    pub fn tag_model(&self) -> String {
        match self {
            Ai::Claude(_) => claude::TAG_MODEL.into(),
            Ai::Gemini(g) => g.tag_model.clone(),
            Ai::Compat(_, l) => l.tag_model.clone(),
        }
    }
    pub fn card_model(&self) -> String {
        match self {
            Ai::Claude(_) => claude::CARD_MODEL.into(),
            Ai::Gemini(g) => g.card_model.clone(),
            Ai::Compat(_, l) => l.card_model.clone(),
        }
    }

    pub async fn tag_items(&self, items: &[UntaggedItem], existing: &[String], system: &str, schema: Value) -> Result<(Vec<TagResult>, Usage)> {
        match self {
            Ai::Claude(c) => c.tag_items(items, existing, system, schema).await,
            Ai::Gemini(g) => g.tag_items(items, existing, system, schema).await,
            Ai::Compat(_, l) => l.tag_items(items, existing, system, schema).await,
        }
    }

    /// One JSON answer from the explainer model of the active provider.
    pub async fn json_call(&self, system: &str, user: &str, schema: Value) -> Result<(Value, Usage)> {
        match self {
            Ai::Claude(c) => c.json_call(system, user, schema).await,
            Ai::Gemini(g) => g.json_call(system, user, schema).await,
            Ai::Compat(_, l) => l.json_call(system, user, schema).await,
        }
    }

    pub async fn ping(&self) -> Result<()> {
        match self {
            Ai::Claude(c) => c.ping().await,
            Ai::Gemini(g) => g.ping().await,
            Ai::Compat(_, l) => l.ping().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_ids_round_trip() {
        for p in Provider::ALL {
            assert_eq!(Provider::parse(p.id()), p);
        }
        assert_eq!(Provider::parse("DeepSeek"), Provider::DeepSeek);
        assert!(Provider::Groq.key_required() && Provider::DeepSeek.key_required());
        assert_eq!(Provider::Groq.key_file(), "groq_key");
        assert_eq!(Provider::DeepSeek.env_var(), "DEEPSEEK_API_KEY");
    }
}
