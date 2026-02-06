use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Configuration for a Vault (workspace containing prompts)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultConfig {
    /// Name of the vault
    pub name: String,
    /// Version of the vault format
    pub version: u32,
    /// Whether git auto-commit is enabled
    pub git_auto_commit: bool,
    /// Default model for AI operations
    pub default_model: Option<String>,
}

impl Default for VaultConfig {
    fn default() -> Self {
        Self {
            name: String::from("My Prompts"),
            version: 1,
            git_auto_commit: true,
            default_model: None,
        }
    }
}

impl VaultConfig {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Default::default()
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

/// Represents a Vault - a directory containing prompts
#[derive(Debug, Clone)]
pub struct Vault {
    /// Path to the vault directory
    pub path: PathBuf,
    /// Vault configuration
    pub config: VaultConfig,
}

impl Vault {
    /// Config file name within a vault
    pub const CONFIG_FILE: &'static str = "vault.toml";
    /// Prompt file extension
    pub const PROMPT_EXTENSION: &'static str = "prompt.toml";

    /// Create a new Vault instance
    pub fn new(path: PathBuf, config: VaultConfig) -> Self {
        Self { path, config }
    }

    /// Get the path to the vault config file
    pub fn config_path(&self) -> PathBuf {
        self.path.join(Self::CONFIG_FILE)
    }

    /// Check if a path is a prompt file
    pub fn is_prompt_file(path: &std::path::Path) -> bool {
        path.to_string_lossy().ends_with(Self::PROMPT_EXTENSION)
    }

    /// Generate a filename for a prompt
    pub fn prompt_filename(name: &str, id: &crate::PromptId) -> String {
        let sanitized = sanitize_filename(name);
        format!("{}-{}.{}", sanitized, &id.0.to_string()[..8], Self::PROMPT_EXTENSION)
    }
}

/// Sanitize a string for use as a filename
fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_ascii_control() => '_',
            c => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vault_config_toml() {
        let config = VaultConfig::new("Test Vault");
        let toml_str = config.to_toml().unwrap();
        assert!(toml_str.contains("name = \"Test Vault\""));
        
        let parsed = VaultConfig::from_toml(&toml_str).unwrap();
        assert_eq!(parsed.name, "Test Vault");
    }

    #[test]
    fn test_sanitize_filename() {
        assert_eq!(sanitize_filename("Hello World"), "Hello World");
        assert_eq!(sanitize_filename("Test/Prompt"), "Test_Prompt");
        assert_eq!(sanitize_filename("What?"), "What_");
    }

    #[test]
    fn test_prompt_filename() {
        let id = crate::PromptId::new();
        let filename = Vault::prompt_filename("My Prompt", &id);
        assert!(filename.ends_with(".prompt.toml"));
        assert!(filename.starts_with("My Prompt-"));
    }
}
