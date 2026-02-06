use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, Render, Window,
    SharedString, WeakEntity, Task, ClickEvent, Styled, InteractiveElement,
};
use prompt_studio::{PromptId, PromptStore, LlmService, EnhancementVariant, PromptStoreEvent};
use ui::prelude::*;
use ui::Tooltip;
use workspace::{Item, Workspace};
use editor::{Editor, EditorEvent};
use language::{Buffer, BufferEvent};
use util::ResultExt;
use std::time::Duration;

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
        
        let task = LlmService::generate_prompt_name(&prompt, cx);
        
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

    pub fn enhance(&mut self, variant: EnhancementVariant, cx: &mut App) {
        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).cloned().expect("Prompt not found");
        let task = LlmService::enhance_prompt(&prompt, variant, cx);
        
        let prompt_store = self.prompt_store.clone();
        let parent_id = self.prompt_id;
        
        cx.spawn(async move |cx| {
            let result = task.await?;
            prompt_store.update(cx, |store, cx| {
                store.create_enhanced_child(&parent_id, result, variant, "default-model", cx)
            }).log_err();
            anyhow::Ok(())
        }).detach_and_log_err(cx);
    }

    pub fn evolve(&mut self, cx: &mut App) {
        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).cloned().expect("Prompt not found");
        let notes = self.prompt_store.read(cx).get_notes(&self.prompt_id).map(|n| n.to_vec()).unwrap_or_default();
        
        if notes.is_empty() {
            return;
        }
        
        let task = LlmService::evolve_prompt(&prompt, &notes, cx);
        
        let prompt_store = self.prompt_store.clone();
        let parent_id = self.prompt_id;
        
        cx.spawn(async move |cx| {
            let result = task.await?;
            prompt_store.update(cx, |store, cx| {
                store.create_evolved_child(&parent_id, result, "default-model", cx)
            }).log_err();
            anyhow::Ok(())
        }).detach_and_log_err(cx);
    }

    pub fn discuss(&mut self, cx: &mut App) {
        let prompt = self.prompt_store.read(cx).get_prompt(&self.prompt_id).cloned().expect("Prompt not found");
        let task = LlmService::discuss_prompt(&prompt, cx);
        
        let prompt_id = self.prompt_id;
        let workspace = self.workspace.clone();
        let prompt_store = self.prompt_store.clone();
        
        cx.spawn(async move |cx| {
            let result = task.await?;
            if let Ok(discussion_result) = serde_json::from_str::<prompt_studio::DiscussionResult>(&result) {
                workspace.update(cx, |workspace, cx| {
                    if let Some(panel) = workspace.panel::<prompt_discussion::PromptDiscussionPanel>(cx) {
                        panel.update(cx, |panel, cx| {
                            panel.set_discussion_result(discussion_result, prompt_id, prompt_store, cx);
                        });
                    }
                }).log_err();
            }
            anyhow::Ok(())
        }).detach_and_log_err(cx);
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
                            .child(Label::new(format!("Origin: {:?}", prompt.origin)).size(LabelSize::XSmall))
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
                            .child(
                                ui::PopoverMenu::new("enhance-menu")
                                    .trigger(Button::new("enhance", "Enhance"))
                                    .menu(move |window, cx| {
                                        let this = this.clone();
                                        Some(ui::ContextMenu::build(window, cx, move |menu, _window, _cx| {
                                            let this_1 = this.clone();
                                            let this_2 = this.clone();
                                            let this_3 = this.clone();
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
                            )
                            .child(
                                Button::new("evolve", "Evolve")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.evolve(cx);
                                    }))
                            )
                            .child(
                                Button::new("discuss", "Discuss")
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
    }
}
