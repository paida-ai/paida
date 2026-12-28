//! Request schemas for project-level continuity packs and asset variant cards.
//! All parameters stay strictly inside the project without host paths or credentials.
use paida_core::canvas::Id;
pub use paida_core::continuity::{ContinuityPackCreate, ContinuityPackUpdate, VariantCreate};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContinuityPackDelete {
    pub pack_id: Id,
}
