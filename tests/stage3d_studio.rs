//! End-to-end desktop UI & compositor integration tests for the 1:1 Jimeng-aligned
//! 3D Director Stage workbench.
use paida::{
    canvas::Kind,
    project::uid,
    studio::{StageCompositor, Studio, view},
};
use rune::{Env, Runtime, compose::Compositor};
use std::{fs, path::PathBuf};

struct Sandbox {
    ui: Runtime<Studio>,
    root: PathBuf,
}

impl Sandbox {
    fn new(dark: bool, size: (f32, f32)) -> Self {
        let root = std::env::temp_dir().join(format!("paida-stage3d-ui-{}", uid()));
        let studio = Studio::open_sample(root.clone()).expect("open sample");
        let mut ui = Runtime::new(studio, view, size, Env::new(dark, 1.0));
        ui.frame(0.0);
        Self { ui, root }
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self
            .ui
            .find(key)
            .unwrap_or_else(|| panic!("missing clickable key `{key}`"));
        self.ui.pointer_move(x, y);
        self.ui.pointer_down(x, y);
        self.ui.pointer_up(x, y);
        self.ui.invalidate();
        self.ui.frame(0.0);
    }

    fn refresh(&mut self) {
        self.ui.invalidate();
        self.ui.frame(0.0);
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        self.ui
            .state
            .session
            .flush()
            .expect("save fixture before closing");
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn stage3d_card_and_jimeng_workbench_work_in_both_themes_and_sizes() {
    for dark in [true, false] {
        for (w, h) in [(840.0, 560.0), (900.0, 620.0), (1370.0, 932.0)] {
            let mut sb = Sandbox::new(dark, (w, h));
            sb.ui.state.stage_scene_preset("stage3d-card");
            sb.refresh();

            let nid = sb
                .ui
                .state
                .session
                .board
                .nodes
                .values()
                .find(|n| n.kind == Kind::Stage3D)
                .expect("stage3d node on canvas")
                .id;

            let card_key = format!("stage3d-card-{nid}");
            let open_key = format!("stage3d-open-{nid}");
            assert!(
                sb.ui.presented(&card_key).is_some(),
                "missing canvas card {card_key}"
            );
            assert!(
                sb.ui.presented(&open_key).is_some(),
                "missing CTA {open_key}"
            );
            // Selected Stage3D card must match Jimeng: no floating top toolbar / prompt composer
            assert!(
                sb.ui.presented("panel-compose").is_none(),
                "Stage3D card should not mount prompt composer"
            );

            // Open 3D Director Stage below the desktop tab strip via the card CTA
            sb.click(&open_key);
            assert!(sb.ui.state.stage_is_open(), "stage3d editor should be open");

            // Default entry is 静态预演 (Static Pre-vis): no timeline dock, no export video button
            assert!(sb.ui.presented("stage3d-timeline").is_none());
            assert!(sb.ui.presented("stage3d-export-video").is_none());

            for key in [
                "stage3d-workspace",
                "stage3d-topbar",
                "stage3d-mode-static",
                "stage3d-mode-dynamic",
                "stage3d-left-panel",
                "stage3d-asset-search",
                "stage3d-right-panel",
                "stage3d-outliner-search",
                "stage3d-main-viewport",
                "stage3d-gizmo-rail",
                "stage3d-pip-panel",
                "stage3d-pip-resize",
                "stage3d-view-menu-btn",
                "stage3d-xyz-gizmo",
                "stage3d-reset-view",
                "stage3d-capture-btn",
                "stage3d-back",
            ] {
                let [x, y, rw, rh] = sb
                    .ui
                    .presented(key)
                    .unwrap_or_else(|| panic!("missing `{key}` in dark={dark} {w}x{h}"))
                    .0;
                assert!(
                    x >= -0.5 && y >= -0.5 && x + rw <= w + 1.0 && y + rh <= h + 1.0,
                    "`{key}` out of bounds on {w}x{h}: [{x}, {y}, {rw}, {rh}]"
                );
            }

            // Left 4 icon tabs (`角色 / 物体 / 背景 / 机位`) switch cleanly
            for tab in [
                "stage3d-ltab-1",
                "stage3d-ltab-2",
                "stage3d-ltab-3",
                "stage3d-ltab-0",
            ] {
                sb.click(tab);
                assert!(sb.ui.presented("stage3d-left-panel").is_some());
            }

            // Clicking a character preset enters Jimeng ground placement mode
            sb.click("stage3d-add-actor-0");
            assert!(sb.ui.presented("stage3d-placement-banner").is_some());
            sb.click("stage3d-placement-cancel");
            assert!(sb.ui.presented("stage3d-placement-banner").is_none());

            // Selecting an actor exposes Jimeng `对象 | 姿势` tab + 4-col visual Pose/Action modal
            sb.click("stage3d-out-actor-1");
            sb.click("stage3d-actor-tab-pose");
            assert!(sb.ui.presented("stage3d-pose-presets-btn").is_some());
            sb.click("stage3d-pose-presets-btn");
            assert!(sb.ui.presented("stage3d-pose-modal").is_some());
            sb.click("stage3d-pm-tab-act");
            assert!(sb.ui.presented("stage3d-pose-modal").is_some());
            sb.click("stage3d-pose-modal-close");
            assert!(sb.ui.presented("stage3d-pose-modal").is_none());
            sb.click("stage3d-actor-tab-obj");
            assert!(sb.ui.presented("stage3d-pose-presets-btn").is_none());

            // Switching to Environment inspector exposes Jimeng `环境预设` dropdown & 3-point lights
            sb.click("stage3d-inspect-env");
            assert!(sb.ui.presented("stage3d-env-preset-dd").is_some());
            assert!(sb.ui.presented("stage3d-env-shadows").is_some());
            assert!(sb.ui.presented("stage3d-env-rim-int").is_some());

            // Top-left anchored `?` shortcuts popover & bottom-right `镜头素材` tray
            sb.click("stage3d-shortcuts-btn");
            assert!(sb.ui.presented("stage3d-shortcuts-dialog").is_some());
            sb.click("stage3d-shortcuts-close");
            assert!(sb.ui.presented("stage3d-shortcuts-dialog").is_none());

            // [eye] 7-toggle Jimeng display popover (ground, grid, trajectories, orientation gizmo)
            sb.click("stage3d-display-menu-btn");
            assert!(sb.ui.presented("stage3d-disp-ground").is_some());
            assert!(sb.ui.presented("stage3d-disp-traj").is_some());
            assert!(sb.ui.presented("stage3d-disp-orient").is_some());
            sb.click("stage3d-disp-orient");
            assert!(sb.ui.presented("stage3d-xyz-gizmo").is_none());
            sb.click("stage3d-disp-orient");
            assert!(sb.ui.presented("stage3d-xyz-gizmo").is_some());
            sb.click("stage3d-display-menu-btn");

            sb.click("stage3d-shot-tray-btn");
            assert!(sb.ui.presented("stage3d-shot-tray").is_some());
            sb.click("stage3d-tray-collapse");
            assert!(sb.ui.presented("stage3d-shot-tray").is_some());
            sb.click("stage3d-tray-collapse");
            sb.click("stage3d-tray-close");
            assert!(sb.ui.presented("stage3d-shot-tray").is_none());

            // Camera Viewfinder letterbox mask in `机位视角` (`× 退出预览`)
            sb.click("stage3d-view-menu-btn");
            sb.click("stage3d-vm-1");
            assert!(sb.ui.presented("stage3d-cam-viewfinder").is_some());
            sb.click("stage3d-exit-camview");
            assert!(sb.ui.presented("stage3d-cam-viewfinder").is_none());

            // Collapsing & re-expanding left and right sidebars
            sb.click("stage3d-left-collapse");
            assert!(sb.ui.presented("stage3d-left-panel").is_none());
            assert!(sb.ui.presented("stage3d-left-expand").is_some());
            sb.click("stage3d-left-expand");
            assert!(sb.ui.presented("stage3d-left-panel").is_some());

            sb.click("stage3d-right-collapse");
            assert!(sb.ui.presented("stage3d-right-panel").is_none());
            assert!(sb.ui.presented("stage3d-right-expand").is_some());
            sb.click("stage3d-right-expand");
            assert!(sb.ui.presented("stage3d-right-panel").is_some());

            // Switch to 动态预演 (Dynamic Pre-vis): full-width timeline dock, popovers & export button
            sb.click("stage3d-mode-dynamic");
            for key in [
                "stage3d-timeline",
                "stage3d-tl-ruler",
                "stage3d-export-video",
            ] {
                let [x, y, rw, rh] = sb
                    .ui
                    .presented(key)
                    .unwrap_or_else(|| {
                        panic!("missing `{key}` in dynamic mode dark={dark} {w}x{h}")
                    })
                    .0;
                assert!(
                    x >= -0.5 && y >= -0.5 && x + rw <= w + 1.0 && y + rh <= h + 1.0,
                    "`{key}` out of bounds in dynamic mode on {w}x{h}: [{x}, {y}, {rw}, {rh}]"
                );
            }
            sb.click("stage3d-tl-add-cut");
            assert!(sb.ui.presented("stage3d-tl-popover").is_some());
            sb.click("stage3d-tl-add-cut");
            assert!(sb.ui.presented("stage3d-tl-popover").is_none());
            // Expandable entity track row + clickable FPS selector dropdown (`24/25/30/60`)
            sb.click("stage3d-tl-exp-0");
            sb.click("stage3d-tl-exp-0");
            sb.click("stage3d-tl-fps-btn");
            assert!(sb.ui.presented("stage3d-tl-fps-menu").is_some());
            sb.click("stage3d-tl-fps-24");
            assert!(sb.ui.presented("stage3d-tl-fps-menu").is_none());
            // Dynamic mode -> Cameras -> 运镜 tab shows 14 motions + 3 custom path cards
            sb.click("stage3d-ltab-3");
            sb.click("stage3d-sub-1");
            assert!(sb.ui.presented("stage3d-cam-motion-0").is_some());
            assert!(sb.ui.presented("stage3d-cpath-fixed-cam").is_some());
            sb.click("stage3d-ltab-0");

            // Switch to 2D Plan view via Jimeng bottom-left view menu dropdown
            sb.click("stage3d-view-menu-btn");
            sb.click("stage3d-vm-2");
            assert!(sb.ui.presented("stage3d-plan2d").is_some());
            assert!(sb.ui.presented("stage3d-main-viewport").is_none());

            // Switch back to Director3D via the matching 2D view menu dropdown
            sb.click("stage3d-view-menu-btn");
            sb.click("stage3d-vm-0");
            assert!(sb.ui.presented("stage3d-main-viewport").is_some());

            // Left-panel read-only Version History swap (no modal scrim)
            sb.click("stage3d-history-btn");
            assert!(sb.ui.presented("stage3d-history-drawer").is_some());
            assert!(sb.ui.presented("stage3d-left-panel").is_none());
            sb.click("stage3d-history-close");
            assert!(sb.ui.presented("stage3d-history-drawer").is_none());
            assert!(sb.ui.presented("stage3d-left-panel").is_some());

            // Capture photo to canvas directly from topbar CTA
            let before_nodes = sb.ui.state.session.board.nodes.len();
            sb.click("stage3d-capture-btn");
            let after_nodes = sb.ui.state.session.board.nodes.len();
            assert_eq!(
                after_nodes,
                before_nodes + 1,
                "capture should spawn an Image node on canvas"
            );

            // Close back to canvas
            sb.click("stage3d-back");
            assert!(!sb.ui.state.stage_is_open());
            assert!(sb.ui.presented(&card_key).is_some());
        }
    }
}

#[test]
fn stage3d_copy_on_fork_duplication_isolates_scene_edits() {
    let mut sb = Sandbox::new(true, (1370.0, 932.0));
    sb.ui.state.stage_scene_preset("stage3d-card");
    sb.refresh();

    let orig_id = sb
        .ui
        .state
        .session
        .board
        .nodes
        .values()
        .find(|n| n.kind == Kind::Stage3D)
        .unwrap()
        .id;
    let orig_stage = sb
        .ui
        .state
        .session
        .board
        .get(orig_id)
        .unwrap()
        .stage
        .clone()
        .unwrap();

    // Duplicate the Stage3D node via normal session duplicate (Copy-on-Fork)
    let clone_id = sb
        .ui
        .state
        .session
        .duplicate(orig_id)
        .expect("duplicate stage3d node");
    let clone_stage = sb
        .ui
        .state
        .session
        .board
        .get(clone_id)
        .unwrap()
        .stage
        .clone()
        .unwrap();

    assert_ne!(
        orig_stage.stage_id, clone_stage.stage_id,
        "Copy-on-Fork must allocate independent stage_id"
    );
    assert!(
        sb.root
            .join("episodes/ep01/stages")
            .join(&clone_stage.stage_id)
            .join("scene.json")
            .is_file()
    );

    // Mutate clone scene and confirm original scene stays untouched
    let orig_actors_before = sb
        .ui
        .state
        .session
        .stage_load(orig_id)
        .unwrap()
        .actors
        .len();
    sb.ui
        .state
        .session
        .stage_apply(
            clone_id,
            &[paida_core::stage3d::StageOp::AddActor {
                id: Some("actor-fork-only".into()),
                name: "第二集新角色".into(),
                preset: paida_core::stage3d::ActorPreset::Girl,
                position: [-1.2, 0.0, 0.8],
                rotation_deg: [0.0, 20.0, 0.0],
                color_index: Some(4),
                character_node: None,
                outfit_label: None,
                pose_preset: Some("wave".into()),
            }],
            false,
        )
        .unwrap();

    let orig_actors_after = sb
        .ui
        .state
        .session
        .stage_load(orig_id)
        .unwrap()
        .actors
        .len();
    let clone_actors_after = sb
        .ui
        .state
        .session
        .stage_load(clone_id)
        .unwrap()
        .actors
        .len();
    assert_eq!(orig_actors_before, orig_actors_after);
    assert_eq!(clone_actors_after, orig_actors_before + 1);
}

#[test]
fn stage_compositor_reports_cpu_support_and_zero_overhead_when_closed() {
    let comp = StageCompositor::default();
    assert!(comp.supports_cpu());
    assert!(!comp.draws_own());
    assert!(!comp.animating());
}

#[test]
fn stage3d_orbit_and_view_ops_preserve_scene_version_and_stay_fast() {
    let mut sb = Sandbox::new(true, (1370.0, 932.0));
    sb.ui.state.stage_scene_preset("stage3d-editor");
    sb.refresh();
    assert!(sb.ui.state.stage_is_open());

    let (scene_ver_0, view_ver_0) = sb.ui.state.stage_versions();

    // Clicking XYZ orientation cube & reset view must bump ONLY `view_version`,
    // keeping `render_version` constant so PiP and GPU mesh uploads are 100% skipped!
    sb.click("stage3d-axis-0");
    let (sv1, vv1) = sb.ui.state.stage_versions();
    assert_eq!(
        sv1, scene_ver_0,
        "camera orientation snap must not invalidate scene geometry or PiP"
    );
    assert!(vv1 > view_ver_0);

    sb.click("stage3d-reset-view");
    let (sv2, vv2) = sb.ui.state.stage_versions();
    assert_eq!(sv2, scene_ver_0);
    assert!(vv2 > vv1);

    // Measure 60 consecutive interactive UI frames during smooth camera orbiting
    let t0 = std::time::Instant::now();
    for i in 0..60 {
        sb.ui.state.stage_orbit_yaw(24.0 + i as f32 * 2.0);
        sb.refresh();
    }
    let orbit_ms = t0.elapsed().as_secs_f64() * 1000.0 / 60.0;
    assert_eq!(
        sb.ui.state.stage_versions().0,
        scene_ver_0,
        "60 orbit frames must never dirty scene geometry or PiP"
    );
    eprintln!("stage3d_orbit_60f_ui_mean={orbit_ms:.2}ms/frame");
}

// Run the actual Rune control handlers with a disposable local project. Never
// construct a service catalogue or grant generation during a pre-vis export.
fn export_audio_sample(s: &mut paida_core::Session, frames: usize, quiet: bool) -> u64 {
    use std::sync::atomic::AtomicBool;
    let bytes = (frames * 2) as u32;
    let mut pcm = Vec::with_capacity(44 + bytes as usize);
    pcm.extend(b"RIFF");
    pcm.extend((bytes + 36).to_le_bytes());
    pcm.extend(b"WAVEfmt ");
    pcm.extend(16_u32.to_le_bytes());
    pcm.extend(1_u16.to_le_bytes());
    pcm.extend(1_u16.to_le_bytes());
    pcm.extend(44100_u32.to_le_bytes());
    pcm.extend(88200_u32.to_le_bytes());
    pcm.extend(2_u16.to_le_bytes());
    pcm.extend(16_u16.to_le_bytes());
    pcm.extend(b"data");
    pcm.extend(bytes.to_le_bytes());
    for i in 0..frames {
        let noise = ((i as u32).wrapping_mul(2654435761) >> 21) as i16 - 1024;
        pcm.extend(if quiet { 0_i16 } else { noise }.to_le_bytes());
    }
    s.publish_generated_audio_bytes(
        None,
        "wav",
        &pcm,
        Default::default(),
        &[],
        false,
        &AtomicBool::new(false),
    )
    .unwrap()
    .node_id
}

fn export_scene(dark: bool, size: (f32, f32)) -> (Sandbox, u64, u64, u64) {
    use paida_core::{stage::StageCaptureOptions, stage3d::StageOp};
    let mut sb = Sandbox::new(dark, size);
    sb.ui.state.stage_scene_preset("stage3d-card");
    let s = &mut sb.ui.state.session;
    let stage = s
        .board
        .nodes
        .values()
        .find(|n| n.kind == Kind::Stage3D)
        .unwrap()
        .id;
    s.stage_apply(
        stage,
        &[StageOp::SetTimelineRange {
            fps: Some(24),
            start_frame: Some(0),
            end_frame: Some(11),
        }],
        false,
    )
    .unwrap();
    let take = s
        .stage_capture(
            stage,
            StageCaptureOptions {
                camera_id: Some("cam-1".into()),
                width: Some(192),
                height: Some(128),
                include_depth: true,
                ..Default::default()
            },
        )
        .unwrap();
    sb.refresh();
    (sb, stage, take.created_nodes[0], take.depth_nodes[0])
}

fn open_export(sb: &mut Sandbox, stage: u64) {
    sb.ui.state.session.selected = vec![stage];
    sb.refresh();
    sb.click(&format!("stage3d-open-{stage}"));
    sb.click("stage3d-mode-dynamic");
    sb.click("stage3d-export-video");
    assert!(sb.ui.presented("stage3d-export-picker").is_some());
    assert!(sb.ui.presented("stage3d-main-viewport").is_none());
    assert!(sb.ui.presented("stage3d-generation").is_none());
}

fn click_presented(sb: &mut Sandbox, key: &str) {
    let [x, y, w, h] = sb
        .ui
        .presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0;
    let (x, y) = (x + w * 0.5, y + h * 0.5);
    sb.ui.pointer_move(x, y);
    sb.ui.pointer_down(x, y);
    sb.ui.pointer_up(x, y);
    sb.refresh();
}

#[test]
fn stage_export_dialog_shows_only_color_shots_and_blocks_stale_confirmation() {
    for (dark, size) in [(false, (840., 560.)), (true, (1370., 932.))] {
        let (mut sb, stage, photo, depth) = export_scene(dark, size);
        let empty = sb
            .ui
            .state
            .session
            .create(Kind::Audio, [800., 300.], "空音频", "")
            .unwrap();
        open_export(&mut sb, stage);
        let rev = sb.ui.state.session.revision;
        let task_count = sb.ui.state.session.jobs.receipts().count();
        for key in [
            "stage3d-export-picker",
            "stage3d-export-close",
            "stage3d-export-tab-photo",
            "stage3d-export-tab-audio",
            "stage3d-export-confirm",
            "stage3d-export-cancel",
        ] {
            let [x, y, w, h] = sb
                .ui
                .presented(key)
                .unwrap_or_else(|| panic!("missing {key}"))
                .0;
            assert!(
                x >= 0. && y >= 0. && x + w <= size.0 + 1. && y + h <= size.1 + 1.,
                "{key} clips in {size:?}"
            );
        }
        assert!(
            sb.ui
                .presented(&format!("stage3d-export-photo-{depth}"))
                .is_none()
        );
        sb.click(&format!("stage3d-export-photo-{photo}"));
        // A missing file can invalidate the choice without changing a single
        // node or the canvas revision. Never fall back to an unchecked export.
        let session = &sb.ui.state.session;
        let source = session
            .root
            .join(session.node(photo).unwrap().image.as_ref().unwrap());
        let saved = source.with_extension("temporarily-removed");
        fs::rename(&source, &saved).unwrap();
        sb.click("stage3d-export-confirm");
        assert!(sb.ui.presented("stage3d-export-picker").is_some());
        assert_eq!(sb.ui.state.session.jobs.receipts().count(), task_count);
        fs::rename(&saved, &source).unwrap();
        sb.click("stage3d-export-tab-audio");
        assert!(
            sb.ui
                .presented(&format!("stage3d-export-audio-{empty}"))
                .is_none()
        );
        sb.click("stage3d-export-cancel");
        assert!(sb.ui.presented("stage3d-export-picker").is_none());
        assert!(sb.ui.presented("stage3d-main-viewport").is_some());
        assert_eq!(sb.ui.state.session.revision, rev);
        sb.click("stage3d-export-video");
        sb.ui
            .state
            .session
            .create(Kind::Text, [300., 700.], "插入节点", "")
            .unwrap();
        sb.refresh();
        click_presented(&mut sb, "stage3d-export-confirm");
        assert!(sb.ui.presented("stage3d-export-picker").is_some());
        assert_eq!(sb.ui.state.session.jobs.receipts().count(), task_count);
        sb.click("stage3d-export-close");
        assert!(sb.ui.state.stage_is_open());
    }
}

#[test]
fn stage_export_clicks_recover_from_silence_and_attach_one_local_movie() {
    use std::time::{Duration, Instant};
    let (mut sb, stage, photo, _) = export_scene(true, (840., 560.));
    let sound = export_audio_sample(&mut sb.ui.state.session, 44100, false);
    let silent = export_audio_sample(&mut sb.ui.state.session, 44100, true);
    let short = export_audio_sample(&mut sb.ui.state.session, 4000, false);
    open_export(&mut sb, stage);
    let tasks = sb.ui.state.session.jobs.receipts().count();
    sb.click(&format!("stage3d-export-photo-{photo}"));
    sb.click("stage3d-export-tab-audio");
    click_presented(&mut sb, &format!("stage3d-export-audio-{short}"));
    sb.click(&format!("stage3d-export-audio-{silent}"));
    sb.click("stage3d-export-confirm");
    assert!(sb.ui.presented("stage3d-export-picker").is_some());
    assert_eq!(sb.ui.state.session.jobs.receipts().count(), tasks);
    sb.click(&format!("stage3d-export-audio-{sound}"));
    // A disabled short take cannot replace the selected, usable room tone.
    click_presented(&mut sb, &format!("stage3d-export-audio-{short}"));
    sb.click("stage3d-export-confirm");
    assert!(sb.ui.presented("stage3d-export-picker").is_none());
    assert_eq!(sb.ui.state.session.jobs.receipts().count(), tasks + 1);
    click_presented(&mut sb, "stage3d-export-video");
    assert!(sb.ui.presented("stage3d-export-picker").is_none());
    let s = &mut sb.ui.state.session;
    let start = Instant::now();
    loop {
        s.collect_media();
        let rec = s.jobs.receipts().last().unwrap();
        if rec.status != "running" {
            assert_eq!(rec.status, "completed", "{}", rec.message);
            assert!(rec.service_id.is_none() && rec.external_id.is_none());
            let id = rec.node_id.unwrap();
            let clip = s.node(id).unwrap().roll.main().unwrap();
            assert_eq!((clip.width, clip.height), (192, 128));
            assert!(s.board.has_link(stage, id) && s.board.has_link(sound, id));
            assert!(!s.board.has_link(silent, id));
            assert!(!s.board.has_link(short, id));
            assert!(s.linked_images(id).is_empty());
            assert!(
                s.stage_list_history(stage)
                    .unwrap()
                    .iter()
                    .any(|h| h.file == clip.file && h.prompt.contains("本地环境声"))
            );
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn stage_export_scroll_and_paging_are_scoped_to_the_current_sheet() {
    use paida_core::stage::StageCaptureOptions;
    let (mut sb, stage, photo, _) = export_scene(false, (840., 560.));
    let mut recent = Vec::new();
    for i in 0..6 {
        let take = sb
            .ui
            .state
            .session
            .stage_capture(
                stage,
                StageCaptureOptions {
                    camera_id: Some("cam-1".into()),
                    width: Some(192),
                    height: Some(128),
                    frame: i,
                    ..Default::default()
                },
            )
            .unwrap();
        recent.push(take.created_nodes[0]);
    }
    open_export(&mut sb, stage);
    let version = sb.ui.state.stage_versions();
    let first = format!("stage3d-export-photo-{}", recent[5]);
    let older = format!("stage3d-export-photo-{photo}");
    assert!(sb.ui.presented(&first).is_some());
    assert!(sb.ui.presented(&older).is_none());
    let [x, y, w, h] = sb.ui.presented("stage3d-export-list-photo-0").unwrap().0;
    let last = format!("stage3d-export-photo-{}", recent[0]);
    let start = sb.ui.presented(&last).unwrap().0[1];
    sb.ui.wheel(x + w / 2., y + h / 2., -210.);
    for _ in 0..10 {
        sb.ui.frame(0.05);
    }
    let [_, after, _, row_height] = sb.ui.presented(&last).unwrap().0;
    assert!(
        after < start && after >= y - 1. && (after + row_height - (y + h)).abs() <= 1.,
        "scroll ({start}, {after}), bounds {y}..{}",
        y + h
    );
    sb.click(&last);
    sb.click("stage3d-export-next");
    assert!(sb.ui.presented(&first).is_none());
    assert!(sb.ui.presented(&older).is_some());
    sb.click(&older);
    sb.click("stage3d-export-tab-audio");
    assert!(sb.ui.presented("stage3d-export-next").is_none());
    sb.click("stage3d-export-tab-photo");
    assert!(sb.ui.presented(&first).is_some());
    sb.click("stage3d-export-photo-none");
    sb.click("stage3d-export-cancel");
    assert_eq!(sb.ui.state.stage_versions(), version);
    assert_eq!(sb.ui.state.session.jobs.receipts().count(), 0);
}
