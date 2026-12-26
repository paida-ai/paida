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
