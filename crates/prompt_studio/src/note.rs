use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::PromptId;

/// Unique identifier for a note
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NoteId(pub Uuid);

impl NoteId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for NoteId {
    fn default() -> Self {
        Self::new()
    }
}

/// How the note was created
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoteType {
    /// Manually written by the user
    #[default]
    Manual,
    /// Added from a Discussion suggestion
    Suggestion,
    /// Added from a Discussion question with user's answer
    AnsweredQuestion,
}

/// A note attached to a prompt for the Evolve feature
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    /// Unique identifier
    pub id: NoteId,
    /// The prompt this note belongs to
    pub prompt_id: PromptId,
    /// The note content
    pub content: String,
    /// When the note was created
    pub created_at: DateTime<Utc>,
    /// How this note was created
    pub note_type: NoteType,
}

impl Note {
    /// Create a new manual note
    pub fn new(prompt_id: PromptId, content: impl Into<String>) -> Self {
        Self {
            id: NoteId::new(),
            prompt_id,
            content: content.into(),
            created_at: Utc::now(),
            note_type: NoteType::Manual,
        }
    }

    /// Create a note from a Discussion suggestion
    pub fn from_suggestion(prompt_id: PromptId, content: impl Into<String>) -> Self {
        Self {
            id: NoteId::new(),
            prompt_id,
            content: content.into(),
            created_at: Utc::now(),
            note_type: NoteType::Suggestion,
        }
    }

    /// Create a note from a Discussion question with answer
    pub fn from_answered_question(
        prompt_id: PromptId,
        question: impl Into<String>,
        answer: impl Into<String>,
    ) -> Self {
        let content = format!("Q: {}\nA: {}", question.into(), answer.into());
        Self {
            id: NoteId::new(),
            prompt_id,
            content,
            created_at: Utc::now(),
            note_type: NoteType::AnsweredQuestion,
        }
    }

    /// Update the note content
    pub fn update_content(&mut self, content: impl Into<String>) {
        self.content = content.into();
    }
}

/// Result from the Discuss feature
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscussionResult {
    /// Suggestions and improvements from the AI
    pub suggestions: Vec<Suggestion>,
    /// Questions from the AI for clarification
    pub questions: Vec<Question>,
}

/// A suggestion from the Discuss feature
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    /// The suggestion text
    pub content: String,
    /// Whether the user has added this to notes
    pub added_to_notes: bool,
}

impl Suggestion {
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            added_to_notes: false,
        }
    }
}

/// A question from the Discuss feature
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Question {
    /// The question text
    pub content: String,
    /// User's answer (if provided)
    pub answer: Option<String>,
    /// Whether the Q&A has been added to notes
    pub added_to_notes: bool,
}

impl Question {
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            answer: None,
            added_to_notes: false,
        }
    }

    /// Set the answer
    pub fn set_answer(&mut self, answer: impl Into<String>) {
        self.answer = Some(answer.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_note() {
        let prompt_id = PromptId::new();
        let note = Note::new(prompt_id, "Add dark mode support");
        assert_eq!(note.content, "Add dark mode support");
        assert_eq!(note.note_type, NoteType::Manual);
        assert_eq!(note.prompt_id, prompt_id);
    }

    #[test]
    fn test_answered_question_format() {
        let prompt_id = PromptId::new();
        let note = Note::from_answered_question(
            prompt_id,
            "What color scheme do you prefer?",
            "Dark mode with blue accents",
        );
        assert!(note.content.contains("Q: What color scheme"));
        assert!(note.content.contains("A: Dark mode"));
        assert_eq!(note.note_type, NoteType::AnsweredQuestion);
    }
}
