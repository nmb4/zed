use anyhow::Result;
use gpui::{
    actions, Action, App, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Render, WeakEntity, Window, Pixels, px, AnyElement, MouseDownEvent, Point, Subscription, DismissEvent,
    deferred, anchored, Task,
};
use prompt_studio::{PromptId, PromptStore, Prompt, MemoryService};
use ui::prelude::*;
use ui::{ListItem, Button, IconButton, ContextMenu, Tooltip};
use workspace::dock::{DockPosition, Panel, PanelEvent};
use workspace::Workspace;
use util::ResultExt;
use strum::{EnumIter, IntoEnumIterator, VariantNames};

actions!(prompt_panel, [ToggleFocus, NewPrompt]);

#[derive(EnumIter, VariantNames)]
#[strum(serialize_all = "title_case")]
enum DeleteCancel {
    Delete,
    Cancel,
}

fn prompt<T>(
    msg: &str,
    detail: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> Task<anyhow::Result<T>>
where
    T: IntoEnumIterator + VariantNames + 'static,
{
    let rx = window.prompt(gpui::PromptLevel::Info, msg, detail, T::VARIANTS, cx);
    cx.spawn(async move |_| Ok(T::iter().nth(rx.await?).unwrap()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptPanelView {
    Prompts,
    Settings,
}

pub fn init(cx: &mut App) {
    cx.observe_new(|workspace: &mut Workspace, _window, _cx| {
        workspace.register_action(|workspace, _: &ToggleFocus, window, cx| {
            workspace.toggle_panel_focus::<PromptPanel>(window, cx);
        });

        workspace.register_action(|workspace, _: &NewPrompt, window, cx| {
            if let Some(panel) = workspace.panel::<PromptPanel>(cx) {
                panel.update(cx, |panel, cx| {
                    panel.add_new_prompt(workspace, window, cx);
                    cx.notify();
                });
            }
        });
    })
    .detach();
}

pub struct PromptPanel {
    workspace: WeakEntity<Workspace>,
    prompt_store: Option<Entity<PromptStore>>,
    _memory_service: Option<Entity<MemoryService>>,
    focus_handle: FocusHandle,
    selected_prompt_id: Option<PromptId>,
    width: Option<Pixels>,
    show_archived: bool,
    context_menu: Option<(Entity<ContextMenu>, Point<Pixels>, Subscription)>,
    active_view: PromptPanelView,
    configuration: Option<Entity<agent_ui::AgentConfiguration>>,
}

impl PromptPanel {
    pub fn new(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let weak_workspace = cx.entity().downgrade();
        let project = workspace.project().read(cx);
        
        let vault_paths: Vec<_> = project.visible_worktrees(cx)
            .filter_map(|wt| {
                let wt = wt.read(cx);
                let abs_path = wt.abs_path();
                if prompt_studio::is_vault_directory(&abs_path) {
                    Some(abs_path.to_path_buf())
                } else {
                    None
                }
            })
            .collect();

        let mut prompt_store = None;
        let mut memory_service = None;
        if let Some(path) = vault_paths.first() {
            if let Ok(store) = PromptStore::new(path.clone()) {
                let store_entity = cx.new(|_cx| store);
                store_entity.update(cx, |store, cx| {
                    store.load_all(cx).log_err();
                });
                
                memory_service = Some(MemoryService::init(store_entity.clone(), cx));
                prompt_store = Some(store_entity);
            }
        }

        let panel = cx.new(|cx| {
            let focus_handle = cx.focus_handle();
            cx.on_focus(&focus_handle, window, |this: &mut Self, _window, cx| {
                // Reload prompts when panel is focused to catch external file changes
                if let Some(store) = &this.prompt_store {
                    store.update(cx, |store, cx| {
                        store.load_all(cx).log_err();
                    });
                }
                cx.notify();
            }).detach();

            if let Some(store) = &prompt_store {
                cx.subscribe(store, |_this, _store, _event, cx| {
                    cx.notify();
                }).detach();
            }

            Self {
                workspace: weak_workspace,
                prompt_store,
                _memory_service: memory_service,
                focus_handle,
                selected_prompt_id: None,
                width: None,
                show_archived: false,
                context_menu: None,
                active_view: PromptPanelView::Prompts,
                configuration: None,
            }
        });

        panel
    }

    pub async fn load(
        workspace: WeakEntity<Workspace>,
        mut cx: AsyncWindowContext,
    ) -> Result<Entity<Self>> {
        workspace.update_in(&mut cx, |workspace, window, cx| {
            Self::new(workspace, window, cx)
        })
    }

    fn set_active_view(&mut self, view: PromptPanelView, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_view == view {
            return;
        }

        self.active_view = view;
        if view == PromptPanelView::Settings && self.configuration.is_none() {
            if let Some(workspace) = self.workspace.upgrade() {
                let project = workspace.read(cx).project().clone();
                let fs = workspace.read(cx).app_state().fs.clone();
                let language_registry = workspace.read(cx).app_state().languages.clone();
                let context_server_registry = cx.new(|cx| {
                    agent::ContextServerRegistry::new(project.read(cx).context_server_store(), cx)
                });

                self.configuration = Some(cx.new(|cx| {
                    let agent_server_store = project.read(cx).agent_server_store().clone();
                    let context_server_store = project.read(cx).context_server_store();

                    agent_ui::AgentConfiguration::new(
                        fs,
                        agent_server_store,
                        context_server_store,
                        context_server_registry,
                        language_registry,
                        self.workspace.clone(),
                        window,
                        cx,
                    )
                }));
            }
        }
        cx.notify();
    }

    fn init_vault(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace_handle) = self.workspace.upgrade() else { return };
        let panel_handle = cx.entity().downgrade();

        workspace_handle.update(cx, |workspace, cx| {
            let project = workspace.project().read(cx);
            let Some(worktree) = project.visible_worktrees(cx).next() else { return };
            let worktree = worktree.read(cx);
            let abs_path = worktree.abs_path();
            let root_name = worktree.root_name_str().to_string();
            
            match prompt_studio::init_vault(&abs_path, root_name) {
                Ok(_) => {
                    if let Ok(store) = PromptStore::new(abs_path.to_path_buf()) {
                        let store_entity = cx.new(|_cx| store);
                        store_entity.update(cx, |store, cx| {
                            store.load_all(cx).log_err();
                        });
                        
                        if let Some(panel) = panel_handle.upgrade() {
                            panel.update(cx, |this, cx| {
                                cx.subscribe(&store_entity, |_this, _store, _event, cx| {
                                    cx.notify();
                                }).detach();

                                this.prompt_store = Some(store_entity);
                                cx.notify();
                            });
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Failed to initialize vault: {}", e);
                }
            }
        });
    }

    fn add_new_prompt(&mut self, workspace: &mut Workspace, window: &mut Window, cx: &mut App) {
        let Some(store_entity) = &self.prompt_store else { return };
        let name = "New Prompt".to_string();
        let content = "".to_string();
        
        let prompt_id = store_entity.update(cx, |store, cx| {
            store.create_prompt(name, content, cx)
        }).log_err();

        if let Some(prompt_id) = prompt_id {
            self.selected_prompt_id = Some(prompt_id);
            self.open_prompt(workspace, prompt_id, window, cx);
        }
    }

    fn duplicate_prompt(&mut self, prompt_id: PromptId, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store_entity) = &self.prompt_store else { return };
        let new_id = store_entity.update(cx, |store, cx| {
            store.duplicate_prompt(&prompt_id, cx)
        }).log_err();

        if let Some(new_id) = new_id {
            self.selected_prompt_id = Some(new_id);
            self.open_prompt(workspace, new_id, window, cx);
            cx.notify();
        }
    }

    fn toggle_archive_prompt(&mut self, prompt_id: PromptId, cx: &mut Context<Self>) {
        let Some(store_entity) = &self.prompt_store else { return };
        store_entity.update(cx, |store, cx| {
            store.toggle_archived(&prompt_id, cx).log_err();
        });
        cx.notify();
    }

    fn delete_prompt(&mut self, prompt_id: PromptId, cx: &mut Context<Self>) {
        let Some(store_entity) = &self.prompt_store else { return };
        store_entity.update(cx, |store, cx| {
            // For now, delete prompt and its children
            store.delete_prompt(&prompt_id, true, cx).log_err();
        });
        if self.selected_prompt_id == Some(prompt_id) {
            self.selected_prompt_id = None;
        }
        cx.notify();
    }

    fn deploy_context_menu(&mut self, position: Point<Pixels>, prompt_id: PromptId, is_archived: bool, window: &mut Window, cx: &mut Context<Self>) {
        let workspace_handle = self.workspace.clone();
        
        let context_menu = ContextMenu::build(window, cx, move |menu, _window, _cx| {
            let workspace_handle1 = workspace_handle.clone();
            let workspace_handle2 = workspace_handle.clone();
            let workspace_handle3 = workspace_handle.clone();
            let workspace_handle4 = workspace_handle.clone();

            menu.entry("Duplicate", None, move |window, cx| {
                if let Some(workspace) = workspace_handle1.upgrade() {
                    workspace.update(cx, |workspace, cx| {
                        if let Some(panel) = workspace.panel::<PromptPanel>(cx) {
                            panel.update(cx, |panel, cx| {
                                panel.duplicate_prompt(prompt_id, workspace, window, cx);
                            });
                        }
                    });
                }
            })
            .entry("Rename", None, move |window, cx| {
                if let Some(workspace) = workspace_handle2.upgrade() {
                    workspace.update(cx, |workspace, cx| {
                        if let Some(panel) = workspace.panel::<PromptPanel>(cx) {
                            panel.update(cx, |this, cx| {
                                this.open_prompt(workspace, prompt_id, window, cx);
                                
                                // Find the editor and start renaming
                                let editor = workspace.items(cx).find_map(|item| {
                                    let editor = item.downcast::<prompt_editor::PromptEditor>()?;
                                    if editor.read(cx).prompt_id() == prompt_id {
                                        Some(editor)
                                    } else {
                                        None
                                    }
                                });

                                if let Some(editor) = editor {
                                    editor.update(cx, |editor, cx| {
                                        editor.start_name_edit(window, cx);
                                    });
                                }
                            });
                        }
                    });
                }
            })
            .entry(if is_archived { "Unarchive" } else { "Archive" }, None, move |_window, cx| {
                if let Some(workspace) = workspace_handle3.upgrade() {
                    workspace.update(cx, |workspace, cx| {
                        if let Some(panel) = workspace.panel::<PromptPanel>(cx) {
                            panel.update(cx, |panel, cx| {
                                panel.toggle_archive_prompt(prompt_id, cx);
                            });
                        }
                    });
                }
            })
            .separator()
            .entry("Delete", None, move |window, cx| {
                if let Some(workspace) = workspace_handle4.upgrade() {
                    let task = prompt::<DeleteCancel>(
                        "Delete Prompt?",
                        Some("This will also delete all child prompts. This action cannot be undone."),
                        window,
                        cx,
                    );
                    cx.spawn(async move |cx| {
                        if let Ok(DeleteCancel::Delete) = task.await {
                            let _ = cx.update(|cx| {
                                workspace.update(cx, |workspace, cx| {
                                    if let Some(panel) = workspace.panel::<PromptPanel>(cx) {
                                        panel.update(cx, |panel, cx| {
                                            panel.delete_prompt(prompt_id, cx);
                                        });
                                    }
                                });
                            });
                        }
                    }).detach();
                }
            })
        });

        cx.focus_view(&context_menu, window);
        let subscription = cx.subscribe(&context_menu, |this, _, _: &DismissEvent, cx| {
            this.context_menu.take();
            cx.notify();
        });
        self.context_menu = Some((context_menu, position, subscription));
        cx.notify();
    }

    fn render_prompt(&self, prompt: &Prompt, depth: u32, cx: &mut Context<Self>) -> AnyElement {
        let prompt_id = prompt.id;
        let is_selected = self.selected_prompt_id == Some(prompt_id);
        let is_archived = prompt.archived;

        let children = self.prompt_store.as_ref()
            .map(|s| {
                s.read(cx).get_children(&prompt_id)
                    .into_iter()
                    .filter(|p| p.archived == is_archived) // Only show children with same archived status
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let has_children = !children.is_empty();

        let depth_px = px(depth as f32 * 12.0);

        // Build label with model info if available
        let model_suffix = prompt.model_used.as_ref()
            .map(|model| format!(" • {}", model.split('/').next_back().unwrap_or(model)))
            .unwrap_or_default();

        v_flex()
            .child(
                ListItem::new(ElementId::NamedInteger("prompt".into(), prompt_id.0.as_u128() as u64))
                    .inset(true)
                    .toggle_state(is_selected)
                    .tooltip(Tooltip::text(format!("Created: {}", prompt.created_at.format("%Y-%m-%d %H:%M:%S"))))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().w(depth_px))
                            .child(Icon::new(if has_children { IconName::Folder } else { IconName::File }))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(Label::new(prompt.name.clone()))
                                    .when(!model_suffix.is_empty(), |this| {
                                        this.child(Label::new(model_suffix).size(LabelSize::XSmall).color(Color::Muted))
                                    })
                            )
                    )
                    .on_click(cx.listener(move |this, _event, window, cx| {
                        this.selected_prompt_id = Some(prompt_id);
                        if let Some(workspace_handle) = this.workspace.upgrade() {
                            workspace_handle.update(cx, |workspace, cx| {
                                this.open_prompt(workspace, prompt_id, window, cx);
                            });
                        }
                        cx.notify();
                    }))
                    .on_secondary_mouse_down(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.deploy_context_menu(event.position, prompt_id, is_archived, window, cx);
                    }))
            )
            .children(children.into_iter().map(|child| {
                self.render_prompt(&child, depth + 1, cx)
            }))
            .into_any_element()
    }

    fn open_prompt(&self, workspace: &mut Workspace, prompt_id: PromptId, window: &mut Window, cx: &mut App) {
        if let Some(store_entity) = &self.prompt_store {
            // Validate prompt exists before trying to open
            let prompt_exists = store_entity.read(cx).get_prompt(&prompt_id).is_some();
            if !prompt_exists {
                // Prompt was deleted externally, refresh the store
                store_entity.update(cx, |store, cx| {
                    store.load_all(cx).log_err();
                });
                return;
            }

            // Check if already open
            let mut existing_item = None;
            for item in workspace.items(cx) {
                if let Some(prompt_editor) = item.downcast::<prompt_editor::PromptEditor>() {
                    if prompt_editor.read(cx).prompt_id() == prompt_id {
                        existing_item = Some(item.clone());
                        break;
                    }
                }
            }

            if let Some(item) = existing_item {
                workspace.activate_item(&*item, true, true, window, cx);
                return;
            }

            let prompt_store = store_entity.clone();
            let workspace_handle = self.workspace.clone();
            let editor = cx.new(|cx| {
                prompt_editor::PromptEditor::new(workspace_handle, prompt_id, prompt_store, window, cx)
            });
            workspace.add_item_to_active_pane(Box::new(editor), None, true, window, cx);
        }
    }
}

impl Panel for PromptPanel {
    fn position(&self, _window: &Window, _cx: &App) -> DockPosition {
        DockPosition::Left
    }

    fn position_is_valid(&self, position: DockPosition) -> bool {
        matches!(position, DockPosition::Left | DockPosition::Right)
    }

    fn set_position(&mut self, _position: DockPosition, _window: &mut Window, _cx: &mut Context<Self>) {
        // TODO: Persist position
    }

    fn size(&self, _window: &Window, _cx: &App) -> Pixels {
        self.width.unwrap_or(px(300.))
    }

    fn set_size(&mut self, size: Option<Pixels>, _window: &mut Window, cx: &mut Context<Self>) {
        self.width = size;
        cx.notify();
    }

    fn icon(&self, _window: &Window, _cx: &App) -> Option<IconName> {
        Some(IconName::FileTree)
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some("Prompt Panel")
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleFocus)
    }

    fn persistent_name() -> &'static str {
        "PromptPanel"
    }

    fn panel_key() -> &'static str {
        "PromptPanel"
    }

    fn activation_priority(&self) -> u32 {
        10
    }
}

impl EventEmitter<PanelEvent> for PromptPanel {}

impl Focusable for PromptPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl PromptPanel {
    fn render_prompts(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (root_prompts, archived_prompts) = if let Some(store) = &self.prompt_store {
            let store = store.read(cx);
            let root = store.root_prompts().into_iter()
                .filter(|p| !p.archived)
                .cloned()
                .collect::<Vec<_>>();
            let archived = store.all_prompts()
                .filter(|p| p.archived)
                .cloned()
                .collect::<Vec<_>>();
            (root, archived)
        } else {
            (Vec::new(), Vec::new())
        };
            
        let prompt_store_exists = self.prompt_store.is_some();

        v_flex()
            .id("prompts-container")
            .flex_grow()
            .overflow_scroll()
            .when(prompt_store_exists, |this| {
                this.children(root_prompts.into_iter().map(|prompt| {
                    self.render_prompt(&prompt, 0, cx)
                }))
                .child(
                    v_flex()
                        .mt_4()
                        .child(
                            ListItem::new("archived-header")
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(Icon::new(if self.show_archived { IconName::ChevronDown } else { IconName::ChevronRight }))
                                        .child(Label::new("Archived").size(LabelSize::Small))
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_archived = !this.show_archived;
                                    cx.notify();
                                }))
                        )
                        .when(self.show_archived, |this| {
                            this.children(archived_prompts.into_iter().map(|prompt| {
                                self.render_prompt(&prompt, 0, cx)
                            }))
                        })
                )
            })
            .when(!prompt_store_exists, |this| {
                this.p_4().child(
                    v_flex()
                        .gap_2()
                        .child(Label::new("No vault detected in this project.").size(LabelSize::XSmall))
                        .child(
                            Button::new("init-vault", "Initialize Vault")
                                .on_click(cx.listener(|this, _event, window, cx| {
                                    this.init_vault(window, cx);
                                }))
                        )
                )
            })
    }

    fn render_settings(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(configuration) = &self.configuration {
            configuration.clone().into_any_element()
        } else {
            div().p_4().child(Label::new("Loading settings...")).into_any_element()
        }
    }
}

impl Render for PromptPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .bg(cx.theme().colors().panel_background)
            .child(
                h_flex()
                    .p_2()
                    .gap_1()
                    .border_b_1()
                    .border_color(cx.theme().colors().border)
                    .child(
                        Button::new("prompts-view", "Prompts")
                            .style(if self.active_view == PromptPanelView::Prompts { ButtonStyle::Filled } else { ButtonStyle::Subtle })
                            .label_size(LabelSize::XSmall)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_active_view(PromptPanelView::Prompts, window, cx);
                            }))
                    )
                    .child(
                        Button::new("settings-view", "Settings")
                            .style(if self.active_view == PromptPanelView::Settings { ButtonStyle::Filled } else { ButtonStyle::Subtle })
                            .label_size(LabelSize::XSmall)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_active_view(PromptPanelView::Settings, window, cx);
                            }))
                    )
                    .child(div().flex_grow())
                    .when(self.active_view == PromptPanelView::Prompts, |this| {
                        this.child(
                            IconButton::new("add-prompt", IconName::Plus)
                                .icon_size(IconSize::Small)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(workspace_handle) = this.workspace.upgrade() {
                                        workspace_handle.update(cx, |workspace, cx| {
                                            this.add_new_prompt(workspace, window, cx);
                                        });
                                    }
                                }))
                        )
                    })
            )
            .child(
                match self.active_view {
                    PromptPanelView::Prompts => self.render_prompts(window, cx).into_any_element(),
                    PromptPanelView::Settings => self.render_settings(cx).into_any_element(),
                }
            )
            .children(self.context_menu.as_ref().map(|(menu, position, _)| {
                deferred(
                    anchored()
                        .position(*position)
                        .anchor(gpui::Corner::TopLeft)
                        .child(menu.clone()),
                )
                .with_priority(3)
            }))
    }
}
