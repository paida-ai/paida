//! Protocol and preflight invariants for typed ComfyUI models.
#[path = "workflows/analysis.rs"]
mod analysis;
#[path = "workflows/consistency.rs"]
mod consistency;
#[path = "workflows/consistency_adapters.rs"]
mod consistency_adapters;
#[path = "workflows/dialogue.rs"]
mod dialogue;
#[path = "workflows/dialogue_adapters.rs"]
mod dialogue_adapters;
#[path = "workflows/fixtures.rs"]
mod fixtures;
#[path = "workflows/h3.rs"]
mod h3;
#[path = "workflows/limits.rs"]
mod limits;
#[path = "workflows/media.rs"]
mod media;
#[path = "workflows/models.rs"]
mod models;
#[path = "workflows/plans.rs"]
mod plans;
#[path = "workflows/protocol.rs"]
mod protocol;
mod support;
#[path = "workflows/tela.rs"]
mod tela;
