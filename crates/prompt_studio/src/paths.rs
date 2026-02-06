use std::path::PathBuf;
use std::sync::OnceLock;

/// Returns the path to the default vaults directory.
/// 
/// On macOS: `~/Documents/Prompt Studio Vaults`
/// On Linux: `~/Documents/Prompt Studio Vaults` or `~/prompt-studio-vaults`
/// On Windows: `Documents\Prompt Studio Vaults`
pub fn default_vaults_dir() -> &'static PathBuf {
    static VAULTS_DIR: OnceLock<PathBuf> = OnceLock::new();
    VAULTS_DIR.get_or_init(|| {
        if let Some(docs_dir) = dirs::document_dir() {
            docs_dir.join("Prompt Studio Vaults")
        } else {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("prompt-studio-vaults")
        }
    })
}

/// Returns the path to the recent vaults file.
/// This stores a list of recently opened vault paths.
pub fn recent_vaults_file() -> PathBuf {
    // We use the same config directory as the main app
    let config_dir = dirs::config_dir()
        .map(|d| {
            if cfg!(target_os = "macos") {
                dirs::home_dir().unwrap_or(d).join(".config/prompt-studio")
            } else if cfg!(target_os = "windows") {
                d.join("Prompt Studio")
            } else {
                d.join("prompt-studio")
            }
        })
        .unwrap_or_else(|| PathBuf::from("."));
    
    config_dir.join("recent_vaults.json")
}

/// A list of recently opened vaults
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RecentVaults {
    pub vaults: Vec<RecentVaultEntry>,
}

/// An entry in the recent vaults list
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RecentVaultEntry {
    /// Path to the vault directory
    pub path: PathBuf,
    /// Name of the vault (from config)
    pub name: String,
    /// Last opened timestamp
    pub last_opened: chrono::DateTime<chrono::Utc>,
}

impl RecentVaults {
    /// Load recent vaults from disk
    pub fn load() -> Self {
        let path = recent_vaults_file();
        if path.exists() {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default()
        } else {
            Self::default()
        }
    }

    /// Save recent vaults to disk
    pub fn save(&self) -> anyhow::Result<()> {
        let path = recent_vaults_file();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, content)?;
        Ok(())
    }

    /// Add or update a vault entry
    pub fn add_or_update(&mut self, path: PathBuf, name: String) {
        let now = chrono::Utc::now();
        
        // Remove existing entry with same path
        self.vaults.retain(|v| v.path != path);
        
        // Add new entry at the front
        self.vaults.insert(0, RecentVaultEntry {
            path,
            name,
            last_opened: now,
        });
        
        // Keep only the most recent 20 vaults
        self.vaults.truncate(20);
    }

    /// Remove a vault from the list
    pub fn remove(&mut self, path: &PathBuf) {
        self.vaults.retain(|v| &v.path != path);
    }
}

/// Check if a directory is a vault (contains vault.toml)
pub fn is_vault_directory(path: &std::path::Path) -> bool {
    path.join(crate::Vault::CONFIG_FILE).exists()
}

/// Initialize a new vault in a directory
pub fn init_vault(path: &std::path::Path, name: impl Into<String>) -> anyhow::Result<crate::Vault> {
    use anyhow::Context;
    
    std::fs::create_dir_all(path)
        .with_context(|| format!("Failed to create vault directory: {:?}", path))?;
    
    let config = crate::VaultConfig::new(name);
    let vault = crate::Vault::new(path.to_path_buf(), config);
    
    let config_content = vault.config.to_toml()?;
    std::fs::write(vault.config_path(), config_content)
        .with_context(|| format!("Failed to write vault config: {:?}", vault.config_path()))?;
    
    Ok(vault)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_recent_vaults() {
        let mut recent = RecentVaults::default();
        
        recent.add_or_update(PathBuf::from("/path/to/vault1"), "Vault 1".to_string());
        recent.add_or_update(PathBuf::from("/path/to/vault2"), "Vault 2".to_string());
        
        assert_eq!(recent.vaults.len(), 2);
        assert_eq!(recent.vaults[0].name, "Vault 2"); // Most recent first
        
        // Updating moves to front
        recent.add_or_update(PathBuf::from("/path/to/vault1"), "Vault 1 Updated".to_string());
        assert_eq!(recent.vaults[0].name, "Vault 1 Updated");
        assert_eq!(recent.vaults.len(), 2);
    }
}
