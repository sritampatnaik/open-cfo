//! Import preferences never contain a credential. OpenAI opt-in and key
//! management remain independent of model selection and local rules.
use super::Mode;
use crate::{Category, Entry, Error, Result, Store};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fmt};

pub(super) const LUNA: &str = "gpt-6-luna";
pub(super) const LOCAL: &str = "local";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    #[default]
    OpenAI,
    Ollama,
}

impl fmt::Display for Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OpenAI => "OpenAI",
            Self::Ollama => "Ollama",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tasks<T> {
    pub month: T,
    pub extraction: T,
    pub category: T,
    #[serde(default)]
    pub chat: T,
}

pub type Models = Tasks<String>;
pub type ModelOptions = Tasks<Vec<String>>;

pub fn model_options(provider: Provider) -> ModelOptions {
    let (month, extraction) = match provider {
        Provider::OpenAI => (
            [LUNA, "gpt-6.1-terra", "gpt-6.2-sol", LOCAL],
            ["gpt-6.2-sol", "gpt-6.1-terra", LUNA, LOCAL],
        ),
        Provider::Ollama => (
            ["qwen3:4b", "qwen3:8b", "gemma3:4b", LOCAL],
            ["qwen3:8b", "qwen3:4b", "gemma3:4b", LOCAL],
        ),
    };
    ModelOptions {
        month: month.map(String::from).into(),
        extraction: extraction.map(String::from).into(),
        category: month.map(String::from).into(),
        // Gemma 3 is useful for extraction but lacks native tool support.
        chat: match provider {
            Provider::OpenAI => vec![LOCAL, extraction[0], extraction[1], extraction[2]],
            Provider::Ollama => vec![LOCAL, "qwen3:8b", "qwen3:4b"],
        }
        .into_iter()
        .map(String::from)
        .collect(),
    }
}

impl Models {
    fn defaults(provider: Provider) -> Self {
        let options = model_options(provider);
        Self {
            month: options.month[0].clone(),
            extraction: options.extraction[0].clone(),
            category: options.category[0].clone(),
            chat: options.chat[0].clone(),
        }
    }

    fn validate(&self, provider: Provider) -> Result<()> {
        let options = model_options(provider);
        for (name, choices) in [
            (&self.month, options.month),
            (&self.extraction, options.extraction),
            (&self.category, options.category),
            (&self.chat, options.chat),
        ] {
            if choices.contains(name) {
                continue;
            }
            if provider == Provider::OpenAI {
                return Err(Error::Invalid(
                    "Choose a supported OpenAI model for each task.",
                ));
            }
            // Model names only. Never accept a URL, key, or Ollama cloud tag.
            if name.is_empty()
                || name.len() > 128
                || !name.as_bytes()[0].is_ascii_alphanumeric()
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.:/".contains(&c))
                || name.contains("..")
                || name.contains("//")
                || name.starts_with("sk-")
                || name.to_ascii_lowercase().contains("cloud")
            {
                return Err(Error::Invalid(
                    "Enter a local Ollama model name, for example qwen3:8b.",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub contains: String,
    pub category: Category,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub provider: Provider,
    // Legacy libraries used the import provider for both tasks.
    #[serde(default, rename = "chatProvider")]
    pub chat_provider: Option<Provider>,
    #[serde(default, rename = "shareSummaries")]
    pub share_summaries: bool,
    pub openai: Models,
    pub ollama: Models,
    pub rules: Vec<Rule>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: Provider::OpenAI,
            chat_provider: None,
            share_summaries: false,
            openai: Models::defaults(Provider::OpenAI),
            ollama: Models::defaults(Provider::Ollama),
            rules: Vec::new(),
        }
    }
}

impl Settings {
    pub fn models(&self) -> &Models {
        match self.provider {
            Provider::OpenAI => &self.openai,
            Provider::Ollama => &self.ollama,
        }
    }

    pub fn chat_provider(&self) -> Provider {
        self.chat_provider.unwrap_or(self.provider)
    }

    pub fn shares_summaries(&self, mode: Mode) -> bool {
        self.share_summaries && self.chat_model(mode).0 == "openai"
    }

    /// Chat is separately opt-in, including for existing import users.
    pub fn chat_model(&self, mode: Mode) -> (&'static str, &str) {
        match self.chat_provider() {
            Provider::OpenAI if mode == Mode::Enabled && self.openai.chat != LOCAL => {
                ("openai", &self.openai.chat)
            }
            Provider::Ollama if self.ollama.chat != LOCAL => ("ollama", &self.ollama.chat),
            _ => (LOCAL, LOCAL),
        }
    }

    /// Statement imports only.
    pub fn enabled(&self, mode: Mode) -> bool {
        let m = self.models();
        (self.provider == Provider::Ollama || mode == Mode::Enabled)
            && [&m.month, &m.extraction, &m.category]
                .iter()
                .any(|id| id.as_str() != LOCAL)
    }

    pub(crate) fn normalized(mut self) -> Result<Self> {
        self.openai.validate(Provider::OpenAI)?;
        self.ollama.validate(Provider::Ollama)?;
        if self.chat_provider() != Provider::OpenAI || self.openai.chat == LOCAL {
            self.share_summaries = false;
        }
        if self.rules.len() > 50 {
            return Err(Error::Invalid("Keep up to 50 category rules."));
        }
        let mut seen = HashSet::new();
        for rule in &mut self.rules {
            rule.contains = rule.contains.trim().to_owned();
            if rule.contains.is_empty()
                || rule.contains.chars().count() > 80
                || rule.contains.chars().any(char::is_control)
                || rule
                    .contains
                    .split_whitespace()
                    .any(|word| word.starts_with("sk-") && word.len() >= 20)
            {
                return Err(Error::Invalid(
                    "Enter 1–80 characters of description text per rule, without API keys or line breaks.",
                ));
            }
            if !seen.insert(rule.contains.to_lowercase()) {
                return Err(Error::Invalid("Each category rule needs different text."));
            }
        }
        Ok(self)
    }

    pub(super) fn matching_rule(&self, detail: &str) -> Option<&Rule> {
        let detail = detail.to_lowercase();
        self.rules
            .iter()
            .find(|r| !r.contains.is_empty() && detail.contains(&r.contains.to_lowercase()))
    }

    pub(super) fn apply_rules(&self, entries: &mut [Entry]) {
        if self.rules.is_empty() {
            return;
        }
        for row in entries {
            if let Some(rule) = self.matching_rule(&row.detail) {
                row.category = rule.category;
            }
        }
    }
}

impl Store {
    pub fn ai_settings(&self) -> Result<Settings> {
        let data: Option<Vec<u8>> = self
            .0
            .query_row("SELECT data FROM ai_settings WHERE id = 1", [], |r| {
                r.get(0)
            })
            .optional()?;
        match data {
            Some(bytes) => {
                let mut settings = serde_json::from_slice::<Settings>(&bytes)?;
                // Ledgers saved before Chat do not have the fourth task.
                for models in [&mut settings.openai, &mut settings.ollama] {
                    if models.chat.is_empty() {
                        models.chat = LOCAL.into();
                    }
                }
                settings.normalized()
            }
            None => Ok(Settings::default()),
        }
    }

    pub fn save_ai_settings(&self, settings: &Settings) -> Result<Settings> {
        let saved = settings.clone().normalized()?;
        self.0.execute(
            "INSERT INTO ai_settings (id,data) VALUES (1,?) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            [serde_json::to_vec(&saved)?],
        )?;
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_restart_without_changing_openai_consent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger.sqlite");
        let db = Store::open(&path).unwrap();
        let mut prefs = db.ai_settings().unwrap();
        assert_eq!(prefs, Settings::default());
        assert!(!prefs.enabled(db.openai_mode().unwrap()));
        db.set_openai_mode(Mode::Paused).unwrap();
        prefs.provider = Provider::Ollama;
        prefs.ollama.month = LOCAL.into();
        prefs.ollama.extraction = "my-model:q4_K_M".into();
        prefs.openai.category = "gpt-6.1-terra".into();
        prefs.rules.push(Rule {
            contains: " GRAB ".into(),
            category: Category::Transport,
        });
        let saved = db.save_ai_settings(&prefs).unwrap();
        assert_eq!(saved.rules[0].contains, "GRAB");
        assert!(saved.enabled(Mode::Paused));
        drop(db);
        let db = Store::open(path).unwrap();
        assert_eq!(db.openai_mode().unwrap(), Mode::Paused);
        let mut prefs = db.ai_settings().unwrap();
        assert_eq!(prefs, saved);
        prefs.provider = Provider::OpenAI;
        assert!(!prefs.enabled(db.openai_mode().unwrap()));
        assert_eq!(prefs.models().category, "gpt-6.1-terra");
    }

    #[test]
    fn invalid_rules_and_models_do_not_change_saved_preferences() {
        let db = Store::open(":memory:").unwrap();
        let mut draft = Settings::default();
        draft.rules.push(Rule {
            contains: "GRAB".into(),
            category: Category::Transport,
        });
        let saved = db.save_ai_settings(&draft).unwrap();
        for invalid in ["", "  ", " Grab ", "x\ny", &"x".repeat(81)] {
            draft.rules.push(Rule {
                contains: invalid.into(),
                category: Category::Dining,
            });
            assert!(db.save_ai_settings(&draft).is_err());
            draft.rules.pop();
        }
        for invalid in [
            "",
            "test:cloud",
            "example-cloud",
            "https://example.org",
            "sk-not-a-key",
        ] {
            draft.ollama.extraction = invalid.into();
            assert!(db.save_ai_settings(&draft).is_err());
        }
        draft.ollama = saved.ollama.clone();
        draft.openai.extraction = "not-supported".into();
        assert!(db.save_ai_settings(&draft).is_err());
        assert_eq!(db.ai_settings().unwrap(), saved);
    }
}
