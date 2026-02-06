use std::sync::Arc;
use anyhow::Result;
use gpui::{
    actions, Action, App, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Render, WeakEntity, Window, Pixels, px,
};
use prompt_studio::{PromptId, PromptStore, DiscussionResult, Suggestion, Question};
use ui::prelude::*;
use workspace::dock::{DockPosition, Panel, PanelEvent};
use workspace::Workspace;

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
    workspace: WeakEntity<Workspace>,
    focus_handle: FocusHandle,
    active_prompt_id: Option<PromptId>,
    discussion_result: Option<DiscussionResult>,
    width: Option<Pixels>,
}

impl PromptDiscussionPanel {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            workspace,
            focus_handle: cx.focus_handle(),
            active_prompt_id: None,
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

    pub fn set_discussion_result(&mut self, result: DiscussionResult, prompt_id: PromptId, cx: &mut Context<Self>) {
        self.discussion_result = Some(result);
        self.active_prompt_id = Some(prompt_id);
        cx.notify();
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
        1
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
                    v_flex()
                        .flex_grow()
                        .overflow_y_hidden() // TODO: scroll
                        .child(
                            v_flex()
                                .p_2()
                                .child(Label::new("Suggestions").size(LabelSize::Small).color(Color::Muted))
                                .children(result.suggestions.iter().map(|s| {
                                    h_flex()
                                        .p_1()
                                        .child(Label::new(s.content.clone()).size(LabelSize::XSmall))
                                        .child(IconButton::new("add-s-to-notes", IconName::Plus))
                                }))
                        )
                        .child(
                            v_flex()
                                .p_2()
                                .child(Label::new("Questions").size(LabelSize::Small).color(Color::Muted))
                                .children(result.questions.iter().map(|q| {
                                    v_flex()
                                        .p_1()
                                        .child(Label::new(q.content.clone()).size(LabelSize::XSmall))
                                        .child(div().child(Label::new("Answer input...").size(LabelSize::XSmall))) // TODO: input
                                        .child(IconButton::new("add-q-to-notes", IconName::Plus))
                                }))
                        )
                } else {
                    div()
                        .p_4()
                        .child(Label::new("No discussion active. Click 'Discuss' in the editor.").size(LabelSize::XSmall).color(Color::Muted))
                }
            )
    }
}
