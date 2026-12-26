//! Still capture (single/all cameras + optional depth map) and deterministic
//! background 30fps pre-vis MP4 export via bundled FFmpeg with BT.709 color parity.
use super::{
    load_stage_history_file, now_epoch_ms, render_stage_poster, resolve_scene_assets,
    save_stage_history_file,
};
use crate::{
    Session,
    canvas::{Id, Kind},
    generation::Progress,
    imagery::{self, Operation, Recipe},
    jobs::{Destination, ResultMedia},
    media,
    project::{MEDIA, uid},
    session::{Change, Result},
    video::Clip,
};
use image::{DynamicImage, RgbaImage};
use paida_stage3d::{
    MAX_TIMELINE_FRAMES, RenderOptions, StageHistoryEntry, StageHistoryKind, StageScene,
    describe_shot, evaluate_frame, render_depth, render_frame_with_assets,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StageCaptureOptions {
    pub camera_id: Option<String>,
    pub all_cameras: bool,
    pub frame: u32,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub include_depth: bool,
    pub show_labels: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct StageCaptureResult {
    pub snapshot_id: String,
    pub created_nodes: Vec<Id>,
    pub depth_nodes: Vec<Id>,
    pub history_entries: Vec<StageHistoryEntry>,
    pub prompt: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StageVideoOptions {
    pub camera_id: Option<String>,
    pub use_shot_cuts: bool,
    pub start_frame: Option<u32>,
    pub end_frame: Option<u32>,
    pub fps: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub target_video_node: Option<Id>,
}

#[derive(Clone, Debug)]
pub struct StageVideoResult {
    pub stage_node_id: Id,
    pub stage_id: String,
    pub snapshot_id: String,
    pub camera_id: String,
    pub camera_name: String,
    pub clip: Clip,
    pub prompt: String,
    pub title: String,
    pub target_video_node: Option<Id>,
}

fn find_camera<'a>(scene: &'a StageScene, id: &str) -> Option<&'a paida_stage3d::CameraEntity> {
    scene.cameras.iter().find(|c| c.id == id)
}

fn shot_cut_camera(scene: &StageScene, frame: u32) -> Option<&str> {
    scene
        .timeline
        .shot_cuts
        .iter()
        .find(|c| frame >= c.start_frame && frame <= c.end_frame)
        .map(|c| c.camera_id.as_str())
}

fn capture_dims(
    scene: &StageScene,
    cam_id: Option<&str>,
    w: Option<u32>,
    h: Option<u32>,
) -> [u32; 2] {
    if let (Some(rw), Some(rh)) = (w, h) {
        return [(rw.clamp(128, 2048)) & !1, (rh.clamp(128, 2048)) & !1];
    }
    let aspect = cam_id
        .and_then(|id| find_camera(scene, id))
        .map_or(paida_stage3d::StageAspect::Wide, |c| c.aspect);
    aspect.preview_video_size()
}

impl Session {
    /// Captures one or all cameras from a `Kind::Stage3D` node into linked
    /// `Kind::Image` canvas node(s), freezing an immutable `StageSnapshot`.
    pub fn stage_capture(
        &mut self,
        node_id: Id,
        opts: StageCaptureOptions,
    ) -> Result<StageCaptureResult> {
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        let node_title = self.node(node_id)?.title.clone();
        let snapshot =
            self.prepare_stage_snapshot(node_id, opts.camera_id.clone(), [opts.frame, opts.frame])?;
        let scene = &snapshot.scene;
        let (glbs, bg) = resolve_scene_assets(&self.root, &self.board, scene);
        let eval = evaluate_frame(scene, opts.frame);

        let camera_ids: Vec<(Option<String>, String)> =
            if opts.all_cameras && !scene.cameras.is_empty() {
                scene
                    .cameras
                    .iter()
                    .map(|c| (Some(c.id.clone()), c.name.clone()))
                    .collect()
            } else {
                let target = opts
                    .camera_id
                    .clone()
                    .or_else(|| scene.active_camera_id.clone());
                if let Some(ref cid) = target {
                    let cam = find_camera(scene, cid).ok_or_else(|| format!("找不到机位 {cid}"))?;
                    vec![(Some(cam.id.clone()), cam.name.clone())]
                } else {
                    vec![(None, "导演视角".into())]
                }
            };

        let mut prepared = Vec::with_capacity(camera_ids.len());
        for (cam_id, cam_name) in camera_ids {
            let [w, h] = capture_dims(scene, cam_id.as_deref(), opts.width, opts.height);
            let out = render_frame_with_assets(
                scene,
                &RenderOptions {
                    width: w,
                    height: h,
                    frame: opts.frame,
                    camera_id: cam_id.clone(),
                    use_director_view: cam_id.is_none(),
                    selected_id: None,
                    show_grid: false,
                    show_overlays: opts.show_labels,
                    show_cameras: false,
                    low_lod: false,
                },
                &glbs,
                bg.as_ref(),
            );
            let depth_rel = if opts.include_depth {
                let gray = render_depth(&out);
                let d_rel = Path::new(MEDIA).join(format!("stage-depth-{}.png", uid()));
                imagery::write(DynamicImage::ImageLuma8(gray), &self.root.join(&d_rel))?;
                Some(d_rel)
            } else {
                None
            };
            let rel = Path::new(MEDIA).join(format!("stage-shot-{}.png", uid()));
            imagery::write(DynamicImage::ImageRgba8(out.rgba), &self.root.join(&rel))?;
            let summary = describe_shot(scene, &eval, cam_id.as_deref(), None);
            let card_size = imagery::display_size(w, h, 300.);
            prepared.push((cam_id, cam_name, rel, depth_rel, summary.prompt, card_size));
        }

        let first_prompt = prepared.first().map(|p| p.4.clone()).unwrap_or_default();
        let stage_id = scene.id.clone();
        let snapshot_id = snapshot.id.clone();
        let mut history = load_stage_history_file(&self.root, &stage_id)?;
        let mut new_history = Vec::with_capacity(prepared.len());

        let (created_nodes, depth_nodes) = self.transaction(|s| {
            let mut created = Vec::new();
            let mut depths = Vec::new();
            for (cam_id, cam_name, rel, depth_rel, prompt, card_size) in prepared {
                let pos = s.beside(node_id, card_size)?;
                let title = format!("{node_title} · {cam_name}");
                let id = s.board.add(Kind::Image, pos, &title);
                let mut n = s.node(id)?.clone();
                n.image = Some(rel.clone());
                n.size = card_size;
                n.prompt = prompt.clone();
                let cid_str = cam_id.clone().unwrap_or_else(|| "director".into());
                n.recipe = Some(Recipe {
                    source: rel.clone(),
                    operation: Operation::StageShot {
                        stage_node_id: node_id,
                        stage_id: stage_id.clone(),
                        snapshot_id: snapshot_id.clone(),
                        camera_id: cid_str.clone(),
                    },
                });
                s.board.put(n);
                s.board.connect(node_id, id);
                s.record(Change::Remove(vec![id]));
                created.push(id);

                if let Some(d_rel) = depth_rel {
                    let d_pos = s.beside(id, card_size)?;
                    let d_title = format!("{node_title} · {cam_name} · 深度图");
                    let did = s.board.add(Kind::Image, d_pos, &d_title);
                    let mut dn = s.node(did)?.clone();
                    dn.image = Some(d_rel.clone());
                    dn.size = card_size;
                    dn.prompt = format!("深度参考图（Depth Map）：{prompt}");
                    dn.recipe = Some(Recipe {
                        source: d_rel,
                        operation: Operation::StageShot {
                            stage_node_id: node_id,
                            stage_id: stage_id.clone(),
                            snapshot_id: snapshot_id.clone(),
                            camera_id: cid_str.clone(),
                        },
                    });
                    s.board.put(dn);
                    s.board.connect(node_id, did);
                    s.record(Change::Remove(vec![did]));
                    depths.push(did);
                }

                new_history.push(StageHistoryEntry {
                    id: format!("hist-{}", uid()),
                    snapshot_id: snapshot_id.clone(),
                    kind: StageHistoryKind::Photo,
                    camera_id: cid_str,
                    camera_name: cam_name,
                    file: rel,
                    node_id: Some(id),
                    prompt,
                    created_at_ms: now_epoch_ms(),
                });
            }
            if !created.is_empty() {
                s.selected = created.clone();
            }
            // Write the snapshot only after all placements succeed. Do not
            // publish any nodes, revision or latest ID on a failed capture.
            history.extend(new_history.iter().cloned());
            s.write_stage_snapshot(&snapshot)?;
            if let Err(err) = save_stage_history_file(&s.root, &stage_id, &history) {
                let path = super::stage_snapshot_rel(&stage_id, &snapshot_id);
                let _ = fs::remove_file(s.root.join(path));
                return Err(err);
            }
            s.remember_stage_snapshot(node_id, &snapshot);
            Ok((created, depths))
        })?;

        let needs_poster = self
            .board
            .get(node_id)
            .and_then(|n| n.stage.as_ref())
            .is_some_and(|st| st.poster.is_none());
        if needs_poster
            && let Ok(p) = render_stage_poster(&self.root, &self.board, &stage_id, scene)
            && let Some(node) = self.board.nodes.get_mut(&node_id)
            && let Some(st) = node.stage.as_mut()
        {
            st.poster = Some(p);
        }

        Ok(StageCaptureResult {
            snapshot_id,
            created_nodes,
            depth_nodes,
            history_entries: new_history,
            prompt: first_prompt,
        })
    }

    /// Starts an asynchronous deterministic 30fps pre-vis MP4 export piped directly
    /// into bundled FFmpeg (zero B-frames, BT.709/BT.601 TV range parity).
    pub fn stage_render_video(&mut self, node_id: Id, opts: StageVideoOptions) -> Result<Id> {
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        media::check_helpers()?;
        self.jobs.admission(node_id)?;
        if let Some(target_vid) = opts.target_video_node
            && self.node(target_vid)?.kind != Kind::Video
        {
            return Err("预演目标节点必须是视频节点".into());
        }
        let node_title = self.node(node_id)?.title.clone();
        let scene = self.stage_load(node_id)?;
        let fps = opts.fps.unwrap_or(scene.timeline.fps).clamp(12, 60);
        let start_frame = opts.start_frame.unwrap_or(scene.timeline.start_frame);
        let end_frame = opts.end_frame.unwrap_or(scene.timeline.end_frame);
        if end_frame <= start_frame || end_frame - start_frame > MAX_TIMELINE_FRAMES {
            return Err(format!("导出帧范围无效（最多 {MAX_TIMELINE_FRAMES} 帧）"));
        }
        let cam_id = opts
            .camera_id
            .clone()
            .or_else(|| scene.active_camera_id.clone());
        if let Some(ref cid) = cam_id
            && find_camera(&scene, cid).is_none()
        {
            return Err(format!("找不到机位 {cid}"));
        }
        let camera_name = if opts.use_shot_cuts && !scene.timeline.shot_cuts.is_empty() {
            "多机位切镜".into()
        } else {
            cam_id
                .as_deref()
                .and_then(|id| find_camera(&scene, id))
                .map_or_else(|| "导演视角".into(), |c| c.name.clone())
        };
        let [w, h] = capture_dims(&scene, cam_id.as_deref(), opts.width, opts.height);
        let snapshot =
            self.stage_snapshot_save(node_id, cam_id.clone(), [start_frame, end_frame])?;
        let (glbs, bg) = resolve_scene_assets(&self.root, &self.board, &scene);
        let eval = evaluate_frame(&scene, start_frame);
        let summary = describe_shot(
            &scene,
            &eval,
            cam_id.as_deref(),
            Some([start_frame, end_frame]),
        );

        let root = self.root.clone();
        let stage_id = scene.id.clone();
        let snapshot_id = snapshot.id;
        let use_cuts = opts.use_shot_cuts;
        let target_video_node = opts.target_video_node;
        let title = format!("{node_title} · 预演 · {camera_name}");
        let prompt = summary.prompt;
        let camera_id_label = cam_id.clone().unwrap_or_else(|| "director".into());

        let task = uid();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let progress = self.jobs.milestones_sender();
        let wake = self.wake.clone();
        self.jobs.note("正在渲染 3D 预演视频…");
        self.jobs.start(
            task,
            stop,
            Destination::StageVideo(node_id),
            wake.clone(),
            move || {
                let rel = encode_stage_video(
                    &root,
                    &scene,
                    &glbs,
                    bg.as_ref(),
                    cam_id.as_deref(),
                    use_cuts,
                    start_frame,
                    end_frame,
                    fps,
                    w,
                    h,
                    &stop_flag,
                    |pct| {
                        let _ = progress.send((
                            task,
                            Progress {
                                stage: "正在渲染 3D 预演视频",
                                percent: Some(pct),
                                external_id: None,
                            },
                        ));
                        if let Some(w) = &wake {
                            w();
                        }
                    },
                )?;
                let clip = media::inspect_video(&root, rel, uid())?;
                Ok(ResultMedia::StageVideo(Box::new(StageVideoResult {
                    stage_node_id: node_id,
                    stage_id,
                    snapshot_id,
                    camera_id: camera_id_label,
                    camera_name,
                    clip,
                    prompt,
                    title,
                    target_video_node,
                })))
            },
        );
        Ok(task)
    }

    pub(crate) fn publish_stage_video(
        &mut self,
        res: StageVideoResult,
    ) -> Result<(Id, Option<Id>, &'static str)> {
        let clip_file = res.clip.file.clone();
        let take_id = res.clip.id;
        let clip = res.clip;
        let mut history = load_stage_history_file(&self.root, &res.stage_id).unwrap_or_default();

        let (out_node, msg) = if let Some(target_id) = res.target_video_node
            && self
                .board
                .get(target_id)
                .is_some_and(|n| n.kind == Kind::Video)
        {
            let before = self.node(target_id)?.clone();
            let count = before.roll.len();
            if count == 0 {
                let mut n = before.clone();
                let aspect = clip.width as f32 / clip.height as f32;
                let w = 426_f32.min(430. * aspect);
                n.size = [w, w / aspect];
                if n.prompt.trim().is_empty() {
                    n.prompt = res.prompt.clone();
                }
                self.board.put(n);
            }
            if !self.board.receive(target_id, clip) {
                return Err("预演候选未加入视频节点".into());
            }
            self.record(Change::Replace(Box::new(before)));
            (
                target_id,
                if count == 0 {
                    "3D 预演视频已写入节点"
                } else {
                    "3D 预演新候选已加入"
                },
            )
        } else {
            let aspect = clip.width as f32 / clip.height as f32;
            let w = 426_f32.min(430. * aspect);
            let size = [w, w / aspect];
            let pos = if self.board.get(res.stage_node_id).is_some() {
                self.beside(res.stage_node_id, size)?
            } else {
                let center = self.board.view.world(self.viewport.center());
                [center[0] - size[0] * 0.5, center[1] - size[1] * 0.5]
            };
            let new_id = self.transaction(|s| {
                let id = s.board.add(Kind::Video, pos, &res.title);
                let mut n = s.node(id)?.clone();
                n.size = size;
                n.prompt = res.prompt.clone();
                n.roll.receive(clip);
                s.board.put(n);
                if s.board.get(res.stage_node_id).is_some() {
                    s.board.connect(res.stage_node_id, id);
                }
                s.record(Change::Remove(vec![id]));
                s.selected = vec![id];
                Ok(id)
            })?;
            (new_id, "3D 预演视频已导出到画布")
        };

        self.jobs.ready_posters.push(clip_file.clone());
        history.push(StageHistoryEntry {
            id: format!("hist-{}", uid()),
            snapshot_id: res.snapshot_id,
            kind: StageHistoryKind::Video,
            camera_id: res.camera_id,
            camera_name: res.camera_name,
            file: clip_file,
            node_id: Some(out_node),
            prompt: res.prompt,
            created_at_ms: now_epoch_ms(),
        });
        let _ = save_stage_history_file(&self.root, &res.stage_id, &history);
        Ok((out_node, Some(take_id), msg))
    }
}

#[allow(clippy::too_many_arguments)]
fn encode_stage_video(
    root: &Path,
    scene: &StageScene,
    glbs: &HashMap<PathBuf, paida_stage3d::LoadedGlb>,
    bg: Option<&RgbaImage>,
    camera_id: Option<&str>,
    use_shot_cuts: bool,
    start_frame: u32,
    end_frame: u32,
    fps: u32,
    width: u32,
    height: u32,
    stop: &AtomicBool,
    mut on_progress: impl FnMut(u8),
) -> Result<PathBuf> {
    let rel = Path::new(MEDIA).join(format!("stage-previs-{}.mp4", uid()));
    let final_path = root.join(&rel);
    let tmp_path = final_path.with_extension(format!("part-{}.mp4", uid()));
    let size_arg = format!("{width}x{height}");
    let fps_arg = fps.to_string();
    let (matrix_vf, matrix_tag) = if height >= 720 {
        ("bt709", "bt709")
    } else {
        ("bt601", "smpte170m")
    };
    let vf = format!(
        "scale=out_color_matrix={matrix_vf}:out_range=tv:flags=bicubic+accurate_rnd+full_chroma_int,format=yuv420p"
    );

    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.env_remove("PAIDA_ACCESS_TOKEN")
        .env_remove("PAIDA_TOKEN_FILE")
        .args([
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &size_arg,
            "-r",
            &fps_arg,
            "-i",
            "pipe:0",
            "-vf",
            &vf,
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "18",
            "-bf",
            "0",
            "-g",
            "15",
            "-pix_fmt",
            "yuv420p",
            "-colorspace",
            matrix_tag,
            "-color_trc",
            matrix_tag,
            "-color_primaries",
            matrix_tag,
            "-color_range",
            "tv",
            "-movflags",
            "+faststart",
            "-y",
        ])
        .arg(&tmp_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("无法启动 FFmpeg 导出 3D 预演（{e}）"))?;
    let mut stdin = child.stdin.take().ok_or("无法打开 FFmpeg 输入管道")?;
    let stderr = child.stderr.take();
    let err_thread = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut s) = stderr {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });

    let total = (end_frame - start_frame + 1).max(1);
    let mut write_err: Option<String> = None;
    for (idx, frame) in (start_frame..=end_frame).enumerate() {
        if stop.load(Ordering::Acquire) {
            write_err = Some("已停止 3D 预演视频导出".into());
            break;
        }
        let frame_cam = if use_shot_cuts {
            shot_cut_camera(scene, frame).or(camera_id)
        } else {
            camera_id
        };
        let rendered = render_frame_with_assets(
            scene,
            &RenderOptions {
                width,
                height,
                frame,
                camera_id: frame_cam.map(str::to_owned),
                use_director_view: frame_cam.is_none(),
                selected_id: None,
                show_grid: false,
                show_overlays: false,
                show_cameras: false,
                low_lod: false,
            },
            glbs,
            bg,
        );
        if let Err(e) = stdin.write_all(rendered.rgba.as_raw()) {
            write_err = Some(format!("写入视频帧失败：{e}"));
            break;
        }
        if idx % 5 == 0 || idx + 1 == total as usize {
            let pct = (((idx + 1) * 95) / total as usize).min(95) as u8;
            on_progress(pct);
        }
    }
    drop(stdin);

    if let Some(err) = write_err {
        let _ = child.kill();
        let _ = child.wait();
        let _ = err_thread.join();
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    let status = child
        .wait()
        .map_err(|e| format!("等待 FFmpeg 结束失败：{e}"))?;
    let err_bytes = err_thread.join().unwrap_or_default();
    if !status.success() {
        let _ = fs::remove_file(&tmp_path);
        let first = String::from_utf8_lossy(&err_bytes)
            .lines()
            .next()
            .unwrap_or("编码异常")
            .chars()
            .take(160)
            .collect::<String>();
        return Err(format!("FFmpeg 导出 3D 预演失败：{first}"));
    }
    if stop.load(Ordering::Acquire) {
        let _ = fs::remove_file(&tmp_path);
        return Err("已停止 3D 预演视频导出".into());
    }
    fs::rename(&tmp_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("保存 3D 预演视频失败：{e}")
    })?;
    Ok(rel)
}
