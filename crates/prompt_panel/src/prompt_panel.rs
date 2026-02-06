use std::sync::Arc;
use anyhow::Result;
use gpui::{
    actions, Action, App, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Render, WeakEntity, Window, Pixels, px, AnyElement,
};
use prompt_studio::{PromptId, PromptStore, Prompt};
use ui::prelude::*;
use ui::{ListItem, Button, IconButton};
use workspace::dock::{DockPosition, Panel, PanelEvent};
use workspace::Workspace;

actions!(prompt_panel, [ToggleFocus]);

pub fn init(cx: &mut App) {
    cx.observe_new(|workspace: &mut Workspace, _window, _cx| {
        workspace.register_action(|workspace, _: &ToggleFocus, window, cx| {
            workspace.toggle_panel_focus::<PromptPanel>(window, cx);
        });
    })
    .detach();
}

pub struct PromptPanel {
    workspace: WeakEntity<Workspace>,
    prompt_store: Option<Arc<PromptStore>>,
    focus_handle: FocusHandle,
    selected_prompt_id: Option<PromptId>,
    width: Option<Pixels>,
}

impl PromptPanel {
    pub fn new(
        workspace: &mut Workspace,
        _window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Entity<Self> {
        let weak_workspace = cx.entity().downgrade();
        let project = workspace.project().read(cx);
        
        // Try to find a vault in the worktrees
        let mut prompt_store = None;
        for worktree in project.visible_worktrees(cx) {
            let worktree = worktree.read(cx);
            let abs_path = worktree.abs_path();
            if prompt_studio::is_vault_directory(&abs_path) {
                if let Ok(mut store) = PromptStore::new(abs_path.to_path_buf()) {
                    if store.load_all().is_ok() {
                        prompt_store = Some(Arc::new(store));
                        break;
                    }
                }
            }
        }

        cx.new(|cx| {
            Self {
                workspace: weak_workspace,
                prompt_store,
                focus_handle: cx.focus_handle(),
                selected_prompt_id: None,
                width: None,
            }
        })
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
        let Some(workspace) = self.workspace.upgrade() else { return };
        let project = workspace.read(cx).project().read(cx);
        let Some(worktree) = project.visible_worktrees(cx).next() else { return };
        let worktree = worktree.read(cx);
        let abs_path = worktree.abs_path();
        
        match prompt_studio::init_vault(&abs_path, worktree.root_name_str()) {
            Ok(_) => {
                if let Ok(mut store) = PromptStore::new(abs_path.to_path_buf()) {
                    if store.load_all().is_ok() {
                        self.prompt_store = Some(Arc::new(store));
                        cx.notify();
                    }
                }
            }
            Err(e) => {
                eprintln!("Failed to initialize vault: {}", e);
            }
        }
    }

    fn render_prompt(&self, prompt: &Prompt, depth: u32, cx: &mut Context<Self>) -> AnyElement {
        let prompt_id = prompt.id;
        let is_selected = self.selected_prompt_id == Some(prompt_id);
        
        let children = self.prompt_store.as_ref()
            .map(|s| s.get_children(&prompt_id))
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
                        if let Some(workspace) = this.workspace.upgrade() {
                            let prompt_store = this.prompt_store.clone().unwrap();
                            workspace.update(cx, |workspace, cx| {
                                let editor = cx.new(|cx| {
                                    prompt_editor::PromptEditor::new(prompt_id, prompt_store, window, cx)
                                });
                                workspace.add_item_to_active_pane(Box::new(editor), None, true, window, cx);
                            });
                        }
                        cx.notify();
                    }))
            )
            .children(children.into_iter().map(|child| {
                self.render_prompt(child, depth + 1, cx)
            }))
            .into_any_element()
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
        1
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
        let prompt_store = self.prompt_store.clone();
        
        v_flex()
            .size_full()
            .bg(cx.theme().colors().panel_background)
            .child(
                h_flex()
                    .p_2()
                    .justify_between()
                    .child(Label::new("Prompts").size(LabelSize::Small))
                    .child(
                        IconButton::new("add-prompt", IconName::Plus)
                            .on_click(|_, _, _| {
                                // TODO: Add prompt
                            })
                    )
            )
            .child(
                div()
                    .flex_grow()
                    .when_some(prompt_store, |this, store| {
                        let root_prompts = store.root_prompts();
                        this.children(root_prompts.into_iter().map(|prompt| {
                            self.render_prompt(prompt, 0, cx)
                        }))
                    })
                    .when(self.prompt_store.is_none(), |this| {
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
