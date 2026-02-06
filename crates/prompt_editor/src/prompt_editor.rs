use std::sync::Arc;
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, Render, Window,
    SharedString,
};
use prompt_studio::{PromptId, PromptStore};
use ui::prelude::*;
use workspace::Item;
use editor::Editor;
use language::Buffer;

pub struct PromptEditor {
    prompt_id: PromptId,
    prompt_store: Arc<PromptStore>,
    editor: Entity<Editor>,
}

impl PromptEditor {
    pub fn new(
        prompt_id: PromptId,
        prompt_store: Arc<PromptStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let prompt = prompt_store.get_prompt(&prompt_id).cloned().expect("Prompt not found");
        
        let buffer = cx.new(|cx| {
            Buffer::local(prompt.content, cx)
        });

        let editor = cx.new(|cx| {
            Editor::for_buffer(buffer, None, window, cx)
        });

        Self {
            prompt_id,
            prompt_store,
            editor,
        }
    }

    pub fn prompt_id(&self) -> PromptId {
        self.prompt_id
    }

    pub fn prompt_store(&self) -> &Arc<PromptStore> {
        &self.prompt_store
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

    fn tab_content_text(&self, _detail: usize, _cx: &App) -> SharedString {
        let prompt = self.prompt_store.get_prompt(&self.prompt_id).expect("Prompt not found");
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
        gpui::Task::ready(Some(cx.new(|cx| Self::new(prompt_id, prompt_store, window, cx))))
    }
}

impl Render for PromptEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prompt = self.prompt_store.get_prompt(&self.prompt_id).cloned().expect("Prompt not found");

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
                            .child(Label::new(prompt.name.clone()).size(LabelSize::Large))
                            .child(Label::new(format!("Origin: {:?}", prompt.origin)).size(LabelSize::XSmall))
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("enhance", "Enhance"))
                            .child(Button::new("evolve", "Evolve"))
                            .child(Button::new("discuss", "Discuss"))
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
