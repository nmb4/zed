use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Unique identifier for a prompt
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PromptId(pub Uuid);

impl PromptId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for PromptId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for PromptId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// How the prompt was created
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PromptOrigin {
    /// User-created base prompt
    #[default]
    Base,
    /// Created via AI enhancement
    Enhanced,
    /// Created via AI evolution with notes
    Evolved,
    /// Duplicated from another prompt
    Duplicated,
}

/// The variant of enhancement used (only applicable when origin is Enhanced)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EnhancementVariant {
    /// Light improvements: typos, grammar, minor optimizations
    Allrounder,
    /// Full deconstruction and recompilation of the prompt
    DestructureRecompile,
    /// Creative improvements with higher temperature
    Creative,
}

/// A prompt with all its metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prompt {
    /// Unique identifier
    pub id: PromptId,
    /// User-defined name/title for the prompt
    pub name: String,
    /// The actual prompt content
    pub content: String,
    /// When the prompt was created
    pub created_at: DateTime<Utc>,
    /// When the prompt was last modified
    pub updated_at: DateTime<Utc>,
    /// Parent prompt ID (for tree structure)
    pub parent_id: Option<PromptId>,
    /// How this prompt was created
    pub origin: PromptOrigin,
    /// Enhancement variant (if origin is Enhanced)
    pub enhancement_variant: Option<EnhancementVariant>,
    /// Which AI model was used to create this version
    pub model_used: Option<String>,
    /// Whether the prompt is archived
    pub archived: bool,
}

impl Prompt {
    /// Create a new base prompt
    pub fn new(name: impl Into<String>, content: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: PromptId::new(),
            name: name.into(),
            content: content.into(),
            created_at: now,
            updated_at: now,
            parent_id: None,
            origin: PromptOrigin::Base,
            enhancement_variant: None,
            model_used: None,
            archived: false,
        }
    }

    /// Create an enhanced child prompt
    pub fn create_enhanced_child(
        &self,
        content: impl Into<String>,
        variant: EnhancementVariant,
        model: impl Into<String>,
    ) -> Self {
        let now = Utc::now();
        let variant_name = match variant {
            EnhancementVariant::Allrounder => "Allrounder",
            EnhancementVariant::DestructureRecompile => "Recompiled",
            EnhancementVariant::Creative => "Creative",
        };
        Self {
            id: PromptId::new(),
            name: format!("{} ({})", self.name, variant_name),
            content: content.into(),
            created_at: now,
            updated_at: now,
            parent_id: Some(self.id),
            origin: PromptOrigin::Enhanced,
            enhancement_variant: Some(variant),
            model_used: Some(model.into()),
            archived: false,
        }
    }

    /// Create an evolved child prompt
    pub fn create_evolved_child(
        &self,
        content: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: PromptId::new(),
            name: format!("{} (Evolved)", self.name),
            content: content.into(),
            created_at: now,
            updated_at: now,
            parent_id: Some(self.id),
            origin: PromptOrigin::Evolved,
            enhancement_variant: None,
            model_used: Some(model.into()),
            archived: false,
        }
    }

    /// Create a duplicate of this prompt as a new base prompt
    pub fn duplicate(&self) -> Self {
        let now = Utc::now();
        Self {
            id: PromptId::new(),
            name: format!("{} (Copy)", self.name),
            content: self.content.clone(),
            created_at: now,
            updated_at: now,
            parent_id: None,
            origin: PromptOrigin::Duplicated,
            enhancement_variant: None,
            model_used: None,
            archived: false,
        }
    }

    /// Update the content and bump updated_at
    pub fn update_content(&mut self, content: impl Into<String>) {
        self.content = content.into();
        self.updated_at = Utc::now();
    }

    /// Update the name and bump updated_at
    pub fn update_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
        self.updated_at = Utc::now();
    }

    /// Toggle archived status
    pub fn toggle_archived(&mut self) {
        self.archived = !self.archived;
        self.updated_at = Utc::now();
    }
}

/// TOML file representation for a prompt
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptFile {
    pub prompt: Prompt,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<crate::Note>,
}

impl PromptFile {
    pub fn new(prompt: Prompt) -> Self {
        Self {
            prompt,
            notes: Vec::new(),
        }
    }

    /// Serialize to TOML string
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    /// Deserialize from TOML string
    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_prompt() {
        let prompt = Prompt::new("Test Prompt", "Build me a website");
        assert_eq!(prompt.name, "Test Prompt");
        assert_eq!(prompt.content, "Build me a website");
        assert_eq!(prompt.origin, PromptOrigin::Base);
        assert!(prompt.parent_id.is_none());
    }

    #[test]
    fn test_enhanced_child() {
        let base = Prompt::new("Base", "Hello world");
        let enhanced = base.create_enhanced_child(
            "Hello world, enhanced",
            EnhancementVariant::Allrounder,
            "claude-3-5-sonnet",
        );
        assert_eq!(enhanced.parent_id, Some(base.id));
        assert_eq!(enhanced.origin, PromptOrigin::Enhanced);
        assert_eq!(enhanced.enhancement_variant, Some(EnhancementVariant::Allrounder));
    }

    #[test]
    fn test_toml_roundtrip() {
        let prompt = Prompt::new("Test", "Content here");
        let file = PromptFile::new(prompt);
        let toml_str = file.to_toml().unwrap();
        let parsed = PromptFile::from_toml(&toml_str).unwrap();
        assert_eq!(parsed.prompt.name, "Test");
        assert_eq!(parsed.prompt.content, "Content here");
    }
}
