use anyhow::{Result, anyhow};
use gpui::{App, Task};
use language_model::{LanguageModel, LanguageModelRegistry, LanguageModelRequest, MessageContent, Role, LanguageModelRequestMessage, LanguageModelCompletionEvent};
use crate::{Prompt, EnhancementVariant, ENHANCE_ALLROUNDER_SYSTEM_PROMPT, ENHANCE_DESTRUCTURE_SYSTEM_PROMPT, ENHANCE_CREATIVE_SYSTEM_PROMPT, EVOLVE_SYSTEM_PROMPT, DISCUSS_SYSTEM_PROMPT, MEMORY_EXTRACTION_SYSTEM_PROMPT, GENERATE_NAME_SYSTEM_PROMPT};
use futures::StreamExt;
use std::sync::Arc;

/// Logs a preview of the system prompt (first 100 chars) for debugging
fn log_system_prompt_preview(system_prompt: &str, operation: &str) {
    let preview: String = system_prompt.chars().take(100).collect();
    log::debug!("{} system prompt preview: {}...", operation, preview);
}

pub struct LlmService;

/// Callback type for streaming text chunks
pub type StreamingCallback = Box<dyn FnMut(String) + Send + Sync>;

impl LlmService {
    pub fn enhance_prompt(
        prompt: &Prompt,
        variant: EnhancementVariant,
        model: Option<Arc<dyn LanguageModel>>,
        cx: &mut App,
    ) -> Task<Result<String>> {
        log::info!("LlmService::enhance_prompt called for prompt '{}' with variant {:?}", prompt.name, variant);
        let system_prompt = match variant {
            EnhancementVariant::Allrounder => ENHANCE_ALLROUNDER_SYSTEM_PROMPT,
            EnhancementVariant::DestructureRecompile => ENHANCE_DESTRUCTURE_SYSTEM_PROMPT,
            EnhancementVariant::Creative => ENHANCE_CREATIVE_SYSTEM_PROMPT,
        };
        log_system_prompt_preview(system_prompt, "Enhance");
        log::debug!("User prompt content length: {} chars", prompt.content.len());

        Self::perform_request_with_model(system_prompt, &prompt.content, model, cx)
    }

    /// Enhance a prompt with streaming output
    /// The callback is called with each text chunk as it arrives
    pub fn enhance_prompt_streaming<F>(
        prompt: &Prompt,
        variant: EnhancementVariant,
        model: Option<Arc<dyn LanguageModel>>,
        cx: &mut App,
        on_chunk: F,
    ) -> Task<Result<String>>
    where
        F: FnMut(String) + Send + Sync + 'static,
    {
        let system_prompt = match variant {
            EnhancementVariant::Allrounder => ENHANCE_ALLROUNDER_SYSTEM_PROMPT,
            EnhancementVariant::DestructureRecompile => ENHANCE_DESTRUCTURE_SYSTEM_PROMPT,
            EnhancementVariant::Creative => ENHANCE_CREATIVE_SYSTEM_PROMPT,
        };

        Self::perform_request_streaming(system_prompt, &prompt.content, model, cx, on_chunk)
    }

    pub fn evolve_prompt(
        prompt: &Prompt,
        notes: &[crate::Note],
        model: Option<Arc<dyn LanguageModel>>,
        cx: &mut App,
    ) -> Task<Result<String>> {
        log::info!("LlmService::evolve_prompt called for prompt '{}' with {} notes", prompt.name, notes.len());
        let mut user_content = format!("BASE PROMPT:\n{}\n\nNOTES:\n", prompt.content);
        for note in notes {
            user_content.push_str(&format!("- {}\n", note.content));
        }
        log_system_prompt_preview(EVOLVE_SYSTEM_PROMPT, "Evolve");
        log::debug!("Evolve user content length: {} chars ({} chars base + {} notes)",
            user_content.len(), prompt.content.len(), notes.len());

        Self::perform_request_with_model(EVOLVE_SYSTEM_PROMPT, &user_content, model, cx)
    }

    pub fn discuss_prompt(
        prompt: &Prompt,
        model: Option<Arc<dyn LanguageModel>>,
        cx: &mut App,
    ) -> Task<Result<String>> {
        log::info!("LlmService::discuss_prompt called for prompt '{}'", prompt.name);
        log_system_prompt_preview(DISCUSS_SYSTEM_PROMPT, "Discuss");
        log::debug!("Discuss prompt content length: {} chars", prompt.content.len());

        Self::perform_request_with_model(DISCUSS_SYSTEM_PROMPT, &prompt.content, model, cx)
    }

    pub fn extract_memories(
        prompt: &Prompt,
        model: Option<Arc<dyn LanguageModel>>,
        cx: &mut App,
    ) -> Task<Result<String>> {
        Self::perform_request_with_model(MEMORY_EXTRACTION_SYSTEM_PROMPT, &prompt.content, model, cx)
    }

    pub fn generate_prompt_name(
        prompt: &Prompt,
        model: Option<Arc<dyn LanguageModel>>,
        cx: &mut App,
    ) -> Task<Result<String>> {
        Self::perform_request_with_model(GENERATE_NAME_SYSTEM_PROMPT, &prompt.content, model, cx)
    }

    fn perform_request_with_model(
        system_prompt: &str,
        user_prompt: &str,
        model: Option<Arc<dyn LanguageModel>>,
        cx: &mut App,
    ) -> Task<Result<String>> {
        let registry = LanguageModelRegistry::global(cx);
        let system_prompt = system_prompt.to_string();
        let user_prompt = user_prompt.to_string();

        cx.spawn(async move |cx| {
            let model = match model {
                Some(m) => {
                    log::info!("Using explicitly selected model: {} (provider: {})", m.name().0, m.provider_id().0);
                    m
                }
                None => {
                    log::info!("No model selected, using default model from registry");
                    registry.read_with(cx, |registry, _| {
                        registry.default_model().map(|c| c.model)
                    }).ok_or_else(|| anyhow!("No default model configured"))?
                }
            };

            log::debug!("Building LLM request with {} chars system prompt, {} chars user prompt",
                system_prompt.len(), user_prompt.len());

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

            log::info!("Sending request to LLM API (model: {})", model.name().0);
            let start_time = std::time::Instant::now();

            let mut response = model.stream_completion(request, cx).await?;
            let mut full_text = String::new();
            let mut chunk_count = 0;
            while let Some(event) = response.next().await {
                match event? {
                    LanguageModelCompletionEvent::Text(text) => {
                        full_text.push_str(&text);
                        chunk_count += 1;
                    }
                    LanguageModelCompletionEvent::Stop(reason) => {
                        log::debug!("LLM response stopped: {:?}", reason);
                    }
                    _ => {}
                }
            }

            let duration = start_time.elapsed();
            log::info!("LLM response complete: received {} chunks, {} chars total in {:.2}s",
                chunk_count, full_text.len(), duration.as_secs_f64());

            Ok(full_text)
        })
    }

    fn perform_request_streaming<F>(
        system_prompt: &str,
        user_prompt: &str,
        model: Option<Arc<dyn LanguageModel>>,
        cx: &mut App,
        mut on_chunk: F,
    ) -> Task<Result<String>>
    where
        F: FnMut(String) + Send + Sync + 'static,
    {
        let registry = LanguageModelRegistry::global(cx);
        let system_prompt = system_prompt.to_string();
        let user_prompt = user_prompt.to_string();

        cx.spawn(async move |cx| {
            let model = match model {
                Some(m) => m,
                None => registry.read_with(cx, |registry, _| {
                    registry.default_model().map(|c| c.model)
                }).ok_or_else(|| anyhow!("No default model configured"))?,
            };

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

            let mut response = model.stream_completion(request, cx).await?;
            let mut full_text = String::new();
            while let Some(event) = response.next().await {
                match event? {
                    LanguageModelCompletionEvent::Text(text) => {
                        full_text.push_str(&text);
                        on_chunk(text);
                    }
                    _ => {}
                }
            }

            Ok(full_text)
        })
    }
}
