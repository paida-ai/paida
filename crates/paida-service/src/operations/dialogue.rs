//! Request schemas for project-level voice cast listing, structured dialogue
//! tracks, local aligned WAV preparation, and 48 kHz dialogue mixing.
//! All parameters stay strictly inside the project without host paths or credentials.
pub use paida_core::dialogue::{DialoguePrepareAudio, DialogueTrackUpdate};
pub use paida_core::video::DialogueMix;
