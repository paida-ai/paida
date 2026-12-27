//! Ordered, validated pose references. No provider grant, uploads, implicit
//! reordering, or guessing frame numbers from a title or file name.
use super::{Session, opening::video_frame_options};
use crate::{
    canvas::Id,
    render::VideoMode,
    session::Result,
    stage::{portable::read_snapshot, resolve_scene_assets},
};
use paida_stage3d::{StageScene, prompt_gen::guide_actions, render_frame_with_assets};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct GuideFrame {
    pub node_id: Id,
    pub frame: u32,
    pub output_frame: u32,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct GuidePlan {
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    pub frames: Vec<GuideFrame>,
    pub instruction: String,
}

impl Session {
    /// Work from the frozen shots, not any later edits in the open stage.
    pub fn stage_guide_plan(&self, owner: Id, ids: &[Id]) -> Result<GuidePlan> {
        if !(2..=8).contains(&ids.len()) {
            return Err("按帧引导需要选取 2 至 8 张彩色机位照片".into());
        }
        let stage = self.node(owner)?.stage.as_ref().ok_or("请选择 3D 片场")?;
        let history = self.stage_list_history(owner)?;
        let mut frames = Vec::<GuideFrame>::new();
        let mut base: Option<(StageScene, String, [u32; 2])> = None;
        let mut resolved = None;
        for &id in ids {
            let (photo, snapshot_id, camera) =
                self.color_capture(owner, &stage.stage_id, id, &history)?;
            let size = [photo.width(), photo.height()];
            let snapshot = read_snapshot(&self.root, &stage.stage_id, &snapshot_id)?;
            let mut scene = snapshot.scene;
            scene.validate()?;
            let [frame, end] = snapshot.frame_range;
            if frame != end
                || frame > paida_stage3d::MAX_TIMELINE_FRAMES
                || scene.id != stage.stage_id
                || !scene.cameras.iter().any(|c| c.id == camera)
            {
                return Err("按帧引导只支持同一片场的单帧机位照片".into());
            }
            if frames.last().is_some_and(|f| frame <= f.frame) {
                return Err(format!(
                    "请按时间从早到晚选择不同帧，节点 {id} 位于第 {frame} 帧"
                ));
            }
            if let Some((old, first_camera, first_size)) = &base {
                if *first_camera != camera || *first_size != size {
                    return Err("请选同一机位、同一尺寸的照片，避免引导画面被裁切".into());
                }
                // These editor-only changes do not affect a named camera.
                scene.director_view = old.director_view.clone();
                scene.active_camera_id.clone_from(&old.active_camera_id);
                if *old != scene {
                    return Err("布景、动作或时间轴有变化，请从同一版片场重新拍摄".into());
                }
            }
            let (models, background) = resolved
                .get_or_insert_with(|| resolve_scene_assets(&self.root, &self.board, &scene));
            let view = video_frame_options(&scene, Some(&camera), false, frame, size);
            let expected = render_frame_with_assets(&scene, &view, models, background.as_ref());
            if photo != expected.rgba {
                return Err(format!(
                    "节点 {id} 与原快照的画面不一致，请检查素材或关闭标注后重拍"
                ));
            }
            base.get_or_insert((scene, camera, size));
            let output_frame = frame - frames.first().map_or(frame, |f| f.frame);
            frames.push(GuideFrame {
                node_id: id,
                frame,
                output_frame,
            });
        }
        let (mut scene, _, [width, height]) = base.ok_or("缺少引导图")?;
        let fps = scene.timeline.fps;
        let first = frames[0].frame;
        let last = frames.last().unwrap().frame;
        let duration = f64::from(last - first + 1) / f64::from(fps);
        let order = frames
            .iter()
            .map(|f| format!("节点 {} 对应第 {} 帧", f.node_id, f.output_frame))
            .collect::<Vec<_>>()
            .join("，");
        // Only the explicit IDs, technical settings and built-in action names
        // belong in the draft. Do not copy project text, actor names or files.
        for (index, actor) in scene.actors.iter_mut().enumerate() {
            actor.name = format!("角色 {}", index + 1);
        }
        let cues = guide_actions(&scene, first, last)
            .map(|text| format!("{text}。"))
            .unwrap_or_default();
        let mode = VideoMode::Reference.label();
        let instruction = format!(
            "请用「{mode}」准备一份视频提案，保留原片和已选版本。按点选顺序绑定机位照片，从 0 开始计帧。{order}。\n\
             起幅沿用第一张照片的景别、构图和站位。尺寸 {width} × {height}，每秒 {fps} 帧，共 {duration:.2} 秒。\n\
             原片场第 {first} 帧对应输出第 0 帧。{cues}仅使用支持这些时点的工作流，不能绑定时请先说明。"
        );
        Ok(GuidePlan {
            fps,
            width,
            height,
            frames,
            instruction,
        })
    }
}
