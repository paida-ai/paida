//! Explicit video generation modes shared by core planning, MCP/HTTP, and desktop UI.
use crate::{
    canvas::Kind,
    generation::{Capability, Catalogue},
    session::Result,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How a video node binds its ordered image references.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VideoMode {
    /// 全能参考. Typed models distinguish references from anchors even for
    /// a single picture. Legacy image-only services keep their original routing.
    #[default]
    Reference,
    /// Start/End keyframe mode (首尾帧): 1 image -> ImageToVideo (start frame), 2 images -> FirstLastFrame.
    FirstLastFrame,
}

impl VideoMode {
    pub const ALL: [Self; 2] = [Self::FirstLastFrame, Self::Reference];

    pub fn label(self) -> &'static str {
        match self {
            Self::Reference => Capability::ReferenceToVideo.label(),
            Self::FirstLastFrame => "首尾帧",
        }
    }

    pub fn short_label(self) -> &'static str {
        self.label()
    }
}

/// Resolve the generation capability from node kind, selected image count, and
/// optional explicit video mode.
pub fn capability_for(
    kind: Kind,
    image_count: usize,
    video_mode: Option<VideoMode>,
) -> Result<Capability> {
    match kind {
        Kind::Image => {
            if video_mode.is_some() {
                return Err("视频模式仅适用于视频节点".into());
            }
            Ok(if image_count == 0 {
                Capability::Image
            } else {
                Capability::Edit
            })
        }
        Kind::Video => match video_mode.unwrap_or_default() {
            VideoMode::Reference => Ok(match image_count {
                0 => Capability::Video,
                1 => Capability::ImageToVideo,
                _ => Capability::ReferenceToVideo,
            }),
            VideoMode::FirstLastFrame => match image_count {
                0 => Err("首尾帧模式请至少选择一张首帧图片".into()),
                1 => Ok(Capability::ImageToVideo),
                2 => Ok(Capability::FirstLastFrame),
                _ => Err("首尾帧模式最多选择首帧和尾帧共 2 张图片".into()),
            },
        },
        _ => Err("请选择图片或视频节点".into()),
    }
}

/// Resolve capability against the configured service catalogue: in `Reference`
/// mode with 2+ images, prefer `ReferenceToVideo`, falling back to `ImageToVideo`
/// only when no matching `ReferenceToVideo` service is configured (preserving
/// compatibility with legacy `[Video, ImageToVideo]` profiles). `FirstLastFrame`
/// never falls back silently.
pub fn capability_for_services(
    services: &Catalogue,
    service_id: Option<&str>,
    kind: Kind,
    image_count: usize,
    video_mode: Option<VideoMode>,
) -> Result<Capability> {
    let cap = capability_for(kind, image_count, video_mode)?;
    if cap == Capability::ReferenceToVideo
        && services
            .resolve(Capability::ReferenceToVideo, service_id)
            .is_err()
        && services
            .resolve(Capability::ImageToVideo, service_id)
            .is_ok()
    {
        return Ok(Capability::ImageToVideo);
    }
    Ok(cap)
}

/// The two anchor positions and the three independent reference lists have
/// different meanings even if there happens to be exactly one picture.
/// Keep the legacy implicit image-to-video path for callers without a mode.
#[allow(clippy::too_many_arguments)]
pub fn capability_for_request(
    services: &Catalogue,
    service_id: Option<&str>,
    model: Option<&str>,
    kind: Kind,
    image_count: usize,
    video_count: usize,
    audio_count: usize,
    video_mode: Option<VideoMode>,
) -> Result<Capability> {
    let has_av = video_count != 0 || audio_count != 0;
    if has_av {
        if kind != Kind::Video || video_mode == Some(VideoMode::FirstLastFrame) {
            return Err("视频或音频素材仅用于全能参考，请清空这些引用或切换模式".into());
        }
        if video_count > 3 || audio_count > 3 {
            return Err("全能参考最多使用 3 段视频和 3 段音频".into());
        }
        return Ok(Capability::ReferenceToVideo);
    }
    let cap = capability_for(kind, image_count, video_mode)?;
    if kind == Kind::Video && image_count > 0 && video_mode != Some(VideoMode::FirstLastFrame) {
        let refs = services.resolve_model(Capability::ReferenceToVideo, service_id, model);
        if image_count == 1 && video_mode == Some(VideoMode::Reference) {
            let typed = |cap| {
                services
                    .resolve_model(cap, service_id, model)
                    .is_ok_and(|(p, m)| p.has_model_routes(&m.id))
            };
            if typed(Capability::ReferenceToVideo) || typed(Capability::ImageToVideo) {
                // A disabled reference workflow must not silently become a first frame.
                return Ok(Capability::ReferenceToVideo);
            }
        }
        if image_count > 1
            && refs.is_err()
            && let Ok((profile, entry)) =
                services.resolve_model(Capability::ImageToVideo, service_id, model)
            && !profile.has_model_routes(&entry.id)
        {
            // Older catalogue entries advertised a single multi-image ability.
            return Ok(Capability::ImageToVideo);
        }
    }
    Ok(cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_mode_name_is_consistent_but_the_protocol_stays_unchanged() {
        let reference = VideoMode::Reference;
        assert_eq!(reference.label(), "全能参考");
        assert_eq!(reference.short_label(), reference.label());
        assert_eq!(reference.label(), Capability::ReferenceToVideo.label());
        assert_eq!(serde_json::to_value(reference).unwrap(), "reference");
        assert_eq!(VideoMode::FirstLastFrame.label(), "首尾帧");
    }

    #[test]
    fn capability_resolution_covers_reference_and_first_last_frame() {
        assert_eq!(
            capability_for(Kind::Image, 0, None).unwrap(),
            Capability::Image
        );
        assert_eq!(
            capability_for(Kind::Image, 2, None).unwrap(),
            Capability::Edit
        );
        assert!(capability_for(Kind::Image, 1, Some(VideoMode::FirstLastFrame)).is_err());

        assert_eq!(
            capability_for(Kind::Video, 0, None).unwrap(),
            Capability::Video
        );
        assert_eq!(
            capability_for(Kind::Video, 1, Some(VideoMode::Reference)).unwrap(),
            Capability::ImageToVideo
        );
        assert_eq!(
            capability_for(Kind::Video, 2, Some(VideoMode::Reference)).unwrap(),
            Capability::ReferenceToVideo
        );
        assert_eq!(
            capability_for(Kind::Video, 3, None).unwrap(),
            Capability::ReferenceToVideo
        );

        assert!(capability_for(Kind::Video, 0, Some(VideoMode::FirstLastFrame)).is_err());
        assert_eq!(
            capability_for(Kind::Video, 1, Some(VideoMode::FirstLastFrame)).unwrap(),
            Capability::ImageToVideo
        );
        assert_eq!(
            capability_for(Kind::Video, 2, Some(VideoMode::FirstLastFrame)).unwrap(),
            Capability::FirstLastFrame
        );
        assert!(capability_for(Kind::Video, 3, Some(VideoMode::FirstLastFrame)).is_err());
    }
}
