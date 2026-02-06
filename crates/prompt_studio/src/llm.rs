use anyhow::{Result, anyhow};
use gpui::{App, Task};
use language_model::{LanguageModelRegistry, LanguageModelRequest, MessageContent, Role, LanguageModelRequestMessage};
use crate::{Prompt, EnhancementVariant, ENHANCE_ALLROUNDER_SYSTEM_PROMPT, ENHANCE_DESTRUCTURE_SYSTEM_PROMPT, ENHANCE_CREATIVE_SYSTEM_PROMPT, EVOLVE_SYSTEM_PROMPT, DISCUSS_SYSTEM_PROMPT, MEMORY_EXTRACTION_SYSTEM_PROMPT, GENERATE_NAME_SYSTEM_PROMPT};
use futures::StreamExt;

pub struct LlmService;

impl LlmService {
    pub fn enhance_prompt(
        prompt: &Prompt,
        variant: EnhancementVariant,
        cx: &mut App,
    ) -> Task<Result<String>> {
        let system_prompt = match variant {
            EnhancementVariant::Allrounder => ENHANCE_ALLROUNDER_SYSTEM_PROMPT,
            EnhancementVariant::DestructureRecompile => ENHANCE_DESTRUCTURE_SYSTEM_PROMPT,
            EnhancementVariant::Creative => ENHANCE_CREATIVE_SYSTEM_PROMPT,
        };

        Self::perform_request(system_prompt, &prompt.content, cx)
    }

    pub fn evolve_prompt(
        prompt: &Prompt,
        notes: &[crate::Note],
        cx: &mut App,
    ) -> Task<Result<String>> {
        let mut user_content = format!("BASE PROMPT:\n{}\n\nNOTES:\n", prompt.content);
        for note in notes {
            user_content.push_str(&format!("- {}\n", note.content));
        }

        Self::perform_request(EVOLVE_SYSTEM_PROMPT, &user_content, cx)
    }

    pub fn discuss_prompt(
        prompt: &Prompt,
        cx: &mut App,
    ) -> Task<Result<String>> {
        Self::perform_request(DISCUSS_SYSTEM_PROMPT, &prompt.content, cx)
    }

    pub fn extract_memories(
        prompt: &Prompt,
        cx: &mut App,
    ) -> Task<Result<String>> {
        Self::perform_request(MEMORY_EXTRACTION_SYSTEM_PROMPT, &prompt.content, cx)
    }

    pub fn generate_prompt_name(
        prompt: &Prompt,
        cx: &mut App,
    ) -> Task<Result<String>> {
        Self::perform_request(GENERATE_NAME_SYSTEM_PROMPT, &prompt.content, cx)
    }

    fn perform_request(
        system_prompt: &str,
        user_prompt: &str,
        cx: &mut App,
    ) -> Task<Result<String>> {
        let registry = LanguageModelRegistry::global(cx);
        let system_prompt = system_prompt.to_string();
        let user_prompt = user_prompt.to_string();
        
        cx.spawn(async move |cx| {
            let model = registry.read_with(cx, |registry, _| {
                registry.default_model()
            }).ok_or_else(|| anyhow!("No default model configured"))?;

            let request = LanguageModelRequest {
                messages: vec![
                    LanguageModelRequestMessage {
                        role: Role::System,
                        content: vec![MessageContent::Text(system_prompt)],
                        cache: false,
                        reasoning_details: None,
                    },
                    LanguageModelRequestMessage {
                        role: Role::User,
                        content: vec![MessageContent::Text(user_prompt)],
                        cache: false,
                        reasoning_details: None,
                    },
                ],
                ..Default::default()
            };

            let mut response = model.model.stream_completion(request, cx).await?;
            let mut full_text = String::new();
            while let Some(event) = response.next().await {
                match event? {
                    language_model::LanguageModelCompletionEvent::Text(text) => {
                        full_text.push_str(&text);
                    }
                    _ => {}
                }
            }

            Ok(full_text)
        })
    }
}
