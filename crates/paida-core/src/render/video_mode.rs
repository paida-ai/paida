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
    /// Reference mode (全能参考): 0 images -> Video, 1 image -> ImageToVideo, 2+ -> ReferenceToVideo.
    #[default]
    Reference,
    /// Start/End keyframe mode (首尾帧): 1 image -> ImageToVideo (start frame), 2 images -> FirstLastFrame.
    FirstLastFrame,
}

impl VideoMode {
    pub const ALL: [Self; 2] = [Self::FirstLastFrame, Self::Reference];

    pub fn label(self) -> &'static str {
        match self {
            Self::Reference => "全能参考",
            Self::FirstLastFrame => "首尾帧",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Reference => "参考",
            Self::FirstLastFrame => "首尾帧",
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_resolution_covers_reference_and_first_last_frame() {
        assert_eq!(capability_for(Kind::Image, 0, None).unwrap(), Capability::Image);
        assert_eq!(capability_for(Kind::Image, 2, None).unwrap(), Capability::Edit);
        assert!(capability_for(Kind::Image, 1, Some(VideoMode::FirstLastFrame)).is_err());

        assert_eq!(capability_for(Kind::Video, 0, None).unwrap(), Capability::Video);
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
