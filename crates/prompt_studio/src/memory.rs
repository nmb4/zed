use gpui::{Entity, Subscription, App, Context, EventEmitter, AppContext};
use crate::{PromptStore, PromptStoreEvent, LlmService, PromptId};
use util::ResultExt;

pub struct MemoryService {
    _subscription: Subscription,
}

impl EventEmitter<()> for MemoryService {}

impl MemoryService {
    pub fn init(prompt_store: Entity<PromptStore>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let _subscription = cx.subscribe(&prompt_store, |this: &mut Self, store, event, cx| {
                match event {
                    PromptStoreEvent::PromptCreated(id) | PromptStoreEvent::PromptUpdated(id) => {
                        this.on_prompt_changed(*id, store, cx);
                    }
                    _ => {}
                }
            });

            Self {
                _subscription,
            }
        })
    }

    fn on_prompt_changed(&mut self, id: PromptId, store: Entity<PromptStore>, cx: &mut Context<Self>) {
        let prompt = store.read(cx).get_prompt(&id).cloned();
        if let Some(prompt) = prompt {
            let task = LlmService::extract_memories(&prompt, None, cx);
            cx.spawn(async move |_this, _cx| {
                let result = task.await.log_err();
                if let Some(result) = result {
                    // TODO: Parse JSON and write to Memory MCP
                    println!("Extracted memories: {}", result);
                }
                anyhow::Ok(())
            }).detach();
        }
    }
}
