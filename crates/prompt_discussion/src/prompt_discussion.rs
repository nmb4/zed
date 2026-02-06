use anyhow::Result;
use gpui::{
    actions, Action, App, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Render, WeakEntity, Window, Pixels, px, Subscription,
};
use prompt_studio::{PromptId, PromptStore, DiscussionResult, Note, PromptStoreEvent};
use ui::prelude::*;
use workspace::dock::{DockPosition, Panel, PanelEvent};
use workspace::Workspace;
use util::ResultExt;

actions!(prompt_discussion, [ToggleFocus]);

pub fn init(cx: &mut App) {
    cx.observe_new(|workspace: &mut Workspace, _window, _cx| {
        workspace.register_action(|workspace, _: &ToggleFocus, window, cx| {
            workspace.toggle_panel_focus::<PromptDiscussionPanel>(window, cx);
        });
    })
    .detach();
}

pub struct PromptDiscussionPanel {
    _workspace: WeakEntity<Workspace>,
    focus_handle: FocusHandle,
    active_prompt_id: Option<PromptId>,
    prompt_store: Option<Entity<PromptStore>>,
    _store_subscription: Option<Subscription>,
    discussion_result: Option<DiscussionResult>,
    width: Option<Pixels>,
}

impl PromptDiscussionPanel {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            _workspace: workspace,
            focus_handle: cx.focus_handle(),
            active_prompt_id: None,
            prompt_store: None,
            _store_subscription: None,
            discussion_result: None,
            width: None,
        }
    }

    pub async fn load(
        workspace: WeakEntity<Workspace>,
        mut cx: AsyncWindowContext,
    ) -> Result<Entity<Self>> {
        workspace.clone().update_in(&mut cx, |_, _window, cx| {
            cx.new(|cx| Self::new(workspace, cx))
        })
    }

    pub fn set_discussion_result(
        &mut self,
        result: DiscussionResult,
        prompt_id: PromptId,
        store: Entity<PromptStore>,
        cx: &mut Context<Self>
    ) {
        self.discussion_result = Some(result);
        self.active_prompt_id = Some(prompt_id);
        self.prompt_store = Some(store.clone());
        
        self._store_subscription = Some(cx.subscribe(&store, move |_this, _store, event, cx| {
            if let PromptStoreEvent::PromptUpdated(id) = event {
                if *id == prompt_id {
                    cx.notify();
                }
            }
        }));

        cx.notify();
    }

    fn add_suggestion_to_notes(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(result) = &mut self.discussion_result else { return };
        let Some(prompt_id) = self.active_prompt_id else { return };
        let Some(store) = &self.prompt_store else { return };
        
        if let Some(suggestion) = result.suggestions.get_mut(index) {
            if !suggestion.added_to_notes {
                let note = Note::from_suggestion(prompt_id, suggestion.content.clone());
                store.update(cx, |store, cx| {
                    store.add_note(&prompt_id, note, cx).log_err();
                });
                suggestion.added_to_notes = true;
                cx.notify();
            }
        }
    }

    fn add_question_to_notes(&mut self, index: usize, answer: String, cx: &mut Context<Self>) {
        let Some(result) = &mut self.discussion_result else { return };
        let Some(prompt_id) = self.active_prompt_id else { return };
        let Some(store) = &self.prompt_store else { return };
        
        if let Some(question) = result.questions.get_mut(index) {
            if !question.added_to_notes {
                let note = Note::from_answered_question(prompt_id, question.content.clone(), answer);
                store.update(cx, |store, cx| {
                    store.add_note(&prompt_id, note, cx).log_err();
                });
                question.added_to_notes = true;
                cx.notify();
            }
        }
    }
}

impl Panel for PromptDiscussionPanel {
    fn position(&self, _window: &Window, _cx: &App) -> DockPosition {
        DockPosition::Bottom
    }

    fn position_is_valid(&self, position: DockPosition) -> bool {
        matches!(position, DockPosition::Bottom | DockPosition::Right)
    }

    fn set_position(&mut self, _position: DockPosition, _window: &mut Window, _cx: &mut Context<Self>) {
        // TODO: Persist position
    }

    fn size(&self, _window: &Window, _cx: &App) -> Pixels {
        self.width.unwrap_or(px(200.))
    }

    fn set_size(&mut self, size: Option<Pixels>, _window: &mut Window, cx: &mut Context<Self>) {
        self.width = size;
        cx.notify();
    }

    fn icon(&self, _window: &Window, _cx: &App) -> Option<IconName> {
        Some(IconName::Ai)
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some("Prompt Discussion")
    }

    fn toggle_action(&self) -> Box<dyn Action> {
        Box::new(ToggleFocus)
    }

    fn persistent_name() -> &'static str {
        "PromptDiscussionPanel"
    }

    fn panel_key() -> &'static str {
        "PromptDiscussionPanel"
    }

    fn activation_priority(&self) -> u32 {
        12
    }
}

impl EventEmitter<PanelEvent> for PromptDiscussionPanel {}

impl Focusable for PromptDiscussionPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PromptDiscussionPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .track_focus(&self.focus_handle)
            .bg(cx.theme().colors().panel_background)
            .child(
                h_flex()
                    .p_2()
                    .border_b_1()
                    .border_color(cx.theme().colors().border)
                    .child(Label::new("Discussion").size(LabelSize::Small))
            )
            .child(
                if let Some(result) = &self.discussion_result {
                    div()
                        .id("discussion-scroll")
                        .flex_grow()
                        .overflow_y_scroll()
                        .child(
                            v_flex()
                                .child(
                                    v_flex()
                                        .p_2()
                                        .child(Label::new("Suggestions").size(LabelSize::Small).color(Color::Muted))
                                        .children(result.suggestions.iter().enumerate().map(|(i, s)| {
                                            h_flex()
                                                .p_1()
                                                .justify_between()
                                                .child(Label::new(s.content.clone()).size(LabelSize::XSmall))
                                                .child(
                                                    IconButton::new(("add-s", i), IconName::Plus)
                                                        .when(s.added_to_notes, |b| b.disabled(true))
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.add_suggestion_to_notes(i, cx);
                                                        }))
                                                )
                                        }))
                                )
                                .child(
                                    v_flex()
                                        .p_2()
                                        .child(Label::new("Questions").size(LabelSize::Small).color(Color::Muted))
                                        .children(result.questions.iter().enumerate().map(|(i, q)| {
                                            v_flex()
                                                .p_1()
                                                .child(Label::new(q.content.clone()).size(LabelSize::XSmall))
                                                .child(
                                                    h_flex()
                                                        .child(div().child(Label::new("Answer...").size(LabelSize::XSmall))) // TODO: real input
                                                        .child(
                                                            IconButton::new(("add-q", i), IconName::Plus)
                                                                .when(q.added_to_notes, |b| b.disabled(true))
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    this.add_question_to_notes(i, "User answer".to_string(), cx);
                                                                }))
                                                        )
                                                )
                                        }))
                                )
                        )
                } else {
                    div()
                        .id("no-discussion")
                        .p_4()
                        .child(Label::new("No discussion active. Click 'Discuss' in the editor.").size(LabelSize::XSmall).color(Color::Muted))
                }
            )
    }
}
