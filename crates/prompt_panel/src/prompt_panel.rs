use anyhow::Result;
use gpui::{
    actions, Action, App, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Render, WeakEntity, Window, Pixels, px, AnyElement,
};
use prompt_studio::{PromptId, PromptStore, Prompt, MemoryService};
use ui::prelude::*;
use ui::{ListItem, Button, IconButton};
use workspace::dock::{DockPosition, Panel, PanelEvent};
use workspace::Workspace;
use util::ResultExt;

actions!(prompt_panel, [ToggleFocus, NewPrompt]);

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

        let prompt_store_clone = prompt_store.clone();
        let panel = cx.new(|cx| {
            let focus_handle = cx.focus_handle();
            cx.on_focus(&focus_handle, window, |_this, _window, cx| {
                cx.notify();
            }).detach();

            if let Some(store) = &prompt_store_clone {
                cx.subscribe(store, |_this, _store, _event, cx| {
                    cx.notify();
                }).detach();
            }

            Self {
                workspace: weak_workspace,
                prompt_store: prompt_store_clone,
                _memory_service: memory_service,
                focus_handle,
                selected_prompt_id: None,
                width: None,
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

    fn init_vault(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace_handle) = self.workspace.upgrade() else { return };
        let panel_handle = cx.entity().clone();
        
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
                        
                        panel_handle.update(cx, |this, cx| {
                            cx.subscribe(&store_entity, |_this, _store, _event, cx| {
                                cx.notify();
                            }).detach();
                            
                            this.prompt_store = Some(store_entity);
                            cx.notify();
                        });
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

    fn render_prompt(&self, prompt: &Prompt, depth: u32, cx: &mut Context<Self>) -> AnyElement {
        let prompt_id = prompt.id;
        let is_selected = self.selected_prompt_id == Some(prompt_id);
        
        let children = self.prompt_store.as_ref()
            .map(|s| s.read(cx).get_children(&prompt_id).into_iter().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
            
        let has_children = !children.is_empty();

        let depth_px = px(depth as f32 * 12.0);

        v_flex()
            .child(
                ListItem::new(ElementId::NamedInteger("prompt".into(), prompt_id.0.as_u128() as u64))
                    .inset(true)
                    .toggle_state(is_selected)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().w(depth_px))
                            .child(Icon::new(if has_children { IconName::Folder } else { IconName::File }))
                            .child(Label::new(prompt.name.clone()))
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
            )
            .children(children.into_iter().map(|child| {
                self.render_prompt(&child, depth + 1, cx)
            }))
            .into_any_element()
    }

    fn open_prompt(&self, workspace: &mut Workspace, prompt_id: PromptId, window: &mut Window, cx: &mut App) {
        if let Some(store_entity) = &self.prompt_store {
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

impl Render for PromptPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root_prompts = self.prompt_store.as_ref()
            .map(|s| s.read(cx).root_prompts().into_iter().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
            
        let prompt_store_exists = self.prompt_store.is_some();

        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .bg(cx.theme().colors().panel_background)
            .child(
                h_flex()
                    .p_2()
                    .justify_between()
                    .child(Label::new("Prompts").size(LabelSize::Small))
                    .child(
                        IconButton::new("add-prompt", IconName::Plus)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(workspace_handle) = this.workspace.upgrade() {
                                    workspace_handle.update(cx, |workspace, cx| {
                                        this.add_new_prompt(workspace, window, cx);
                                    });
                                }
                            }))
                    )
            )
            .child(
                div()
                    .flex_grow()
                    .when(prompt_store_exists, |this| {
                        this.children(root_prompts.into_iter().map(|prompt| {
                            self.render_prompt(&prompt, 0, cx)
                        }))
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
            )
    }
}
