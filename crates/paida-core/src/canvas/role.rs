use super::Kind;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AssetRole {
    Plain,
    Character,
    Scene,
    Prop,
    Script,
    Dialogue,
    Note,
    Storyboard,
}

impl AssetRole {
    pub fn allows(self, kind: Kind) -> bool {
        match self {
            Self::Plain => true,
            Self::Character | Self::Scene | Self::Prop => kind == Kind::Image,
            Self::Script | Self::Dialogue | Self::Note | Self::Storyboard => kind == Kind::Text,
        }
    }

    pub fn validate(self, kind: Kind) -> Result<(), String> {
        if self.allows(kind) {
            Ok(())
        } else {
            Err("资产类别与节点类型不匹配".into())
        }
    }

    pub(crate) fn effective(kind: Kind, explicit: Option<Self>, title: &str) -> Self {
        explicit.unwrap_or_else(|| infer_role(kind, title))
    }
}

const IMAGE_LABELS: &[(&str, AssetRole)] = &[
    ("角色", AssetRole::Character),
    ("场景", AssetRole::Scene),
    ("道具", AssetRole::Prop),
];

const TEXT_LABELS: &[(&str, AssetRole)] = &[
    ("剧本", AssetRole::Script),
    ("对白与声音", AssetRole::Dialogue),
    ("导演手记", AssetRole::Note),
    ("创作想法", AssetRole::Note),
    ("分镜大纲", AssetRole::Storyboard),
];

pub(super) fn infer_role(kind: Kind, title: &str) -> AssetRole {
    let labels = match kind {
        Kind::Image => IMAGE_LABELS,
        Kind::Text => TEXT_LABELS,
        Kind::Video | Kind::Audio | Kind::Stage3D | Kind::Timeline => return AssetRole::Plain,
    };
    let mut base = title.trim();
    while let Some(prefix) = base.strip_suffix(" · 副本") {
        base = prefix.trim_end();
    }
    labels
        .iter()
        .find(|(label, _)| matches_legacy_label(base, label))
        .map_or(AssetRole::Plain, |(_, role)| *role)
}

fn matches_legacy_label(title: &str, label: &str) -> bool {
    let Some(after) = title.strip_prefix(label) else {
        return false;
    };
    let Some(first_ws) = after.chars().next() else {
        return false;
    };
    if first_ws != ' ' && first_ws != '\t' {
        return false;
    }
    let trimmed = after.trim_start_matches([' ', '\t']);
    if !trimmed.is_empty() && trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    if let Some(after_dot) = trimmed.strip_prefix('·') {
        let Some(dot_ws) = after_dot.chars().next() else {
            return false;
        };
        if dot_ws != ' ' && dot_ws != '\t' {
            return false;
        }
        return !after_dot.trim_start_matches([' ', '\t']).is_empty();
    }
    false
}
