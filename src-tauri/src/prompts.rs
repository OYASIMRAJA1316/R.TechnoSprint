//! Prompts and JSON schemas shared by every AI provider.
//! Built from the user's domains (Settings → Domains), so the app works for any field.
use crate::db::UntaggedItem;
use crate::models::DomainDef;
use crate::reader::PageText;
use serde_json::{json, Value};

/// Default domains (editable). Colours are slots of the validated light categorical palette.
pub fn default_domains() -> Vec<DomainDef> {
    vec![
        DomainDef {
            name: "Robotics".into(),
            color: "#f47230".into(),
            description: "Robots, mechanisms, control, ROS, manipulation, locomotion, drones, autonomous vehicles.".into(),
        },
        DomainDef {
            name: "Physical AI".into(),
            color: "#00b894".into(),
            description: "AI that acts in the physical world: robot foundation models, vision-language-action models, world models, sim-to-real, embodied agents, humanoid intelligence, physics simulation for AI training.".into(),
        },
        DomainDef {
            name: "AI".into(),
            color: "#257de0".into(),
            description: "Everything else in AI: LLMs, agents, reasoning, multimodal models, AI infrastructure and hardware, safety.".into(),
        },
    ]
}

/// The 8 categorical colours (validated light palette, fixed order).
pub const PALETTE: [&str; 8] = ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"];
pub const MAX_DOMAINS: usize = 8;

pub fn domain_list(domains: &[DomainDef]) -> String {
    let names: Vec<&str> = domains.iter().map(|d| d.name.as_str()).collect();
    match names.len() {
        0 => "technology".into(),
        1 => names[0].into(),
        n => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
    }
}

// ---------- tagging ----------

pub fn tag_system(domains: &[DomainDef]) -> String {
    let defs: String = domains.iter().map(|d| format!("  - \"{}\": {}\n", d.name, d.description.trim())).collect();
    format!(
        r#"You sort a stream of news items, papers, blog posts and code repositories for a practitioner who follows {list}. For every item you get, return one entry with the same ref number.

Fields:
- relevant: true if the item is about any of the domains below. false for general business gossip, politics, unrelated topics, job posts or spam.
- domain: exactly one of these names:
{defs}- summary: one plain sentence, max 25 words, saying what is new. No hype, no "this paper".
- importance: 1 to 5. 5 = major release or breakthrough most practitioners in the field should know about; 3 = solid, useful progress; 1 = minor or niche.
- topics: 1 to 3 technology or technique names a practitioner could look up and adopt (for example a method, a class of models, a tool category or an application area). Rules: Title Case, 1 to 4 words, no company names, no product names, no paper titles, no labels as broad as a whole domain. Topics are shelves that collect many items over weeks, not labels for one story. Prefer an existing topic name (copy it exactly) whenever the item's main technique or application area fits it; do not create a narrower variant of an existing topic (use "Robotaxi Safety", not "Robotaxi Vandalism" or "Robotaxi Incident Response"). Create a new topic only for a technique or application area that no existing topic covers, and name it broadly enough that other items could join it. Items in the same batch about the same thing must share the same topic name. Never use a domain name as a topic. For irrelevant items return an empty list."#,
        list = domain_list(domains),
    )
}

/// JSON schema for one tagging batch; the domain enum follows the user's domains.
pub fn tag_schema(domains: &[DomainDef]) -> Value {
    let names: Vec<&str> = domains.iter().map(|d| d.name.as_str()).collect();
    json!({
        "type": "object",
        "properties": {
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "ref": {"type": "integer"},
                        "relevant": {"type": "boolean"},
                        "domain": {"type": "string", "enum": names},
                        "summary": {"type": "string"},
                        "importance": {"type": "integer"},
                        "topics": {"type": "array", "items": {"type": "string"}}
                    },
                    "required": ["ref", "relevant", "domain", "summary", "importance", "topics"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["items"],
        "additionalProperties": false
    })
}

pub fn tag_user_message(items: &[UntaggedItem], existing_topics: &[String]) -> String {
    let existing = if existing_topics.is_empty() { "(none yet)".to_string() } else { existing_topics.join(" | ") };
    let mut listing = String::new();
    for (i, it) in items.iter().enumerate() {
        listing.push_str(&format!(
            "[ref {}] source: {} (hint: {})\ntitle: {}\nsnippet: {}\n\n",
            i + 1,
            it.source,
            it.domain_hint,
            it.title,
            it.snippet
        ));
    }
    format!("Existing topics (prefer these; copy the name exactly when one fits):\n{existing}\n\nItems to tag:\n\n{listing}")
}

// ---------- article / repo explainer ----------

/// Editable in Settings → Explainer. `{domains}` is replaced with the user's domain list.
pub const DEFAULT_EXPLAINER_PROMPT: &str = "You explain one article, paper or code repository to a busy practitioner who follows {domains}. \
Base the explanation on the page text provided; use your own knowledge only to add context, and say so when the page text was not available. \
Be concrete: name the method, model, dataset, hardware or tool, and give numbers when the page has them. \
Plain language, short sentences, no hype or marketing words.";

/// Fixed output contract appended to the user's prompt (the UI renders these keys).
const EXPLAINER_FORMAT: &str = r#"Reply with ONLY one JSON object with exactly these keys:
- "headline": one line, max 15 words, what this is.
- "whatIsIt": 2 to 4 sentences: what it is and how it works.
- "keyPoints": 3 to 6 short bullets with the most important facts or results.
- "whyItMatters": 1 to 2 sentences on why a practitioner should care.
- "whoItHelps": 2 to 5 short labels: roles, industries or application areas that benefit.
- "howToTry": 2 to 6 ordered steps to try or use it (install, run, read, or contact), naming real tools.
- "links": 0 to 6 objects {"name","url","kind","note"}; kind is one of repo, paper, docs, product, model, dataset, demo, other. Only URLs that appear in the page text or that you are certain exist.
- "maturity": "research", "emerging" or "production".
- "limitations": 0 to 4 short bullets: caveats, missing evidence, licence or hardware limits."#;

pub fn explainer_system(user_prompt: &str, domains: &[DomainDef]) -> String {
    let base = if user_prompt.trim().is_empty() { DEFAULT_EXPLAINER_PROMPT } else { user_prompt };
    format!("{}\n\n{}", base.replace("{domains}", &domain_list(domains)), EXPLAINER_FORMAT)
}

pub fn explainer_schema() -> Value {
    let list = json!({"type": "array", "items": {"type": "string"}});
    json!({
        "type": "object",
        "properties": {
            "headline": {"type": "string"},
            "whatIsIt": {"type": "string"},
            "keyPoints": list,
            "whyItMatters": {"type": "string"},
            "whoItHelps": list,
            "howToTry": list,
            "links": {"type": "array", "items": {
                "type": "object",
                "properties": {
                    "name": {"type": "string"},
                    "url": {"type": "string"},
                    "kind": {"type": "string", "enum": ["repo", "paper", "docs", "product", "model", "dataset", "demo", "other"]},
                    "note": {"type": "string"}
                },
                "required": ["name", "url", "kind", "note"],
                "additionalProperties": false
            }},
            "maturity": {"type": "string", "enum": ["research", "emerging", "production"]},
            "limitations": list
        },
        "required": ["headline", "whatIsIt", "keyPoints", "whyItMatters", "whoItHelps", "howToTry", "links", "maturity", "limitations"],
        "additionalProperties": false
    })
}

/// Facts about the item the app already has.
pub struct ItemFacts<'a> {
    pub title: &'a str,
    pub url: &'a str,
    pub source: &'a str,
    pub domain: &'a str,
    pub topics: Vec<String>,
    pub snippet: &'a str,
}

pub fn explainer_user_message(f: &ItemFacts, page: &PageText) -> String {
    let body = if page.text.trim().is_empty() {
        format!("(The page could not be read: {}. Only the title and snippet are available.)", page.note.clone().unwrap_or_default())
    } else {
        page.text.clone()
    };
    format!(
        "Title: {}\nURL: {}\nSource: {}\nDomain: {}\nTopics: {}\nSnippet: {}\n\nContent read from the link ({}):\n{}",
        f.title,
        f.url,
        f.source,
        f.domain,
        if f.topics.is_empty() { "-".into() } else { f.topics.join(", ") },
        f.snippet,
        page.kind,
        body
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_follow_domains() {
        let mut d = default_domains();
        d.push(DomainDef { name: "Biotech".into(), color: PALETTE[3].into(), description: "Gene editing, protein design.".into() });
        let sys = tag_system(&d);
        assert!(sys.contains("\"Biotech\": Gene editing"));
        assert!(sys.contains("Robotics, Physical AI, AI and Biotech"));
        let schema = tag_schema(&d);
        assert_eq!(schema["properties"]["items"]["items"]["properties"]["domain"]["enum"].as_array().unwrap().len(), 4);
        let ex = explainer_system("", &d);
        assert!(ex.contains("follows Robotics, Physical AI, AI and Biotech") && ex.contains("\"headline\""));
        let custom = explainer_system("Explain for a {domains} student.", &d[..1]);
        assert!(custom.starts_with("Explain for a Robotics student.") && custom.contains("keyPoints"));
    }
}
