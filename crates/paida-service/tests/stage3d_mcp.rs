//! MCP/HTTP operation, permission matrix, and optimistic-revision tests for 3D Director Stage.
use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{Session, project::uid, stage3d::glb::encode_minimal_glb};
use paida_service::{
    Access, Permission, catalogue,
    dispatch::{Request, execute},
    host::{Reply, commit},
};
use serde_json::json;
use std::{fs, path::PathBuf};

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("paida-svc-stage-{tag}-{}", uid()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn guarded_stage_export_accepts_only_authorized_project_nodes() {
    let read = Access::default();
    let write = Access {
        write: true,
        ..Default::default()
    };
    let request = json!({
        "node_id": 1,
        "opening_node_id": 2,
        "ambience_node_id": 3,
        "start_frame": 0, "end_frame": 123, "fps": 24
    });
    let tool = "stage_render_video";
    assert!(Request::parse(read, tool, request.clone()).is_err());
    assert!(catalogue(read).iter().all(|spec| spec.name != tool));
    let spec = catalogue(write)
        .into_iter()
        .find(|s| s.name == tool)
        .unwrap();
    assert_eq!(spec.permission, Permission::Write);
    let fields = &spec.input_schema["properties"];
    assert!(fields["opening_node_id"].is_object() && fields["ambience_node_id"].is_object());
    Request::parse(write, tool, request.clone()).unwrap();
    Request::parse(write, tool, json!({"node_id": 1})).unwrap();
    for (key, value) in [
        ("opening_node_id", json!("poster.png")),
        ("ambience_node_id", json!(-1)),
        ("audio_path", json!("/private/office.wav")),
        ("file", json!("file:///private/shot.png")),
        ("service_id", json!("provider")),
        ("confirm", json!(true)),
    ] {
        let mut invalid = request.clone();
        invalid[key] = value;
        assert!(Request::parse(write, tool, invalid).is_err(), "{key}");
    }
    let dir = TempDir::new("guarded");
    let mut s = Session::open(dir.0.clone()).unwrap();
    let stage = s.stage_create([0., 0.], None, Some("dialogue")).unwrap();
    let before = s.revision;
    let mut stale = request;
    stale["node_id"] = json!(stage);
    stale["if_revision"] = json!(before + 1);
    let err = execute(&mut s, Request::parse(write, tool, stale).unwrap()).unwrap_err();
    assert!(err.contains("变化"), "{err}");
    assert_eq!(s.revision, before);
    assert!(s.stage_list_history(stage).unwrap().is_empty());
}

#[test]
fn local_recut_obeys_write_and_revision_and_rejects_paths_or_extra_filters() {
    let name = "video_recut";
    let write = Access {
        write: true,
        ..Default::default()
    };
    let args = json!({
        "node_id": 5, "take_id": 11, "ambience_node_id": 4, "fps": 24,
        "spans": [{"source_start": 0, "source_end": 6, "output_start": 0, "output_end": 7}]
    });
    for access in [
        Access::default(),
        Access {
            read_media: true,
            ..Default::default()
        },
        Access {
            allow_generation: true,
            ..Default::default()
        },
    ] {
        assert!(catalogue(access).iter().all(|s| s.name != name));
        assert!(Request::parse(access, name, args.clone()).is_err());
    }
    let spec = catalogue(write)
        .into_iter()
        .find(|s| s.name == name)
        .unwrap();
    assert_eq!(spec.permission, Permission::Write);
    assert!(spec.input_schema["properties"].get("source").is_none());
    Request::parse(write, name, args.clone()).unwrap();
    for key in [
        "file",
        "input",
        "filter_complex",
        "service_id",
        "confirm",
        "source",
    ] {
        let mut invalid = args.clone();
        invalid[key] = json!("not allowed");
        assert!(Request::parse(write, name, invalid).is_err());
    }
    let mut invalid = args.clone();
    invalid["spans"][0]["filter"] = json!("bad");
    assert!(Request::parse(write, name, invalid).is_err());
    for key in ["node_id", "take_id", "ambience_node_id", "fps", "spans"] {
        let mut missing = args.clone();
        missing.as_object_mut().unwrap().remove(key);
        assert!(Request::parse(write, name, missing).is_err());
    }
    let dir = TempDir::new("recut");
    let mut s = Session::open(dir.0.clone()).unwrap();
    let before = s.revision;
    let mut stale = args;
    stale["if_revision"] = json!(before + 1);
    let err = execute(&mut s, Request::parse(write, name, stale).unwrap()).unwrap_err();
    assert!(err.contains("变化"), "{err}");
    assert_eq!(s.revision, before);
}

#[test]
fn read_only_guide_plan_preserves_frame_order_and_never_releases_private_labels() {
    let temp = TempDir::new("guide");
    let mut session = Session::open(temp.0.clone()).unwrap();
    let id = session
        .stage_create([10., 20.], None, Some("dialogue"))
        .unwrap();
    let edit = Access {
        write: true,
        ..Default::default()
    };
    let update = json!({"node_id":id,"ops":[
        {"op":"update_actor","id":"actor-1","name":"private performer name"},
        {"op":"set_timeline_range","fps":24,"start_frame":0,"end_frame":123},
        {"op":"add_action_clip","actor_id":"actor-1","action_id":"end_phone_call","start_frame":16,"end_frame":61},
        {"op":"add_action_clip","actor_id":"actor-2","action_id":"nod","start_frame":75,"end_frame":104}
    ]});
    execute(
        &mut session,
        Request::parse(edit, "stage_apply", update).unwrap(),
    )
    .unwrap();
    let mut photos = Vec::new();
    let mut depths = Vec::new();
    for frame in [0, 39, 61, 87, 123] {
        let cap = json!({"node_id":id,"width":320,"height":180,"frame":frame,"include_depth":true});
        let row = execute(
            &mut session,
            Request::parse(edit, "stage_capture", cap).unwrap(),
        )
        .unwrap();
        photos.push(row["created_nodes"][0].as_u64().unwrap());
        depths.push(row["depth_nodes"][0].as_u64().unwrap());
        assert_eq!(
            row["history_entries"][0]["frame_range"],
            json!([frame, frame])
        );
    }
    let inspect = |s: &mut Session, ids: &[u64]| {
        let args = json!({"node_id":id, "guide_node_ids":ids});
        execute(
            s,
            Request::parse(Access::default(), "stage_get", args).unwrap(),
        )
    };
    let before = session.revision;
    let result = inspect(&mut session, &photos).unwrap();
    let plan = &result["guide_plan"];
    assert_eq!(plan["fps"], 24);
    assert_eq!(plan["width"], 320);
    assert_eq!(plan["height"], 180);
    for ((i, node), frame) in photos.iter().enumerate().zip([0, 39, 61, 87, 123]) {
        assert_eq!(
            plan["frames"][i],
            json!({"node_id":node,"frame":frame,"output_frame":frame})
        );
    }
    let text = plan["instruction"].as_str().unwrap();
    assert!(text.contains("5.17 秒") && text.contains("点头"), "{text}");
    assert!(!text.contains("private performer name"));
    assert!(!text.contains(".png") && !text.contains("episodes/"));
    let offset = inspect(&mut session, &photos[1..3]).unwrap();
    assert_eq!(offset["guide_plan"]["frames"][1]["output_frame"], 22);
    let text = offset["guide_plan"]["instruction"].as_str().unwrap();
    assert!(
        text.contains("第 0–22 帧") && !text.contains("第 39–61 帧"),
        "{text}"
    );
    for bad in [
        vec![],
        vec![photos[0]],
        vec![photos[0]; 9],
        vec![photos[0], photos[0]],
        vec![photos[3], photos[2]],
        vec![depths[0], photos[1]],
    ] {
        assert!(inspect(&mut session, &bad).is_err());
    }
    assert_eq!(session.revision, before);
    let entry = session
        .stage_list_history(id)
        .unwrap()
        .into_iter()
        .find(|e| e.node_id == Some(photos[2]))
        .unwrap();
    let resent = session.stage_history_resend(id, &entry.id).unwrap();
    let fresh = inspect(&mut session, &[photos[0], resent]).unwrap();
    assert_eq!(fresh["guide_plan"]["frames"][1]["node_id"], resent);
    assert_eq!(fresh["guide_plan"]["frames"][1]["frame"], 61);
    let new_frame = json!({"node_id":id,"frame":90,"width":768,"height":448});
    let changed = execute(
        &mut session,
        Request::parse(edit, "stage_capture", new_frame).unwrap(),
    )
    .unwrap();
    let other = changed["created_nodes"][0].as_u64().unwrap();
    assert!(
        inspect(&mut session, &[photos[0], other])
            .unwrap_err()
            .contains("尺寸")
    );
    let pose =
        json!({"node_id":id,"ops":[{"op":"set_pose","actor_id":"actor-2","preset_id":"sit"}]});
    execute(
        &mut session,
        Request::parse(edit, "stage_apply", pose).unwrap(),
    )
    .unwrap();
    let new_frame = json!({"node_id":id,"frame":90,"width":320,"height":180});
    let changed = execute(
        &mut session,
        Request::parse(edit, "stage_capture", new_frame).unwrap(),
    )
    .unwrap();
    let other = changed["created_nodes"][0].as_u64().unwrap();
    assert!(
        inspect(&mut session, &[photos[0], other])
            .unwrap_err()
            .contains("时间轴")
    );
    assert_eq!(inspect(&mut session, &photos).unwrap()["guide_plan"], *plan);
}

#[test]
fn stage_operations_respect_permissions_and_revision_locks() {
    let dir = TempDir::new("perms");
    let mut s = Session::open(dir.0.clone()).unwrap();

    let read_only = Access::default();
    let write_only = Access {
        write: true,
        ..Default::default()
    };
    let desktop_write = Access {
        write: true,
        desktop: true,
        ..Default::default()
    };

    // Read-only catalogue exposes stage_catalog & stage_get, never write/display tools
    let ro_names: Vec<_> = catalogue(read_only).into_iter().map(|c| c.name).collect();
    assert!(ro_names.contains(&"stage_catalog"));
    assert!(ro_names.contains(&"stage_get"));
    assert!(!ro_names.contains(&"stage_create"));
    assert!(!ro_names.contains(&"stage_apply"));
    assert!(!ro_names.contains(&"stage_viewport"));

    // Catalog succeeds read-only
    let cat = execute(
        &mut s,
        Request::parse(read_only, "stage_catalog", json!({})).unwrap(),
    )
    .unwrap();
    assert!(cat["poses"].as_array().unwrap().len() >= 16);
    assert!(cat["cameras"].as_array().unwrap().len() >= 10);

    // Read-only denied stage_create
    assert!(Request::parse(read_only, "stage_create", json!({"position":[0,0]})).is_err());

    // Headless write denied stage_viewport (Display permission)
    assert!(
        Request::parse(
            write_only,
            "stage_viewport",
            json!({"action":"open","node_id":1})
        )
        .is_err()
    );

    // Create stage via write_only
    let created = execute(
        &mut s,
        Request::parse(
            write_only,
            "stage_create",
            json!({"position":[100,100],"title":"室内片场","template":"office"}),
        )
        .unwrap(),
    )
    .unwrap();
    let node_id = created["node_id"].as_u64().unwrap();
    let rev = created["revision"].as_u64().unwrap();

    // node_get reports kind == "stage3d" and stage metadata
    let got_node = execute(
        &mut s,
        Request::parse(read_only, "node_get", json!({"node_id": node_id})).unwrap(),
    )
    .unwrap();
    assert_eq!(got_node["kind"], "stage3d");
    assert_eq!(got_node["has_stage"], true);
    assert_eq!(got_node["stage"]["poster_available"], true);

    // Stale if_revision rejected before modifying stage
    let stale_err = execute(
        &mut s,
        Request::parse(
            write_only,
            "stage_apply",
            json!({
                "node_id": node_id,
                "if_revision": rev.wrapping_sub(1),
                "ops": [{"op":"set_calibration_room","width_m":5.0,"depth_m":4.0,"height_m":3.0,"source":"measured"}]
            }),
        )
        .unwrap(),
    )
    .unwrap_err();
    assert!(stale_err.contains("变化"));

    // Valid if_revision succeeds
    let applied = execute(
        &mut s,
        Request::parse(
            write_only,
            "stage_apply",
            json!({
                "node_id": node_id,
                "if_revision": rev,
                "ops": [{"op":"set_calibration_room","width_m":5.0,"depth_m":4.0,"height_m":3.0,"source":"measured"}]
            }),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(applied["report"]["applied"], 1);

    // Import shared GLB over base64 wire interface
    let mesh = paida_core::stage3d::mesh::build_prop_mesh(
        paida_core::stage3d::PropShape::Box,
        [0.6, 0.6, 0.6],
        [0.8, 0.8, 0.8, 1.0],
    );
    let glb = encode_minimal_glb(&mesh);
    let imported = execute(
        &mut s,
        Request::parse(
            write_only,
            "stage_import_model",
            json!({"name": "道具箱", "data_base64": STANDARD.encode(&glb)}),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(imported["model"]["triangles"], 12);

    // Capture shot & restore snapshot via MCP
    let cap = execute(
        &mut s,
        Request::parse(
            write_only,
            "stage_capture",
            json!({"node_id": node_id, "width": 320, "height": 180}),
        )
        .unwrap(),
    )
    .unwrap();
    let snap_id = cap["snapshot_id"].as_str().unwrap().to_owned();
    let restored = execute(
        &mut s,
        Request::parse(
            write_only,
            "stage_snapshot_restore",
            json!({"node_id": node_id, "snapshot_id": snap_id}),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(restored["restored_snapshot"], snap_id);

    // Desktop connection receives Reply::StageViewport
    let reply = commit(
        &mut s,
        Request::parse(
            desktop_write,
            "stage_viewport",
            json!({"action": "open", "node_id": node_id, "view_mode": "plan2d"}),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(matches!(reply, Reply::StageViewport(_)));

    // Permission check sanity on catalogue specs
    let all = catalogue(desktop_write);
    let vp_spec = all.iter().find(|s| s.name == "stage_viewport").unwrap();
    assert_eq!(vp_spec.permission, Permission::Display);
}
