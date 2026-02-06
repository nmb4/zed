use anyhow::Result;
use gpui::{
    actions, Action, App, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Render, WeakEntity, Window, Pixels, px, Subscription,
};
use prompt_studio::{PromptId, PromptStore, PromptStoreEvent, Note};
use ui::prelude::*;
use workspace::dock::{DockPosition, Panel, PanelEvent};
use workspace::Workspace;
use editor::Editor;
use language::Buffer;
use util::ResultExt;

actions!(prompt_notes, [ToggleFocus]);

pub fn init(cx: &mut App) {
    cx.observe_new(|workspace: &mut Workspace, _window, _cx| {
        workspace.register_action(|workspace, _: &ToggleFocus, window, cx| {
            workspace.toggle_panel_focus::<PromptNotesPanel>(window, cx);
        });
    })
    .detach();
}

pub struct PromptNotesPanel {
    workspace: WeakEntity<Workspace>,
    focus_handle: FocusHandle,
    active_prompt_id: Option<PromptId>,
    prompt_store: Option<Entity<PromptStore>>,
    _store_subscription: Option<Subscription>,
    note_editor: Entity<Editor>,
    width: Option<Pixels>,
}

impl PromptNotesPanel {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&workspace.upgrade().unwrap(), |this, _workspace, event, cx| {
            if let workspace::Event::ActiveItemChanged = event {
                this.sync_with_active_item(cx);
            }
        })
        .detach();

        let note_buffer = cx.new(|cx| Buffer::local("", cx));
        let note_editor = cx.new(|cx| Editor::for_buffer(note_buffer, None, window, cx));

        Self {
            workspace,
            focus_handle: cx.focus_handle(),
            active_prompt_id: None,
            prompt_store: None,
            _store_subscription: None,
            note_editor,
            width: None,
        }
    }

    pub async fn load(
        workspace: WeakEntity<Workspace>,
        mut cx: AsyncWindowContext,
    ) -> Result<Entity<Self>> {
        workspace.clone().update_in(&mut cx, |_, window, cx| {
            cx.new(|cx| Self::new(workspace, window, cx))
        })
    }

    fn sync_with_active_item(&mut self, cx: &mut Context<Self>) {
        if let Some(workspace) = self.workspace.upgrade() {
            let workspace = workspace.read(cx);
            if let Some(item) = workspace.active_item(cx) {
                if let Some(prompt_editor) = item.downcast::<prompt_editor::PromptEditor>() {
                    let prompt_editor = prompt_editor.read(cx);
                    let prompt_id = prompt_editor.prompt_id();
                    let prompt_store = prompt_editor.prompt_store().clone();
                    
                    if self.active_prompt_id != Some(prompt_id) {
                        self.active_prompt_id = Some(prompt_id);
                        self.prompt_store = Some(prompt_store.clone());
                        
                        self._store_subscription = Some(cx.subscribe(&prompt_store, move |_this, _store, event, cx| {
                            if let PromptStoreEvent::PromptUpdated(id) = event {
                                if *id == prompt_id {
                                    cx.notify();
                                }
                            }
                        }));

                        cx.notify();
                    }
                    return;
                }
            }
        }
        
        self.active_prompt_id = None;
        self.prompt_store = None;
        self._store_subscription = None;
        cx.notify();
    }

    fn add_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.note_editor.read(cx).text(cx);
        if content.is_empty() {
            return;
        }

        if let Some(prompt_id) = self.active_prompt_id {
            if let Some(store) = &self.prompt_store {
                let note = Note::new(prompt_id, content);
                store.update(cx, |store, cx| {
                    store.add_note(&prompt_id, note, cx).log_err();
                });
                
                self.note_editor.update(cx, |editor, cx| {
                    editor.set_text("", window, cx);
                });
            }
        }
    }
}

impl Panel for PromptNotesPanel {
    fn position(&self, _window: &Window, _cx: &App) -> DockPosition {
        DockPosition::Right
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
        Some(IconName::Chat)
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some("Notes / Evolve")
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleFocus)
    }

    fn persistent_name() -> &'static str {
        "PromptNotesPanel"
    }

    fn panel_key() -> &'static str {
        "PromptNotesPanel"
    }

    fn activation_priority(&self) -> u32 {
        11
    }
}

impl EventEmitter<PanelEvent> for PromptNotesPanel {}

impl Focusable for PromptNotesPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.note_editor.read(_cx).focus_handle(_cx)
    }
}

impl Render for PromptNotesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notes = self.active_prompt_id
            .zip(self.prompt_store.as_ref())
            .and_then(|(id, store)| store.read(cx).get_notes(&id))
            .unwrap_or(&[]);

        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .bg(cx.theme().colors().panel_background)
            .child(
                h_flex()
                    .p_2()
                    .border_b_1()
                    .border_color(cx.theme().colors().border)
                    .child(Label::new("Notes").size(LabelSize::Small))
            )
            .child(
                div()
                    .id("notes-list")
                    .flex_grow()
                    .overflow_y_scroll()
                    .children(notes.iter().map(|note| {
                        v_flex()
                            .p_2()
                            .border_b_1()
                            .border_color(cx.theme().colors().border)
                            .child(Label::new(note.content.clone()).size(LabelSize::XSmall))
                            .child(
                                h_flex()
                                    .justify_between()
                                    .child(Label::new(format!("{:?}", note.note_type)).size(LabelSize::XSmall).color(Color::Muted))
                            )
                    }))
                    .when(notes.is_empty(), |this| {
                        this.child(
                            div()
                                .p_4()
                                .child(Label::new("No notes for this prompt.").size(LabelSize::XSmall).color(Color::Muted))
                        )
                    })
            )
            .child(
                v_flex()
                    .p_2()
                    .border_t_1()
                    .border_color(cx.theme().colors().border)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(div().flex_grow().child(self.note_editor.clone()))
                            .child(
                                IconButton::new("add-note", IconName::Plus)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.add_note(window, cx);
                                    }))
                            )
                    )
                    .child(
                        Button::new("evolve-with-notes", "Evolve with Notes")
                            .full_width()
                            .style(ButtonStyle::Filled)
                            .when(notes.is_empty(), |b| b.disabled(true))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(workspace) = this.workspace.upgrade() {
                                    workspace.update(cx, |workspace, cx| {
                                        if let Some(item) = workspace.active_item(cx) {
                                            if let Some(prompt_editor) = item.downcast::<prompt_editor::PromptEditor>() {
                                                prompt_editor.update(cx, |editor, cx| {
                                                    editor.evolve(cx);
                                                });
                                            }
                                        }
                                    });
                                }
                            }))
                    )
            )
    }
}
