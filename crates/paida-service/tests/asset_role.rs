use paida_core::{
    Session,
    canvas::{AssetRole, Board, Kind},
    project::uid,
};
use paida_service::{
    Access, Permission, catalogue,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

fn full_access() -> Access {
    Access {
        write: true,
        read_media: true,
        allow_generation: true,
        allow_director: true,
        allow_copy: true,
        desktop: true,
    }
}

fn write_access() -> Access {
    Access {
        write: true,
        ..Default::default()
    }
}

fn call(session: &mut Session, access: Access, tool: &str, args: Value) -> Result<Value, String> {
    dispatch::execute(session, Request::parse(access, tool, args)?)
}

#[test]
fn project_canvas_catalogue_and_asset_role_enforce_auth_and_schema() {
    let all = catalogue(full_access());
    assert_eq!(all.len(), 61);
    let ro = catalogue(Access::default());
    assert_eq!(ro.len(), 4);
    assert!(ro.iter().all(|s| s.permission == Permission::Read));

    for name in ["node_create", "node_update"] {
        let spec = all.iter().find(|s| s.name == name).unwrap();
        assert_eq!(spec.input_schema["additionalProperties"], false);
        assert!(spec.input_schema["properties"].get("asset_role").is_some());
        let required = spec.input_schema["required"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(!required.iter().any(|v| v == "asset_role"), "{name}");
    }

    for (name, args) in [
        (
            "node_create",
            json!({"kind":"image","position":[0.,0.],"asset_role":"character"}),
        ),
        (
            "node_update",
            json!({"node_id":1,"title":"林岚","asset_role":"character"}),
        ),
        (
            "canvas_batch",
            json!({"edits":[{"action":"create","kind":"text","position":[0.,0.],"asset_role":"script"}]}),
        ),
    ] {
        assert!(
            Request::parse(Access::default(), name, args.clone()).is_err(),
            "{name} must deny read-only"
        );
        let mut with_path = args.clone();
        with_path["host_path"] = json!("/etc/passwd");
        assert!(
            Request::parse(write_access(), name, with_path).is_err(),
            "{name} must deny unknown fields"
        );
        assert!(
            Request::parse(write_access(), name, args).is_ok(),
            "{name} must accept write access"
        );
    }

    assert!(
        Request::parse(
            write_access(),
            "node_create",
            json!({"kind":"image","position":[0.,0.],"asset_role":"actor"})
        )
        .is_err()
    );
    assert!(
        Request::parse(
            write_access(),
            "node_update",
            json!({"node_id":1,"asset_role":"Actor"})
        )
        .is_err()
    );
}

#[test]
fn mcp_asset_role_crud_batch_rollback_duplicate_undo_and_reopen() {
    let dir = std::env::temp_dir().join(format!("paida-mcp-role-{}", uid()));
    let w = write_access();
    let r = Access::default();
    let (char_id, script_id, video_id, legacy_id, study_id);
    {
        let mut s = Session::open(dir.clone()).unwrap();
        char_id = call(
            &mut s,
            w,
            "node_create",
            json!({"kind":"image","position":[0.,0.],"title":"林岚","asset_role":"character"}),
        )
        .unwrap()["node_id"]
            .as_u64()
            .unwrap();
        script_id = call(
            &mut s,
            w,
            "node_create",
            json!({"kind":"text","position":[10.,0.],"title":"第一场","asset_role":"script"}),
        )
        .unwrap()["node_id"]
            .as_u64()
            .unwrap();
        video_id = call(
            &mut s,
            w,
            "node_create",
            json!({"kind":"video","position":[20.,0.],"title":"镜头","asset_role":"plain"}),
        )
        .unwrap()["node_id"]
            .as_u64()
            .unwrap();
        legacy_id = s.create(Kind::Image, [30., 0.], "角色 01", "").unwrap();
        study_id = s
            .create(Kind::Image, [40., 0.], "角色研究.jpg", "角色 01 剧本 04")
            .unwrap();

        // Read-only queries return asset_role and never leak host paths.
        let state = call(&mut s, r, "canvas_state", json!({})).unwrap();
        assert!(!state.to_string().contains("paida-mcp-role-"));
        let by_id = |id: u64| {
            state["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|n| n["node_id"] == id)
                .unwrap()["asset_role"]
                .clone()
        };
        assert_eq!(by_id(char_id), "character");
        assert_eq!(by_id(script_id), "script");
        assert_eq!(by_id(video_id), "plain");
        assert_eq!(by_id(legacy_id), "character");
        assert_eq!(by_id(study_id), "plain");

        let single = call(&mut s, r, "node_get", json!({"node_id": legacy_id})).unwrap();
        assert_eq!(single["asset_role"], "character");
        assert!(!single.to_string().contains("paida-mcp-role-"));

        // Invalid combinations leave state and revision untouched.
        let rev = s.revision;
        let snapshot = s.board.to_json().unwrap();
        for (tool, args) in [
            (
                "node_create",
                json!({"kind":"text","position":[0.,0.],"asset_role":"character"}),
            ),
            (
                "node_create",
                json!({"kind":"video","position":[0.,0.],"asset_role":"prop"}),
            ),
            (
                "node_create",
                json!({"kind":"image","position":[0.,0.],"asset_role":"character","inputs":[9999]}),
            ),
            (
                "node_update",
                json!({"node_id": char_id,"title":"错改","asset_role":"script"}),
            ),
            (
                "node_update",
                json!({"node_id": script_id,"asset_role":"scene"}),
            ),
            (
                "node_update",
                json!({"node_id": video_id,"asset_role":"storyboard"}),
            ),
            (
                "node_update",
                json!({"node_id": char_id,"title":"过期","if_revision": rev - 1}),
            ),
        ] {
            assert!(call(&mut s, w, tool, args).is_err(), "{tool} must fail");
        }
        assert_eq!(s.revision, rev);
        assert_eq!(s.board.to_json().unwrap(), snapshot);

        // Batch rollback on invalid role after valid create.
        assert!(
            call(
                &mut s,
                w,
                "canvas_batch",
                json!({"edits":[
                    {"action":"create","kind":"image","position":[90.,0.],"title":"道具","asset_role":"prop"},
                    {"action":"text","node_id": char_id,"asset_role":"dialogue"}
                ]})
            )
            .is_err()
        );
        assert_eq!(s.revision, rev);
        assert_eq!(s.board.to_json().unwrap(), snapshot);

        // Rename omitting asset_role preserves both explicit and inferred roles.
        let rev = s.revision;
        call(
            &mut s,
            w,
            "node_update",
            json!({"node_id": char_id,"title":"林岚·定妆","if_revision": rev}),
        )
        .unwrap();
        call(
            &mut s,
            w,
            "node_update",
            json!({"node_id": legacy_id,"title":"陈舟"}),
        )
        .unwrap();
        assert_eq!(
            call(&mut s, r, "node_get", json!({"node_id": char_id})).unwrap()["asset_role"],
            "character"
        );
        assert_eq!(
            call(&mut s, r, "node_get", json!({"node_id": legacy_id})).unwrap()["asset_role"],
            "character"
        );
        assert_eq!(
            s.node(legacy_id).unwrap().asset_role,
            Some(AssetRole::Character)
        );

        // Explicit plain clears specialized role, and undo/redo restores it.
        call(
            &mut s,
            w,
            "node_update",
            json!({"node_id": char_id,"asset_role":"plain"}),
        )
        .unwrap();
        assert_eq!(
            call(&mut s, r, "node_get", json!({"node_id": char_id})).unwrap()["asset_role"],
            "plain"
        );
        call(&mut s, w, "canvas_undo", json!({})).unwrap();
        assert_eq!(
            call(&mut s, r, "node_get", json!({"node_id": char_id})).unwrap()["asset_role"],
            "character"
        );
        call(&mut s, w, "canvas_redo", json!({})).unwrap();
        call(&mut s, w, "canvas_undo", json!({})).unwrap();

        // Batch valid create + update + duplicate + clone preserve role.
        let batch = call(
            &mut s,
            w,
            "canvas_batch",
            json!({"edits":[
                {"action":"create","kind":"text","position":[100.,0.],"title":"大纲","asset_role":"storyboard"},
                {"action":"text","node_id": script_id,"title":"第一场改","asset_role":"note"}
            ]}),
        )
        .unwrap();
        let board_id = batch["results"][0]["node_id"].as_u64().unwrap();
        assert_eq!(
            s.node(board_id).unwrap().asset_role,
            Some(AssetRole::Storyboard)
        );
        assert_eq!(s.node(script_id).unwrap().asset_role, Some(AssetRole::Note));

        let dup_id =
            call(&mut s, w, "node_duplicate", json!({"node_id": char_id})).unwrap()["node_id"]
                .as_u64()
                .unwrap();
        let clone_id = call(
            &mut s,
            w,
            "nodes_clone",
            json!({"node_ids":[board_id],"offset":[0.,200.]}),
        )
        .unwrap()["node_ids"][0]
            .as_u64()
            .unwrap();
        assert_eq!(
            s.node(dup_id).unwrap().asset_role,
            Some(AssetRole::Character)
        );
        assert_eq!(
            s.node(clone_id).unwrap().asset_role,
            Some(AssetRole::Storyboard)
        );

        call(&mut s, w, "project_save", json!({})).unwrap();
    }

    let mut reopened = Session::open(dir.clone()).unwrap();
    assert_eq!(
        call(&mut reopened, r, "node_get", json!({"node_id": char_id})).unwrap()["asset_role"],
        "character"
    );
    assert_eq!(
        call(&mut reopened, r, "node_get", json!({"node_id": legacy_id})).unwrap()["asset_role"],
        "character"
    );
    assert_eq!(
        call(&mut reopened, r, "node_get", json!({"node_id": script_id})).unwrap()["asset_role"],
        "note"
    );
    assert_eq!(reopened.node(study_id).unwrap().asset_role, None);
    drop(reopened);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn node_create_preserves_legacy_omission_when_role_absent() {
    let mut s = Session::preview(Board::default(), PathBuf::new());
    let id = call(
        &mut s,
        write_access(),
        "node_create",
        json!({"kind":"image","position":[0.,0.],"title":"道具 03"}),
    )
    .unwrap()["node_id"]
        .as_u64()
        .unwrap();
    assert_eq!(s.node(id).unwrap().asset_role, None);
    assert_eq!(s.node(id).unwrap().role(), AssetRole::Prop);
    assert_eq!(
        call(
            &mut s,
            Access::default(),
            "node_get",
            json!({"node_id": id})
        )
        .unwrap()["asset_role"],
        "prop"
    );
}
