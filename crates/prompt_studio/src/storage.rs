use anyhow::{Context as _, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use gpui::{EventEmitter, Context};

use crate::{Note, Prompt, PromptFile, PromptId, Vault, VaultConfig};

pub enum PromptStoreEvent {
    PromptCreated(PromptId),
    PromptUpdated(PromptId),
    PromptDeleted(PromptId),
    VaultLoaded,
}

/// Manages prompt storage and retrieval for a vault
pub struct PromptStore {
    vault: Vault,
    prompts: HashMap<PromptId, PromptFile>,
    children: HashMap<PromptId, Vec<PromptId>>,
}

impl EventEmitter<PromptStoreEvent> for PromptStore {}

impl PromptStore {
    /// Create a new PromptStore for the given vault path
    pub fn new(vault_path: PathBuf) -> Result<Self> {
        let config = Self::load_or_create_config(&vault_path)?;
        let vault = Vault::new(vault_path, config);
        
        Ok(Self {
            vault,
            prompts: HashMap::new(),
            children: HashMap::new(),
        })
    }

    /// Load or create the vault config
    fn load_or_create_config(vault_path: &Path) -> Result<VaultConfig> {
        let config_path = vault_path.join(Vault::CONFIG_FILE);
        
        if config_path.exists() {
            let content = std::fs::read_to_string(&config_path)
                .with_context(|| format!("Failed to read vault config: {:?}", config_path))?;
            VaultConfig::from_toml(&content)
                .with_context(|| "Failed to parse vault config")
        } else {
            let config = VaultConfig::default();
            Ok(config)
        }
    }

    /// Get the vault
    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    /// Load all prompts from the vault directory
    pub fn load_all(&mut self, cx: &mut Context<Self>) -> Result<()> {
        self.prompts.clear();
        self.children.clear();
        
        self.load_prompts_recursive(&self.vault.path.clone())?;
        self.rebuild_children_index();
        
        cx.emit(PromptStoreEvent::VaultLoaded);
        cx.notify();
        Ok(())
    }

    /// Recursively load prompts from a directory
    fn load_prompts_recursive(&mut self, dir: &Path) -> Result<()> {
        if !dir.exists() {
            return Ok(());
        }

        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            
            if path.is_dir() {
                self.load_prompts_recursive(&path)?;
            } else if Vault::is_prompt_file(&path) {
                if let Err(e) = self.load_prompt_file(&path) {
                    eprintln!("Warning: Failed to load prompt {:?}: {}", path, e);
                }
            }
        }
        
        Ok(())
    }

    /// Load a single prompt file
    fn load_prompt_file(&mut self, path: &Path) -> Result<()> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read prompt file: {:?}", path))?;
        let prompt_file = PromptFile::from_toml(&content)
            .with_context(|| format!("Failed to parse prompt file: {:?}", path))?;
        
        self.prompts.insert(prompt_file.prompt.id, prompt_file);
        Ok(())
    }

    /// Rebuild the parent->children index
    fn rebuild_children_index(&mut self) {
        self.children.clear();
        
        for prompt_file in self.prompts.values() {
            if let Some(parent_id) = prompt_file.prompt.parent_id {
                self.children
                    .entry(parent_id)
                    .or_default()
                    .push(prompt_file.prompt.id);
            }
        }
    }

    /// Save the vault config
    pub fn save_config(&self) -> Result<()> {
        let config_path = self.vault.config_path();
        let content = self.vault.config.to_toml()?;
        std::fs::write(&config_path, content)
            .with_context(|| format!("Failed to write vault config: {:?}", config_path))?;
        Ok(())
    }

    /// Save a prompt to disk
    pub fn save_prompt(&self, id: &PromptId) -> Result<PathBuf> {
        let prompt_file = self.prompts.get(id)
            .with_context(|| format!("Prompt not found: {}", id))?;
        
        let filename = Vault::prompt_filename(&prompt_file.prompt.name, id);
        let path = self.vault.path.join(&filename);
        
        let content = prompt_file.to_toml()?;
        std::fs::write(&path, content)
            .with_context(|| format!("Failed to write prompt: {:?}", path))?;
        
        Ok(path)
    }

    /// Create a new prompt and save it
    pub fn create_prompt(&mut self, name: impl Into<String>, content: impl Into<String>, cx: &mut Context<Self>) -> Result<PromptId> {
        let prompt = Prompt::new(name, content);
        let id = prompt.id;
        
        self.prompts.insert(id, PromptFile::new(prompt));
        self.save_prompt(&id)?;
        
        cx.emit(PromptStoreEvent::PromptCreated(id));
        cx.notify();
        Ok(id)
    }

    /// Get a prompt by ID
    pub fn get_prompt(&self, id: &PromptId) -> Option<&Prompt> {
        self.prompts.get(id).map(|f| &f.prompt)
    }

    /// Get a mutable prompt by ID
    pub fn get_prompt_mut(&mut self, id: &PromptId) -> Option<&mut Prompt> {
        self.prompts.get_mut(id).map(|f| &mut f.prompt)
    }

    /// Get notes for a prompt
    pub fn get_notes(&self, prompt_id: &PromptId) -> Option<&[Note]> {
        self.prompts.get(prompt_id).map(|f| f.notes.as_slice())
    }

    /// Add a note to a prompt
    pub fn add_note(&mut self, prompt_id: &PromptId, note: Note, cx: &mut Context<Self>) -> Result<()> {
        let prompt_file = self.prompts.get_mut(prompt_id)
            .with_context(|| format!("Prompt not found: {}", prompt_id))?;
        prompt_file.notes.push(note);
        self.save_prompt(prompt_id)?;
        cx.emit(PromptStoreEvent::PromptUpdated(*prompt_id));
        cx.notify();
        Ok(())
    }

    /// Remove a note from a prompt
    pub fn remove_note(&mut self, prompt_id: &PromptId, note_id: &crate::NoteId, cx: &mut Context<Self>) -> Result<()> {
        let prompt_file = self.prompts.get_mut(prompt_id)
            .with_context(|| format!("Prompt not found: {}", prompt_id))?;
        prompt_file.notes.retain(|n| n.id != *note_id);
        self.save_prompt(prompt_id)?;
        cx.emit(PromptStoreEvent::PromptUpdated(*prompt_id));
        cx.notify();
        Ok(())
    }

    /// Get all root prompts (no parent)
    pub fn root_prompts(&self) -> Vec<&Prompt> {
        self.prompts
            .values()
            .filter(|f| f.prompt.parent_id.is_none())
            .map(|f| &f.prompt)
            .collect()
    }

    /// Get children of a prompt
    pub fn get_children(&self, parent_id: &PromptId) -> Vec<&Prompt> {
        self.children
            .get(parent_id)
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| self.get_prompt(id))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Get the ancestry chain of a prompt (from root to prompt)
    pub fn get_ancestry(&self, id: &PromptId) -> Vec<&Prompt> {
        let mut ancestry = Vec::new();
        let mut current_id = Some(*id);
        
        while let Some(id) = current_id {
            if let Some(prompt) = self.get_prompt(&id) {
                ancestry.push(prompt);
                current_id = prompt.parent_id;
            } else {
                break;
            }
        }
        
        ancestry.reverse();
        ancestry
    }

    /// Create an enhanced child prompt
    pub fn create_enhanced_child(
        &mut self,
        parent_id: &PromptId,
        content: impl Into<String>,
        variant: crate::EnhancementVariant,
        model: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Result<PromptId> {
        let parent = self.get_prompt(parent_id)
            .with_context(|| format!("Parent prompt not found: {}", parent_id))?
            .clone();
        
        let child = parent.create_enhanced_child(content, variant, model);
        let child_id = child.id;
        
        self.prompts.insert(child_id, PromptFile::new(child));
        self.children.entry(*parent_id).or_default().push(child_id);
        self.save_prompt(&child_id)?;
        
        cx.emit(PromptStoreEvent::PromptCreated(child_id));
        cx.notify();
        Ok(child_id)
    }

    /// Create an evolved child prompt
    pub fn create_evolved_child(
        &mut self,
        parent_id: &PromptId,
        content: impl Into<String>,
        model: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Result<PromptId> {
        let parent = self.get_prompt(parent_id)
            .with_context(|| format!("Parent prompt not found: {}", parent_id))?
            .clone();
        
        let child = parent.create_evolved_child(content, model);
        let child_id = child.id;
        
        self.prompts.insert(child_id, PromptFile::new(child));
        self.children.entry(*parent_id).or_default().push(child_id);
        self.save_prompt(&child_id)?;
        
        cx.emit(PromptStoreEvent::PromptCreated(child_id));
        cx.notify();
        Ok(child_id)
    }

    /// Duplicate a prompt as a new base prompt
    pub fn duplicate_prompt(&mut self, id: &PromptId, cx: &mut Context<Self>) -> Result<PromptId> {
        let original = self.get_prompt(id)
            .with_context(|| format!("Prompt not found: {}", id))?
            .clone();
        
        let duplicate = original.duplicate();
        let dup_id = duplicate.id;
        
        self.prompts.insert(dup_id, PromptFile::new(duplicate));
        self.save_prompt(&dup_id)?;
        
        cx.emit(PromptStoreEvent::PromptCreated(dup_id));
        cx.notify();
        Ok(dup_id)
    }

    /// Update prompt content
    pub fn update_prompt_content(&mut self, id: &PromptId, content: impl Into<String>, cx: &mut Context<Self>) -> Result<()> {
        let prompt = self.get_prompt_mut(id)
            .with_context(|| format!("Prompt not found: {}", id))?;
        prompt.update_content(content);
        self.save_prompt(id)?;
        cx.emit(PromptStoreEvent::PromptUpdated(*id));
        cx.notify();
        Ok(())
    }

    /// Update prompt name
    pub fn update_prompt_name(&mut self, id: &PromptId, name: impl Into<String>, cx: &mut Context<Self>) -> Result<()> {
        let prompt = self.get_prompt_mut(id)
            .with_context(|| format!("Prompt not found: {}", id))?;
        prompt.update_name(name);
        self.save_prompt(id)?;
        cx.emit(PromptStoreEvent::PromptUpdated(*id));
        cx.notify();
        Ok(())
    }

    /// Toggle prompt archived status
    pub fn toggle_archived(&mut self, id: &PromptId, cx: &mut Context<Self>) -> Result<()> {
        let prompt = self.get_prompt_mut(id)
            .with_context(|| format!("Prompt not found: {}", id))?;
        prompt.toggle_archived();
        self.save_prompt(id)?;
        cx.emit(PromptStoreEvent::PromptUpdated(*id));
        cx.notify();
        Ok(())
    }

    /// Delete a prompt (optionally with children)
    pub fn delete_prompt(&mut self, id: &PromptId, delete_children: bool, cx: &mut Context<Self>) -> Result<()> {
        if delete_children {
            let children: Vec<_> = self.get_children(id).iter().map(|p| p.id).collect();
            for child_id in children {
                self.delete_prompt(&child_id, true, cx)?;
            }
        }

        if let Some(prompt_file) = self.prompts.remove(id) {
            let filename = Vault::prompt_filename(&prompt_file.prompt.name, id);
            let path = self.vault.path.join(&filename);
            if path.exists() {
                std::fs::remove_file(&path)?;
            }
        }

        self.children.remove(id);
        for children in self.children.values_mut() {
            children.retain(|child_id| child_id != id);
        }

        cx.emit(PromptStoreEvent::PromptDeleted(*id));
        cx.notify();
        Ok(())
    }

    /// Get all prompts (for iteration)
    pub fn all_prompts(&self) -> impl Iterator<Item = &Prompt> {
        self.prompts.values().map(|f| &f.prompt)
    }

    /// Count of all prompts
    pub fn prompt_count(&self) -> usize {
        self.prompts.len()
    }

    /// Update the default model for the vault
    pub fn update_default_model(&mut self, model_id: String, _cx: &mut Context<Self>) -> Result<()> {
        self.vault.config.default_model = Some(model_id);
        self.save_config()?;
        Ok(())
    }
}
