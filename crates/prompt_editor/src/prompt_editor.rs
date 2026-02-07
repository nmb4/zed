use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, Render, Window, DismissEvent,
    SharedString, WeakEntity, Task, ClickEvent, Styled, InteractiveElement, AnyView,
};
use prompt_studio::{PromptId, PromptStore, LlmService, EnhancementVariant, PromptStoreEvent};
use ui::prelude::*;
use ui::{Modal, ModalHeader, Section, Tooltip};
use workspace::ModalView;
use workspace::{Item, Workspace};
use editor::{Editor, EditorEvent};
use language::{Buffer, BufferEvent};
use util::ResultExt;
use std::time::Duration;
use std::sync::Arc;
use language_model::{LanguageModel, LanguageModelProvider, LanguageModelRegistry, ConfigurationViewTargetAgent};
use language_models::AllLanguageModelSettings;
use settings::Settings;

/// A modal wrapper for displaying a provider's configuration view
pub struct ProviderConfigurationModal {
    configuration_view: AnyView,
    focus_handle: FocusHandle,
}

impl ProviderConfigurationModal {
    pub fn new(configuration_view: AnyView, cx: &mut App) -> Self {
        Self {
            configuration_view,
            focus_handle: cx.focus_handle(),
        }
    }
}

impl Focusable for ProviderConfigurationModal {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ProviderConfigurationModal {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w(rems(36.0))
            .bg(cx.theme().colors().elevated_surface_background)
            .border_1()
            .border_color(cx.theme().colors().border)
            .rounded_md()
            .shadow_lg()
            .child(
                Modal::new("provider-configuration", None)
                    .header(
                        ModalHeader::new()
                            .headline("Configure API Key")
                            .show_dismiss_button(true)
                    )
                    .child(
                        Section::new()
                            .child(self.configuration_view.clone())
                    )
            )
    }
}

impl EventEmitter<DismissEvent> for ProviderConfigurationModal {}

impl ModalView for ProviderConfigurationModal {}

pub struct PromptEditor {
    workspace: WeakEntity<Workspace>,
    prompt_id: PromptId,
    prompt_store: Entity<PromptStore>,
    editor: Entity<Editor>,
    buffer: Entity<Buffer>,
    name_editor: Entity<Editor>,
    is_editing_name: bool,
    use_memory: bool,
    pending_save: Option<Task<()>>,
    is_processing: bool,
    status_message: Option<String>,
    selected_model: Option<Arc<dyn LanguageModel>>,
}

impl PromptEditor {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        prompt_id: PromptId,
        prompt_store: Entity<PromptStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prompt = prompt_store.read(cx).get_prompt(&prompt_id).cloned().expect("Prompt not found");
        
        let buffer = cx.new(|cx| {
            Buffer::local(prompt.content, cx)
        });

        let editor = cx.new(|cx| {
            Editor::for_buffer(buffer.clone(), None, window, cx)
        });

        let name_editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Enter prompt name...", window, cx);
            editor
        });

        cx.subscribe(&prompt_store, |this, _store, event, cx| {
            match event {
                PromptStoreEvent::PromptUpdated(id) => {
                    if *id == this.prompt_id {
                        this.sync_from_store(cx);
                    }
                }
                PromptStoreEvent::PromptDeleted(id) => {
                    if *id == this.prompt_id {
                        // Prompt was deleted, the editor should close
                        // For now, just prevent further edits by clearing the buffer
                        this.buffer.update(cx, |buffer, cx| {
                            buffer.set_text("[Prompt was deleted]", cx);
                        });
                    }
                }
                _ => {}
            }
        }).detach();

        cx.subscribe(&buffer, |this, _buffer, event, cx| {
            if let BufferEvent::Edited = event {
                this.schedule_save(cx);
            }
        }).detach();

        cx.subscribe_in(&name_editor, window, |this, _editor, event: &EditorEvent, window, cx| {
            match event {
                EditorEvent::Blurred => {
                    this.confirm_name_edit(window, cx);
                }
                _ => {}
            }
        }).detach();

        let selected_model = LanguageModelRegistry::global(cx)
            .read(cx)
            .default_model()
            .map(|configured| configured.model);

        Self {
            workspace,
            prompt_id,
            prompt_store,
            editor,
            buffer,
            name_editor,
            is_editing_name: false,
            use_memory: false,
            pending_save: None,
            is_processing: false,
            status_message: None,
            selected_model,
        }
    }

    pub fn prompt_id(&self) -> PromptId {
        self.prompt_id
    }

    pub fn prompt_store(&self) -> &Entity<PromptStore> {
        &self.prompt_store
    }

    fn toggle_memory(&mut self, cx: &mut Context<Self>) {
        self.use_memory = !self.use_memory;
        cx.notify();
    }

    fn available_models(&self, cx: &App) -> Vec<Arc<dyn LanguageModel>> {
        let registry = LanguageModelRegistry::global(cx).read(cx);
        let all_models: Vec<Arc<dyn LanguageModel>> = registry.available_models(cx).collect();

        // Get user-configured models from settings
        let settings = AllLanguageModelSettings::get_global(cx);

        // Build lookup of configured models by provider
        // Map provider_id string to list of configured model names
        let mut configured_models_by_provider: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();

        if !settings.anthropic.available_models.is_empty() {
            configured_models_by_provider.insert("anthropic".to_string(), settings.anthropic.available_models.iter().map(|m| m.name.to_string()).collect());
        }
        if !settings.open_router.available_models.is_empty() {
            configured_models_by_provider.insert("openrouter".to_string(), settings.open_router.available_models.iter().map(|m| m.name.to_string()).collect());
        }
        if !settings.openai.available_models.is_empty() {
            configured_models_by_provider.insert("openai".to_string(), settings.openai.available_models.iter().map(|m| m.name.to_string()).collect());
        }
        if !settings.ollama.available_models.is_empty() {
            configured_models_by_provider.insert("ollama".to_string(), settings.ollama.available_models.iter().map(|m| m.name.to_string()).collect());
        }
        if !settings.mistral.available_models.is_empty() {
            configured_models_by_provider.insert("mistral".to_string(), settings.mistral.available_models.iter().map(|m| m.name.to_string()).collect());
        }
        if !settings.deepseek.available_models.is_empty() {
            configured_models_by_provider.insert("deepseek".to_string(), settings.deepseek.available_models.iter().map(|m| m.name.to_string()).collect());
        }
        if !settings.google.available_models.is_empty() {
            configured_models_by_provider.insert("google".to_string(), settings.google.available_models.iter().map(|m| m.name.to_string()).collect());
        }

        // If user has configured specific models, filter to only show those
        if !configured_models_by_provider.is_empty() {
            all_models.into_iter()
                .filter(|model| {
                    let provider_id = model.provider_id().0.to_string();
                    let model_id = model.id().0.to_string();

                    // Check if this provider has configured models
                    if let Some(configured_models) = configured_models_by_provider.get(&provider_id) {
                        // Check if this model matches any configured model
                        // For OpenRouter, model_id is like "anthropic/claude-3.5-sonnet"
                        // but config might have "claude-3.5-sonnet", so we check suffix match
                        configured_models.iter().any(|configured| {
                            &model_id == configured || model_id.ends_with(configured)
                        })
                    } else {
                        false
                    }
                })
                .collect()
        } else {
            // No user configuration, return all available models
            all_models
        }
    }

    fn set_selected_model(&mut self, model: Arc<dyn LanguageModel>, cx: &mut Context<Self>) {
        log::info!("Selected model changed to: {} (provider: {})", model.name().0, model.provider_id().0);
        self.selected_model = Some(model);
        cx.notify();
    }

    fn selected_model_name(&self) -> String {
        self.selected_model
            .as_ref()
            .map(|m| m.name().0.to_string())
            .unwrap_or_else(|| "Default".to_string())
    }

    fn selected_model_provider(&self, cx: &App) -> Option<Arc<dyn LanguageModelProvider>> {
        self.selected_model.as_ref().and_then(|model| {
            LanguageModelRegistry::global(cx)
                .read(cx)
                .provider(&model.provider_id())
        })
    }

    fn open_provider_configuration(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(provider) = self.selected_model_provider(cx) {
            let configuration_view = provider.configuration_view(
                ConfigurationViewTargetAgent::ZedAgent,
                window,
                cx,
            );
            self.workspace
                .update(cx, |workspace, cx| {
                    workspace.toggle_modal(window, cx, |_window, cx| {
                        ProviderConfigurationModal::new(configuration_view, cx)
                    });
                })
                .log_err();
        }
    }

    fn start_name_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).cloned().expect("Prompt not found");
        self.name_editor.update(cx, |editor, cx| {
            editor.set_text(prompt.name, window, cx);
            editor.select_all(&editor::actions::SelectAll, window, cx);
        });
        self.is_editing_name = true;
        self.name_editor.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn confirm_name_edit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_editing_name {
            return;
        }
        
        let new_name = self.name_editor.read(cx).text(cx);
        if !new_name.is_empty() {
            let prompt_id = self.prompt_id;
            self.prompt_store.update(cx, |store, cx| {
                store.update_prompt_name(&prompt_id, new_name, cx).log_err();
            });
        }
        
        self.is_editing_name = false;
        cx.notify();
    }

    fn _cancel_name_edit(&mut self, cx: &mut Context<Self>) {
        self.is_editing_name = false;
        cx.notify();
    }

    fn auto_generate_name(&mut self, cx: &mut App) {
        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).cloned().expect("Prompt not found");
        let prompt_id = self.prompt_id;
        let prompt_store = self.prompt_store.clone();
        let selected_model = self.selected_model.clone();

        let task = LlmService::generate_prompt_name(&prompt, selected_model, cx);

        cx.spawn(async move |cx| {
            let new_name = task.await?;
            prompt_store.update(cx, |store, cx| {
                store.update_prompt_name(&prompt_id, new_name.trim(), cx)
            }).log_err();
            anyhow::Ok(())
        }).detach_and_log_err(cx);
    }

    fn sync_from_store(&mut self, cx: &mut Context<Self>) {
        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).cloned().expect("Prompt not found");
        let new_content = prompt.content;
        self.buffer.update(cx, |buffer, cx| {
            if buffer.text() != new_content {
                buffer.set_text(new_content, cx);
            }
        });
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        let prompt_id = self.prompt_id;
        let prompt_store = self.prompt_store.clone();
        let buffer = self.buffer.clone();

        self.pending_save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            
            let content = buffer.update(cx, |buffer, _cx| buffer.text());
            
            prompt_store.update(cx, |store, cx| {
                store.update_prompt_content(&prompt_id, content, cx)
            }).log_err();
            
            this.update(cx, |this, _cx| {
                this.pending_save = None;
            }).log_err();
        }));
    }

    pub fn enhance(&mut self, variant: EnhancementVariant, cx: &mut Context<Self>) {
        if self.is_processing {
            log::warn!("Enhance called while already processing");
            return;
        }

        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).cloned().expect("Prompt not found");
        log::info!("Starting enhance for prompt '{}' (id: {:?}) with variant {:?}", prompt.name, prompt.id, variant);

        let model_name = self.selected_model_name();
        log::debug!("Using model: {}", model_name);

        self.is_processing = true;
        self.status_message = Some("Enhancing prompt...".to_string());
        cx.notify();

        let selected_model = self.selected_model.clone();
        let task = LlmService::enhance_prompt(&prompt, variant, selected_model, cx);

        let prompt_store = self.prompt_store.clone();
        let parent_id = self.prompt_id;

        cx.spawn(async move |this, cx| {
            log::debug!("Enhance task started, awaiting LLM response...");
            let result = task.await;
            log::info!("Enhance task completed with result: {}", if result.is_ok() { "Ok" } else { "Err" });

            this.update(cx, |this, cx| {
                this.is_processing = false;
                match result {
                    Ok(enhanced_content) => {
                        log::info!("Enhance successful, content length: {} chars", enhanced_content.len());
                        this.status_message = Some("Prompt enhanced!".to_string());
                        prompt_store.update(cx, |store, cx| {
                            log::debug!("Creating enhanced child prompt for parent {:?}", parent_id);
                            store.create_enhanced_child(&parent_id, enhanced_content, variant, &model_name, cx)
                        }).log_err();
                    }
                    Err(error) => {
                        log::error!("Enhance failed: {}", error);
                        this.status_message = Some(format!("Error: {}", error));
                    }
                }
                cx.notify();
            }).log_err();

            anyhow::Ok(())
        }).detach();
    }

    pub fn evolve(&mut self, cx: &mut Context<Self>) {
        if self.is_processing {
            log::warn!("Evolve called while already processing");
            return;
        }

        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).cloned().expect("Prompt not found");
        let notes = self.prompt_store.read(cx).get_notes(&self.prompt_id).map(|n| n.to_vec()).unwrap_or_default();
        log::info!("Starting evolve for prompt '{}' (id: {:?}) with {} notes", prompt.name, prompt.id, notes.len());

        if notes.is_empty() {
            log::warn!("Evolve called but no notes exist for prompt {:?}", self.prompt_id);
            self.status_message = Some("Add at least one note before evolving".to_string());
            cx.notify();
            self.clear_status_message_after_delay(cx);
            return;
        }

        let model_name = self.selected_model_name();
        log::debug!("Using model: {}", model_name);
        let selected_model = self.selected_model.clone();

        self.is_processing = true;
        self.status_message = Some("Evolving prompt...".to_string());
        cx.notify();

        let task = LlmService::evolve_prompt(&prompt, &notes, selected_model, cx);

        let prompt_store = self.prompt_store.clone();
        let parent_id = self.prompt_id;

        cx.spawn(async move |this, cx| {
            log::debug!("Evolve task started, awaiting LLM response...");
            let result = task.await;
            log::info!("Evolve task completed with result: {}", if result.is_ok() { "Ok" } else { "Err" });

            this.update(cx, |this, cx| {
                this.is_processing = false;
                match result {
                    Ok(evolved_content) => {
                        log::info!("Evolve successful, content length: {} chars", evolved_content.len());
                        this.status_message = Some("Prompt evolved!".to_string());
                        prompt_store.update(cx, |store, cx| {
                            log::debug!("Creating evolved child prompt for parent {:?}", parent_id);
                            store.create_evolved_child(&parent_id, evolved_content, &model_name, cx)
                        }).log_err();
                    }
                    Err(error) => {
                        log::error!("Evolve failed: {}", error);
                        this.status_message = Some(format!("Error: {}", error));
                    }
                }
                cx.notify();
            }).log_err();

            anyhow::Ok(())
        }).detach();
    }

    pub fn discuss(&mut self, cx: &mut Context<Self>) {
        if self.is_processing {
            log::warn!("Discuss called while already processing");
            return;
        }

        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).cloned().expect("Prompt not found");
        log::info!("Starting discuss for prompt '{}' (id: {:?})", prompt.name, prompt.id);

        let model_name = self.selected_model_name();
        log::debug!("Using model: {}", model_name);
        let selected_model = self.selected_model.clone();

        self.is_processing = true;
        self.status_message = Some("Analyzing prompt...".to_string());
        cx.notify();

        let task = LlmService::discuss_prompt(&prompt, selected_model, cx);

        let prompt_id = self.prompt_id;
        let workspace = self.workspace.clone();
        let prompt_store = self.prompt_store.clone();

        cx.spawn(async move |this, cx| {
            log::debug!("Discuss task started, awaiting LLM response...");
            let result = task.await;
            log::info!("Discuss task completed with result: {}", if result.is_ok() { "Ok" } else { "Err" });

            this.update(cx, |this, cx| {
                this.is_processing = false;
                match result {
                    Ok(discussion_text) => {
                        log::info!("Discuss successful, response length: {} chars", discussion_text.len());
                        log::debug!("Discussion response: {:.200}...", discussion_text);

                        match serde_json::from_str::<prompt_studio::DiscussionResult>(&discussion_text) {
                            Ok(discussion_result) => {
                                log::info!("Successfully parsed discussion result with {} suggestions and {} questions",
                                    discussion_result.suggestions.len(), discussion_result.questions.len());
                                this.status_message = Some("Analysis complete!".to_string());
                                workspace.update(cx, |workspace, cx| {
                                    if let Some(panel) = workspace.panel::<prompt_discussion::PromptDiscussionPanel>(cx) {
                                        panel.update(cx, |panel, cx| {
                                            panel.set_discussion_result(discussion_result, prompt_id, prompt_store, cx);
                                        });
                                    } else {
                                        log::warn!("PromptDiscussionPanel not found in workspace");
                                    }
                                }).log_err();
                            }
                            Err(parse_err) => {
                                log::error!("Failed to parse discussion result as JSON: {}", parse_err);
                                log::error!("Raw response: {}", discussion_text);
                                this.status_message = Some("Error: Invalid response format".to_string());
                            }
                        }
                    }
                    Err(error) => {
                        log::error!("Discuss failed: {}", error);
                        this.status_message = Some(format!("Error: {}", error));
                    }
                }
                cx.notify();
            }).log_err();

            anyhow::Ok(())
        }).detach();
    }

    fn clear_status_message_after_delay(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            this.update(cx, |this, cx| {
                this.status_message = None;
                cx.notify();
            }).log_err();
        }).detach();
    }

    fn render_name_section(&mut self, prompt_name: String, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_editing_name {
            h_flex()
                .gap_2()
                .child(
                    div()
                        .w_64()
                        .child(self.name_editor.clone())
                )
        } else {
            h_flex()
                .gap_2()
                .child(
                    div()
                        .id("prompt-name-label")
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.start_name_edit(window, cx);
                        }))
                        .child(Label::new(prompt_name).size(LabelSize::Large))
                )
                .child(
                    IconButton::new("auto-generate-name", IconName::Sparkle)
                        .icon_size(IconSize::Small)
                        .tooltip(Tooltip::text("Auto-generate name from content"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.auto_generate_name(cx);
                        }))
                )
        }
    }
}

impl EventEmitter<workspace::pane::Event> for PromptEditor {}

impl Focusable for PromptEditor {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.editor.read(_cx).focus_handle(_cx)
    }
}

impl Item for PromptEditor {
    type Event = workspace::pane::Event;

    fn tab_content_text(&self, _detail: usize, cx: &App) -> SharedString {
        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).expect("Prompt not found");
        prompt.name.clone().into()
    }

    fn telemetry_event_text(&self) -> Option<&'static str> {
        Some("PromptEditor")
    }

    fn clone_on_split(
        &self,
        _workspace_id: Option<workspace::WorkspaceId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Option<Entity<Self>>> {
        let prompt_id = self.prompt_id;
        let prompt_store = self.prompt_store.clone();
        let workspace = self.workspace.clone();
        gpui::Task::ready(Some(cx.new(|cx| Self::new(workspace, prompt_id, prompt_store, window, cx))))
    }
}

impl Render for PromptEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).cloned().expect("Prompt not found");
        let this = cx.entity().downgrade();

        v_flex()
            .size_full()
            .bg(cx.theme().colors().editor_background)
            .child(
                h_flex()
                    .p_4()
                    .border_b_1()
                    .border_color(cx.theme().colors().border)
                    .justify_between()
                    .child(
                        v_flex()
                            .child(self.render_name_section(prompt.name.clone(), cx))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(Label::new(format!("Origin: {:?}", prompt.origin)).size(LabelSize::XSmall))
                                    .when_some(prompt.model_used.as_ref(), |this, model| {
                                        let short_model = model.split('/').next_back().unwrap_or(model).to_string();
                                        this.child(Label::new(format!("• Model: {}", short_model)).size(LabelSize::XSmall).color(Color::Muted))
                                    })
                            )
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(Label::new("Memory").size(LabelSize::XSmall))
                                    .child(
                                        ui::Checkbox::new("memory-toggle", self.use_memory.into())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle_memory(cx);
                                            }))
                                    )
                            )
                            .child({
                                let this = this.clone();
                                ui::PopoverMenu::new("model-selector")
                                    .trigger(Button::new("model-select", self.selected_model_name()).disabled(self.is_processing))
                                    .menu(move |window, cx| {
                                        let this = this.clone();
                                        let models = this.clone().upgrade().map(|e| e.read(cx).available_models(cx)).unwrap_or_default();
                                        Some(ui::ContextMenu::build(window, cx, move |menu, _window, _cx| {
                                            models.iter().fold(menu, |menu, model| {
                                                let model_clone = model.clone();
                                                let this_weak = this.clone();
                                                menu.entry(model.name().0.to_string(), None, move |_, cx| {
                                                    this_weak.update(cx, |this, cx| {
                                                        this.set_selected_model(model_clone.clone(), cx);
                                                    }).log_err();
                                                })
                                            })
                                        }))
                                    })
                            })
                            .child(
                                IconButton::new("configure-provider", IconName::Settings)
                                    .icon_size(IconSize::Small)
                                    .tooltip(Tooltip::text("Configure API Key"))
                                    .disabled(self.is_processing)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_provider_configuration(window, cx);
                                    }))
                            )
                            .child({
                                ui::PopoverMenu::new("enhance-menu")
                                    .trigger(Button::new("enhance", "Enhance").disabled(self.is_processing))
                                    .menu(move |window, cx| {
                                        let this_for_menu = this.clone();
                                        Some(ui::ContextMenu::build(window, cx, move |menu, _window, _cx| {
                                            let this_1 = this_for_menu.clone();
                                            let this_2 = this_for_menu.clone();
                                            let this_3 = this_for_menu;
                                            menu.entry("Allrounder", None, move |_, cx| {
                                                this_1.update(cx, |this: &mut Self, cx| this.enhance(EnhancementVariant::Allrounder, cx)).log_err();
                                            })
                                            .entry("Destructure & Recompile", None, move |_, cx| {
                                                this_2.update(cx, |this: &mut Self, cx| this.enhance(EnhancementVariant::DestructureRecompile, cx)).log_err();
                                            })
                                            .entry("Creative", None, move |_, cx| {
                                                this_3.update(cx, |this: &mut Self, cx| this.enhance(EnhancementVariant::Creative, cx)).log_err();
                                            })
                                        }))
                                    })
                            })
                            .child(
                                Button::new("evolve", "Evolve")
                                    .disabled(self.is_processing)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.evolve(cx);
                                    }))
                            )
                            .child(
                                Button::new("discuss", "Discuss")
                                    .disabled(self.is_processing)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.discuss(cx);
                                    }))
                            )
                    )
            )
            .child(
                div()
                    .flex_grow()
                    .p_4()
                    .child(self.editor.clone())
            )
            .when(self.is_processing || self.status_message.is_some(), |this| {
                this.child(
                    h_flex()
                        .p_2()
                        .border_t_1()
                        .border_color(cx.theme().colors().border)
                        .child(
                            h_flex()
                                .gap_2()
                                .when(self.is_processing, |this| {
                                    this.child(Label::new("Processing...").size(LabelSize::Small))
                                })
                                .when_some(self.status_message.clone(), |this, msg| {
                                    this.child(Label::new(msg).size(LabelSize::Small).color(Color::Muted))
                                })
                        )
                )
            })
    }
}
