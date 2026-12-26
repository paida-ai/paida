use paida_core::{
    Session,
    project::uid,
    stage::StageCaptureOptions,
    stage3d::{GeometrySource, PropShape, StageOp, glb::encode_minimal_glb, mesh::build_prop_mesh},
};
use std::{fs, path::PathBuf, thread, time::Duration};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn duplicate_project_with_a_model_referenced_only_by_an_earlier_shot() {
    let root = Scratch(std::env::temp_dir().join(format!("paida-snapshot-audit-{}", uid())));
    let source = root.0.join("original");
    let copies = root.0.join("copies");
    fs::create_dir_all(&source).unwrap();
    fs::create_dir_all(&copies).unwrap();
    let mut session = Session::open(source).unwrap();
    let id = session
        .stage_create([0.0, 0.0], Some("办公室"), Some("office"))
        .unwrap();
    let dimensions = [1.6, 0.8, 0.5];
    let mesh = build_prop_mesh(PropShape::Box, dimensions, [0.8, 0.2, 0.1, 1.0]);
    let asset = session
        .stage_import_model_bytes("办公桌", &encode_minimal_glb(&mesh))
        .unwrap();
    let prop = StageOp::AddProp {
        id: Some("shot-desk".into()),
        name: "道具".into(),
        shape: PropShape::GlbModel,
        dimensions: Some(dimensions),
        position: [0.0; 3],
        rotation_deg: [0.0; 3],
        source: GeometrySource::Manual,
        model_asset: Some(asset.file.clone()),
        material_node: None,
        material_label: None,
    };
    session.stage_apply(id, &[prop], false).unwrap();
    let cap = session
        .stage_capture(
            id,
            StageCaptureOptions {
                frame: 0,
                width: Some(320),
                height: Some(180),
                ..Default::default()
            },
        )
        .unwrap();
    session
        .stage_apply(
            id,
            &[StageOp::RemoveProp {
                id: "shot-desk".into(),
            }],
            false,
        )
        .unwrap();
    assert!(session.root.join(&asset.file).is_file());
    assert!(
        !session
            .stage_load(id)
            .unwrap()
            .props
            .iter()
            .any(|p| p.id == "shot-desk")
    );
    session.copy_library = Some(copies);
    session.flush().unwrap();
    let task = session.duplicate_project(Some("独立副本".into())).unwrap();
    for _ in 0..200 {
        session.collect_media();
        if session
            .jobs
            .receipt(task)
            .is_some_and(|r| r.status != "running")
        {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(session.jobs.receipt(task).unwrap().status, "completed");
    let mut copy = Session::open(session.jobs.ready_projects.pop().unwrap()).unwrap();
    copy.stage_snapshot_restore(id, &cap.snapshot_id).unwrap();
    assert!(
        copy.stage_load(id)
            .unwrap()
            .props
            .iter()
            .any(|p| p.model_asset.as_ref() == Some(&asset.file))
    );
    let file_ok = copy.root.join(&asset.file).is_file();
    let registered = copy
        .stage_list_models()
        .unwrap()
        .iter()
        .any(|m| m.file == asset.file);
    eprintln!(
        "original model present = true, copy references model = true, copy file present = {file_ok}, registered = {registered}"
    );
    assert!(
        file_ok && registered,
        "Missing GLB in a restored snapshot after project duplication"
    );
}

#[test]
fn new_episode_forks_only_live_scenes_and_preserves_independent_history() {
    use paida_core::canvas::ProjectKind;
    let root = Scratch(std::env::temp_dir().join(format!("paida-3d-episodes-{}", uid())));
    let mut s = Session::create_project(&root.0, ProjectKind::Drama).unwrap();
    let main = s.board.active_canvas_id();
    let original = s
        .stage_create([0., 0.], Some("第一集"), Some("dialogue"))
        .unwrap();
    let snap = s.stage_snapshot_save(original, None, [0, 1]).unwrap();
    let original_scene = s.stage_load(original).unwrap();
    let second = s.create_canvas("第二集").unwrap();
    let fork = s.stage_fork(original, [50., 40.], None).unwrap();
    let fork_id = s.stage_load(fork).unwrap().id;
    assert_ne!(fork_id, original_scene.id);
    assert_eq!(s.board.inputs(fork), Vec::<u64>::new());
    let remove = StageOp::RemoveActor {
        id: "actor-2".into(),
    };
    s.stage_apply(fork, &[remove], false).unwrap();
    assert_eq!(s.stage_load(fork).unwrap().actors.len(), 1);
    s.switch_canvas(main).unwrap();
    assert_eq!(s.stage_load(original).unwrap(), original_scene);
    s.switch_canvas(second).unwrap();
    s.stage_snapshot_restore(fork, &snap.id).unwrap();
    assert_eq!(s.stage_load(fork).unwrap().id, fork_id);
    assert_eq!(s.stage_load(fork).unwrap().actors.len(), 2);
    assert!(s.undo());
    s.flush().unwrap();
    let path = s.root.clone();
    drop(s);
    let mut s = Session::open(path).unwrap();
    assert_eq!(s.stage_load(fork).unwrap().actors.len(), 1);
    s.switch_canvas(main).unwrap();
    assert_eq!(s.stage_load(original).unwrap(), original_scene);
    s.delete_canvas(second, "第二集").unwrap();
    assert!(s.stage_fork(fork, [0., 0.], None).is_err());
    assert_eq!(s.board.nodes.len(), 1);
}

#[test]
fn background_preview_attaches_to_the_page_that_requested_it() {
    use paida_core::{canvas::ProjectKind, stage::StageVideoOptions};
    if std::process::Command::new(paida_core::media::binary("ffmpeg"))
        .arg("-version")
        .output()
        .is_err()
    {
        eprintln!("no media encoder on this host");
        return;
    }
    let root = Scratch(std::env::temp_dir().join(format!("paida-3d-return-{}", uid())));
    let mut s = Session::create_project(&root.0, ProjectKind::Drama).unwrap();
    let main = s.board.active_canvas_id();
    let source = s.stage_create([0., 0.], None, Some("office")).unwrap();
    let render = s
        .stage_render_video(
            source,
            StageVideoOptions {
                width: Some(320),
                height: Some(180),
                end_frame: Some(8),
                ..Default::default()
            },
        )
        .unwrap();
    let second = s.create_canvas("片尾").unwrap();
    let marker = s
        .create(paida_core::canvas::Kind::Text, [20., 10.], "片尾字幕", "")
        .unwrap();
    for _ in 0..600 {
        s.collect_media();
        if s.jobs
            .receipt(render)
            .is_some_and(|r| r.status != "running")
        {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let receipt = s.jobs.receipt(render).unwrap();
    assert_eq!(receipt.status, "completed", "{receipt:?}");
    let video = receipt.node_id.unwrap();
    assert_eq!(s.board.active_canvas_id(), second);
    assert_eq!(s.selected, [marker]);
    assert_eq!(s.board.nodes.len(), 1);
    assert!(s.board.get(video).is_none());
    s.switch_canvas(main).unwrap();
    assert!(s.board.has_link(source, video));
    assert!(
        s.root
            .join(&s.node(video).unwrap().roll.main().unwrap().file)
            .is_file()
    );
    assert!(s.undo());
    assert!(s.board.get(video).is_none());
    assert!(s.redo());
    assert!(s.board.has_link(source, video));
}
