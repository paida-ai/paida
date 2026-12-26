//! Zero-allocation O(1) studio thumbnail cache for left `资产` cards and the
//! visual Pose/Action Library modal, powered by `render_frame_into` + per-worker
//! reusable `CpuRasterScratch` across `std::thread::scope` (zero external crates).
use paida_core::stage3d::{
    ActionClip, ActorEntity, ActorPreset, CameraEntity, CpuRasterScratch, EnvironmentSpec,
    LightSpec, OrbitCamera, PropEntity, PropShape, RenderOptions, StageOp, StageScene,
    StageTimeline, Transform3D, Vec3, apply_ops, math::sample_spline, ops::presets::cameras,
    render_frame_into, rig::preset_pose_state,
};
use rune::Pixels;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

const ACTOR_SLOTS: usize = 13;
const PROP_SLOTS: usize = 25;

pub struct StudioThumbCache {
    actors: RefCell<[Option<Pixels>; ACTOR_SLOTS]>,
    props: RefCell<[Option<Pixels>; PROP_SLOTS]>,
    named: RefCell<HashMap<String, Pixels>>,
    warmed_actors: Cell<bool>,
    warmed_poses: Cell<bool>,
    warmed_actions: Cell<bool>,
}

impl Default for StudioThumbCache {
    fn default() -> Self {
        Self {
            actors: RefCell::new(std::array::from_fn(|_| None)),
            props: RefCell::new(std::array::from_fn(|_| None)),
            named: RefCell::new(HashMap::new()),
            warmed_actors: Cell::new(false),
            warmed_poses: Cell::new(false),
            warmed_actions: Cell::new(false),
        }
    }
}

impl StudioThumbCache {
    pub fn clear(&self) {
        for slot in self.actors.borrow_mut().iter_mut() {
            *slot = None;
        }
        for slot in self.props.borrow_mut().iter_mut() {
            *slot = None;
        }
        self.named.borrow_mut().clear();
        self.warmed_actors.set(false);
        self.warmed_poses.set(false);
        self.warmed_actions.set(false);
    }

    /// Parallel multi-core batch pre-warming with one reusable `CpuRasterScratch` per worker.
    pub fn prewarm_actors(&self, presets: &[ActorPreset]) {
        if self.warmed_actors.get() {
            return;
        }
        let missing: Vec<ActorPreset> = {
            let slots = self.actors.borrow();
            presets
                .iter()
                .copied()
                .filter(|&p| slots.get(p as usize).is_none_or(Option::is_none))
                .collect()
        };
        let rendered = render_batch_parallel(missing, render_actor_raw);
        let mut slots = self.actors.borrow_mut();
        for (p, w, h, raw) in rendered {
            if let Some(slot) = slots.get_mut(p as usize) {
                *slot = Some(Pixels::from_rgba(w, h, raw));
            }
        }
        if presets.len() >= 12 {
            self.warmed_actors.set(true);
        }
    }

    pub fn prewarm_props(&self, items: &[(PropShape, [f32; 3])]) {
        let missing: Vec<(PropShape, [f32; 3])> = {
            let slots = self.props.borrow();
            items
                .iter()
                .copied()
                .filter(|&(s, _)| slots.get(s as usize).is_none_or(Option::is_none))
                .collect()
        };
        let rendered = render_batch_parallel(missing, |&(s, d), sc| render_prop_raw(s, d, sc));
        let mut slots = self.props.borrow_mut();
        for ((shape, _), w, h, raw) in rendered {
            if let Some(slot) = slots.get_mut(shape as usize) {
                *slot = Some(Pixels::from_rgba(w, h, raw));
            }
        }
    }

    pub fn prewarm_cameras(&self, ids: &[&str]) {
        let missing: Vec<(String, String)> = {
            let map = self.named.borrow();
            ids.iter()
                .filter_map(|&id| {
                    let k = format!("cam:{id}");
                    (!map.contains_key(&k)).then_some((k, id.to_owned()))
                })
                .collect()
        };
        let rendered = render_batch_parallel(missing, |(_, id), sc| render_camera_raw(&id, sc));
        let mut map = self.named.borrow_mut();
        for ((k, _), w, h, raw) in rendered {
            map.insert(k, Pixels::from_rgba(w, h, raw));
        }
    }

    pub fn prewarm_poses(&self, ids: &[&str]) {
        if self.warmed_poses.get() {
            return;
        }
        let missing: Vec<(String, String)> = {
            let map = self.named.borrow();
            ids.iter()
                .filter_map(|&id| {
                    let k = format!("pose:{id}");
                    (!map.contains_key(&k)).then_some((k, id.to_owned()))
                })
                .collect()
        };
        let rendered = render_batch_parallel(missing, |(_, id), sc| render_pose_raw(&id, sc));
        let mut map = self.named.borrow_mut();
        for ((k, _), w, h, raw) in rendered {
            map.insert(k, Pixels::from_rgba(w, h, raw));
        }
        if ids.len() >= 16 {
            self.warmed_poses.set(true);
        }
    }

    pub fn prewarm_actions(&self, ids: &[&str]) {
        if self.warmed_actions.get() {
            return;
        }
        let missing: Vec<(String, String)> = {
            let map = self.named.borrow();
            ids.iter()
                .filter_map(|&id| {
                    let k = format!("action:{id}");
                    (!map.contains_key(&k)).then_some((k, id.to_owned()))
                })
                .collect()
        };
        let rendered = render_batch_parallel(missing, |(_, id), sc| render_action_raw(&id, sc));
        let mut map = self.named.borrow_mut();
        for ((k, _), w, h, raw) in rendered {
            map.insert(k, Pixels::from_rgba(w, h, raw));
        }
        if ids.len() >= 8 {
            self.warmed_actions.set(true);
        }
    }

    /// O(1) direct array lookup — zero String allocation and zero hashing on cache hit!
    pub fn actor(&self, preset: ActorPreset) -> Pixels {
        let idx = preset as usize;
        if let Some(Some(px)) = self.actors.borrow().get(idx) {
            return px.clone();
        }
        let mut scratch = CpuRasterScratch::default();
        let (w, h, raw) = render_actor_raw(&preset, &mut scratch);
        let px = Pixels::from_rgba(w, h, raw);
        if let Some(slot) = self.actors.borrow_mut().get_mut(idx) {
            *slot = Some(px.clone());
        }
        px
    }

    /// O(1) direct array lookup — zero String allocation and zero hashing on cache hit!
    pub fn prop(&self, shape: PropShape, dims: [f32; 3]) -> Pixels {
        let idx = shape as usize;
        if let Some(Some(px)) = self.props.borrow().get(idx) {
            return px.clone();
        }
        let mut scratch = CpuRasterScratch::default();
        let (w, h, raw) = render_prop_raw(shape, dims, &mut scratch);
        let px = Pixels::from_rgba(w, h, raw);
        if let Some(slot) = self.props.borrow_mut().get_mut(idx) {
            *slot = Some(px.clone());
        }
        px
    }

    pub fn camera(&self, preset_id: &str) -> Pixels {
        let key = format!("cam:{preset_id}");
        self.get_or_render(&key, |sc| render_camera_raw(preset_id, sc))
    }

    pub fn pose(&self, pose_id: &str) -> Pixels {
        let key = format!("pose:{pose_id}");
        self.get_or_render(&key, |sc| render_pose_raw(pose_id, sc))
    }

    pub fn action(&self, action_id: &str) -> Pixels {
        let key = format!("action:{action_id}");
        self.get_or_render(&key, |sc| render_action_raw(action_id, sc))
    }

    fn get_or_render(
        &self,
        key: &str,
        build: impl FnOnce(&mut CpuRasterScratch) -> (u32, u32, Vec<u8>),
    ) -> Pixels {
        if let Some(px) = self.named.borrow().get(key) {
            return px.clone();
        }
        let mut scratch = CpuRasterScratch::default();
        let (w, h, raw) = build(&mut scratch);
        let px = Pixels::from_rgba(w, h, raw);
        self.named.borrow_mut().insert(key.to_owned(), px.clone());
        px
    }
}

/// Runs a batch across CPU cores with ONE reusable `CpuRasterScratch` per worker thread
/// (zero per-card depth/pick/tri reallocations, zero external crates).
fn render_batch_parallel<T: Send>(
    items: Vec<T>,
    render_fn: impl Fn(&T, &mut CpuRasterScratch) -> (u32, u32, Vec<u8>) + Sync,
) -> Vec<(T, u32, u32, Vec<u8>)> {
    if items.is_empty() {
        return Vec::new();
    }
    if items.len() == 1 {
        let mut sc = CpuRasterScratch::default();
        return items
            .into_iter()
            .map(|item| {
                let (w, h, raw) = render_fn(&item, &mut sc);
                (item, w, h, raw)
            })
            .collect();
    }
    let workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 8))
        .unwrap_or(4)
        .min(items.len());
    let chunk_sz = items.len().div_ceil(workers);
    let mut chunks: Vec<Vec<T>> = Vec::with_capacity(workers);
    let mut it = items.into_iter();
    loop {
        let chunk: Vec<_> = it.by_ref().take(chunk_sz).collect();
        if chunk.is_empty() {
            break;
        }
        chunks.push(chunk);
    }
    let mut results = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(chunks.len());
        for chunk in chunks {
            let f = &render_fn;
            handles.push(s.spawn(move || {
                let mut sc = CpuRasterScratch::default();
                chunk
                    .into_iter()
                    .map(|item| {
                        let (w, h, raw) = f(&item, &mut sc);
                        (item, w, h, raw)
                    })
                    .collect::<Vec<_>>()
            }));
        }
        for h in handles {
            if let Ok(batch) = h.join() {
                results.extend(batch);
            }
        }
    });
    results
}

fn studio_env(bg: [u8; 3], key_col: [u8; 3], fill_col: [u8; 3], key_yaw: f32) -> EnvironmentSpec {
    EnvironmentSpec {
        bg_color: bg,
        ground_color: [34, 36, 40],
        ground_visible: false,
        shadows_enabled: false,
        exposure: 1.38,
        key_light: LightSpec {
            enabled: true,
            intensity: 2.05,
            color: key_col,
            yaw_deg: key_yaw,
            pitch_deg: 36.0,
        },
        fill_light: LightSpec {
            enabled: true,
            intensity: 1.10,
            color: fill_col,
            yaw_deg: key_yaw + 150.0,
            pitch_deg: 18.0,
        },
        ..Default::default()
    }
}

fn render_thumb(
    scene: &StageScene,
    opts: &RenderOptions,
    scratch: &mut CpuRasterScratch,
) -> (u32, u32, Vec<u8>) {
    let empty = HashMap::new();
    let meta = render_frame_into(scene, opts, &empty, None, scratch, false, false);
    (meta.width, meta.height, scratch.color.clone())
}

fn render_actor_raw(preset: &ActorPreset, scratch: &mut CpuRasterScratch) -> (u32, u32, Vec<u8>) {
    let preset = *preset;
    let h = preset.height_m();
    let mut env = studio_env([12, 12, 14], [255, 255, 255], [198, 206, 224], -24.0);
    env.ground_visible = true;
    env.shadows_enabled = true;
    env.ground_color = [54, 56, 62];
    env.ground_opacity = 0.72;
    let scene = StageScene {
        environment: env,
        actors: vec![ActorEntity {
            id: "a".into(),
            name: String::new(),
            preset,
            color_index: 5,
            transform: Transform3D::default(),
            pose: preset_pose_state("stand"),
            ..Default::default()
        }],
        props: Vec::new(),
        cameras: Vec::new(),
        director_view: OrbitCamera {
            target: [0.0, h * 0.50, 0.0],
            yaw_deg: 10.0,
            pitch_deg: 6.0,
            distance: (h * 1.62).max(2.2),
            fov_deg: 40.0,
        },
        ..Default::default()
    };
    render_thumb(
        &scene,
        &RenderOptions {
            width: 88,
            height: 68,
            frame: 0,
            camera_id: None,
            use_director_view: true,
            selected_id: None,
            show_grid: false,
            show_overlays: false,
            show_cameras: false,
            low_lod: true,
        },
        scratch,
    )
}

fn render_prop_raw(
    shape: PropShape,
    dims: [f32; 3],
    scratch: &mut CpuRasterScratch,
) -> (u32, u32, Vec<u8>) {
    let max_d = dims[0].max(dims[1]).max(dims[2]).max(0.5);
    let scene = StageScene {
        environment: studio_env([14, 14, 17], [255, 255, 255], [210, 214, 224], -36.0),
        actors: Vec::new(),
        props: vec![PropEntity {
            id: "p".into(),
            name: String::new(),
            shape,
            dimensions: dims,
            color_index: 0,
            transform: Transform3D::default(),
            ..Default::default()
        }],
        cameras: Vec::new(),
        director_view: OrbitCamera {
            target: [0.0, dims[1] * 0.48, 0.0],
            yaw_deg: 34.0,
            pitch_deg: 26.0,
            distance: max_d * 2.55,
            fov_deg: 40.0,
        },
        ..Default::default()
    };
    render_thumb(
        &scene,
        &RenderOptions {
            width: 88,
            height: 68,
            frame: 0,
            camera_id: None,
            use_director_view: true,
            selected_id: None,
            show_grid: false,
            show_overlays: false,
            show_cameras: false,
            low_lod: true,
        },
        scratch,
    )
}

fn render_camera_raw(preset_id: &str, scratch: &mut CpuRasterScratch) -> (u32, u32, Vec<u8>) {
    let preset = cameras().iter().find(|c| c.id == preset_id);
    if preset.is_some_and(|p| p.dynamic) {
        return render_dynamic_motion_raw(preset_id, scratch);
    }
    let (pos, tgt, fov) = preset.map_or(([0.0, 1.5, 3.4], [0.0, 1.1, 0.0], 44.0), |p| {
        (p.position, p.target, p.fov_deg)
    });
    let mut env = studio_env([11, 18, 28], [108, 214, 255], [255, 162, 92], -46.0);
    env.ground_visible = true;
    env.ground_color = [26, 36, 46];
    env.ground_opacity = 0.62;
    let mut cam = CameraEntity::default();
    cam.id = "cam".into();
    cam.position = pos;
    cam.target = tgt;
    cam.fov_deg = fov;
    if preset_id == "dutch_angle" {
        cam.roll_deg = 16.0;
    }
    let scene = StageScene {
        environment: env,
        actors: vec![ActorEntity {
            id: "a".into(),
            name: String::new(),
            preset: ActorPreset::AdultMale,
            color_index: 1,
            transform: Transform3D::default(),
            pose: preset_pose_state("stand"),
            ..Default::default()
        }],
        props: Vec::new(),
        cameras: vec![cam],
        active_camera_id: Some("cam".into()),
        ..Default::default()
    };
    render_thumb(
        &scene,
        &RenderOptions {
            width: 88,
            height: 66,
            frame: 0,
            camera_id: Some("cam".into()),
            use_director_view: false,
            selected_id: None,
            show_grid: false,
            show_overlays: false,
            show_cameras: false,
            low_lod: true,
        },
        scratch,
    )
}

fn render_dynamic_motion_raw(
    preset_id: &str,
    scratch: &mut CpuRasterScratch,
) -> (u32, u32, Vec<u8>) {
    let mut env = studio_env([14, 14, 16], [244, 246, 250], [164, 168, 178], -36.0);
    env.ground_visible = true;
    env.ground_color = [32, 33, 36];
    env.ground_opacity = 0.48;
    let (yaw, pitch, dist) = match preset_id {
        "motion_orbit_360" | "motion_orbit_180" | "motion_spiral_up" => (32.0, 34.0, 9.8),
        "motion_crane_up" | "motion_crane_down" | "motion_tilt_up" | "motion_tilt_down" => {
            (58.0, 16.0, 8.2)
        }
        "motion_push_in" | "motion_pull_out" | "motion_dolly_zoom" => (46.0, 22.0, 8.6),
        "motion_pan_left" | "motion_pan_right" => (18.0, 28.0, 7.6),
        _ => (34.0, 22.0, 8.2),
    };
    let mut scene = StageScene {
        environment: env,
        actors: vec![ActorEntity {
            id: "a".into(),
            name: String::new(),
            preset: ActorPreset::AdultMale,
            color_index: 5,
            transform: Transform3D::default(),
            pose: preset_pose_state("stand"),
            ..Default::default()
        }],
        props: Vec::new(),
        cameras: vec![CameraEntity {
            id: "cam".into(),
            name: "机位".into(),
            ..Default::default()
        }],
        active_camera_id: Some("cam".into()),
        director_view: OrbitCamera {
            target: [0.0, 1.15, 0.4],
            yaw_deg: yaw,
            pitch_deg: pitch,
            distance: dist,
            fov_deg: 44.0,
        },
        ..Default::default()
    };
    let _ = apply_ops(
        &mut scene,
        &[StageOp::ApplyCameraPreset {
            camera_id: Some("cam".into()),
            preset_id: preset_id.into(),
            focus_actor: None,
        }],
        false,
    );
    let empty = HashMap::new();
    let meta = render_frame_into(
        &scene,
        &RenderOptions {
            width: 88,
            height: 62,
            frame: 18,
            camera_id: None,
            use_director_view: true,
            selected_id: None,
            show_grid: false,
            show_overlays: false,
            show_cameras: true,
            low_lod: true,
        },
        &empty,
        None,
        scratch,
        false,
        false,
    );
    let vp = meta.proj.mul_mat4(meta.view);
    let (w, h) = (meta.width, meta.height);
    let mut buf = scratch.color.clone();

    // Build screen-space directional trajectory arrows (crisp Jimeng monochrome studio look)
    let mut pts_3d: Vec<Vec3> = Vec::new();
    let mut is_target_sweep = false;
    if let Some(traj) = scene.trajectories.first()
        && traj.points.len() >= 2
    {
        let steps = 28;
        for i in 0..=steps {
            let u = i as f32 / steps as f32;
            pts_3d.push(sample_spline(&traj.points, traj.closed, u).0);
        }
    } else if let Some(tr) = scene.timeline.tracks.first()
        && tr.keyframes.len() >= 2
    {
        is_target_sweep = true;
        let a = Vec3::from_array(tr.keyframes[0].value);
        let b = Vec3::from_array(tr.keyframes[tr.keyframes.len() - 1].value);
        for i in 0..=14 {
            let u = i as f32 / 14.0;
            pts_3d.push(a + (b - a) * u);
        }
    }
    let arrow_col = if is_target_sweep {
        [244, 212, 140]
    } else {
        [232, 236, 244]
    };
    let mut screen_pts: Vec<[f32; 2]> = Vec::new();
    for p in pts_3d {
        if let Some(sp) = vp.project_point(p, w as f32, h as f32) {
            screen_pts.push([sp[0], sp[1]]);
        }
    }
    for seg in screen_pts.windows(2) {
        draw_thick_line(&mut buf, w, h, seg[0], seg[1], arrow_col, 1);
    }
    if let Some(&first) = screen_pts.first() {
        draw_dot(&mut buf, w, h, first, 2, [240, 248, 255]);
    }
    if screen_pts.len() >= 2 {
        let end = screen_pts[screen_pts.len() - 1];
        let prev = screen_pts[screen_pts.len() - 2];
        let dx = end[0] - prev[0];
        let dy = end[1] - prev[1];
        let len = dx.hypot(dy);
        if len > 0.5 {
            let ux = dx / len;
            let uy = dy / len;
            let left = [end[0] - ux * 6.0 - uy * 3.5, end[1] - uy * 6.0 + ux * 3.5];
            let right = [end[0] - ux * 6.0 + uy * 3.5, end[1] - uy * 6.0 - ux * 3.5];
            draw_thick_line(&mut buf, w, h, end, left, arrow_col, 1);
            draw_thick_line(&mut buf, w, h, end, right, arrow_col, 1);
        }
    }
    (w, h, buf)
}

fn draw_thick_line(buf: &mut [u8], w: u32, h: u32, a: [f32; 2], b: [f32; 2], col: [u8; 3], r: i32) {
    let (wi, hi) = (w as i32, h as i32);
    let steps = (b[0] - a[0])
        .abs()
        .max((b[1] - a[1]).abs())
        .ceil()
        .min(200.0) as i32;
    let steps = steps.max(1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let cx = (a[0] + (b[0] - a[0]) * t).round() as i32;
        let cy = (a[1] + (b[1] - a[1]) * t).round() as i32;
        for dy in -r..=r {
            for dx in -r..=r {
                let x = cx + dx;
                let y = cy + dy;
                if x >= 0 && y >= 0 && x < wi && y < hi && dx * dx + dy * dy <= r * r + 1 {
                    let o = ((y as u32 * w + x as u32) * 4) as usize;
                    buf[o..o + 4].copy_from_slice(&[col[0], col[1], col[2], 255]);
                }
            }
        }
    }
}

fn draw_dot(buf: &mut [u8], w: u32, h: u32, center: [f32; 2], r: i32, col: [u8; 3]) {
    let (wi, hi) = (w as i32, h as i32);
    let cx = center[0].round() as i32;
    let cy = center[1].round() as i32;
    for dy in -r..=r {
        for dx in -r..=r {
            let x = cx + dx;
            let y = cy + dy;
            if x >= 0 && y >= 0 && x < wi && y < hi && dx * dx + dy * dy <= r * r {
                let o = ((y as u32 * w + x as u32) * 4) as usize;
                buf[o..o + 4].copy_from_slice(&[col[0], col[1], col[2], 255]);
            }
        }
    }
}

fn render_pose_raw(pose_id: &str, scratch: &mut CpuRasterScratch) -> (u32, u32, Vec<u8>) {
    let mut env = studio_env([26, 28, 32], [255, 255, 255], [220, 224, 236], -28.0);
    env.ground_visible = true;
    env.shadows_enabled = true;
    env.ground_color = [56, 58, 64];
    env.ground_opacity = 0.72;
    env.exposure = 1.48;
    let scene = StageScene {
        environment: env,
        actors: vec![ActorEntity {
            id: "a".into(),
            name: String::new(),
            preset: ActorPreset::AdultMale,
            color_index: 5,
            transform: Transform3D::default(),
            pose: preset_pose_state(pose_id),
            ..Default::default()
        }],
        props: Vec::new(),
        cameras: Vec::new(),
        director_view: OrbitCamera {
            target: [0.0, 0.90, 0.0],
            yaw_deg: 22.0,
            pitch_deg: 16.0,
            distance: 2.75,
            fov_deg: 42.0,
        },
        ..Default::default()
    };
    render_thumb(
        &scene,
        &RenderOptions {
            width: 156,
            height: 130,
            frame: 0,
            camera_id: None,
            use_director_view: true,
            selected_id: None,
            show_grid: false,
            show_overlays: false,
            show_cameras: false,
            low_lod: false,
        },
        scratch,
    )
}

fn render_action_raw(action_id: &str, scratch: &mut CpuRasterScratch) -> (u32, u32, Vec<u8>) {
    let mut env = studio_env([26, 28, 32], [255, 255, 255], [220, 224, 236], -28.0);
    env.ground_visible = true;
    env.shadows_enabled = true;
    env.ground_color = [56, 58, 64];
    env.ground_opacity = 0.72;
    env.exposure = 1.48;
    let mut timeline = StageTimeline::default();
    timeline.action_clips.push(ActionClip {
        id: "c1".into(),
        actor_id: "a".into(),
        action_id: action_id.into(),
        start_frame: 0,
        end_frame: 60,
        speed: 1.0,
        loops: true,
    });
    let scene = StageScene {
        environment: env,
        actors: vec![ActorEntity {
            id: "a".into(),
            name: String::new(),
            preset: ActorPreset::AdultMale,
            color_index: 5,
            transform: Transform3D::default(),
            pose: preset_pose_state("stand"),
            ..Default::default()
        }],
        props: Vec::new(),
        cameras: Vec::new(),
        timeline,
        director_view: OrbitCamera {
            target: [0.0, 0.90, 0.0],
            yaw_deg: 24.0,
            pitch_deg: 18.0,
            distance: 2.78,
            fov_deg: 42.0,
        },
        ..Default::default()
    };
    render_thumb(
        &scene,
        &RenderOptions {
            width: 156,
            height: 130,
            frame: 14,
            camera_id: None,
            use_director_view: true,
            selected_id: None,
            show_grid: false,
            show_overlays: false,
            show_cameras: false,
            low_lod: false,
        },
        scratch,
    )
}
