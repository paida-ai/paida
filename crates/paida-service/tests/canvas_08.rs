use paida_core::{
    Session,
    canvas::{Board, Kind},
    project::uid,
};
use paida_service::{
    Access, Permission, catalogue,
    dispatch::Request,
    host::{self, Reply},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

fn write() -> Access {
    Access {
        write: true,
        ..Default::default()
    }
}

fn commit(s: &mut Session, name: &str, args: Value) -> Result<host::Changes, String> {
    let req = Request::parse(write(), name, args)?;
    match host::commit(s, req)? {
        Reply::Applied { changes, .. } => Ok(changes),
        Reply::Playback(_) | Reply::AudioPlayback(_) | Reply::StageViewport(_) => {
            Err("unexpected playback".into())
        }
    }
}

fn call(s: &mut Session, name: &str, args: Value) -> Result<Value, String> {
    let req = Request::parse(write(), name, args)?;
    match host::commit(s, req)? {
        Reply::Applied { value, .. } => Ok(value),
        Reply::Playback(_) | Reply::AudioPlayback(_) | Reply::StageViewport(_) => {
            Err("unexpected playback".into())
        }
    }
}

#[test]
fn readonly_catalogue_stays_four_and_new_ops_enforce_write_and_deny_unknown() {
    let ro = catalogue(Access::default());
    assert_eq!(ro.len(), 6);
    assert!(ro.iter().all(|s| s.permission == Permission::Read));

    let samples = [
        ("nodes_group", json!({"node_ids":[1]})),
        ("group_update", json!({"group_id":1,"title":"x"})),
        ("nodes_ungroup", json!({"group_id":1})),
        ("nodes_clone", json!({"node_ids":[1]})),
        (
            "nodes_arrange",
            json!({"node_ids":[1,2],"mode":"align_left"}),
        ),
        (
            "canvas_apply_template",
            json!({"template":"shot_pipeline"}),
        ),
        (
            "nodes_reconnect",
            json!({"old_from":1,"old_to":2,"new_from":1,"new_to":3}),
        ),
    ];
    for (name, args) in &samples {
        assert!(
            Request::parse(Access::default(), name, args.clone()).is_err(),
            "{name} must reject read-only"
        );
        let mut bad = args.clone();
        bad["host_path"] = json!("/etc/passwd");
        assert!(
            Request::parse(write(), name, bad).is_err(),
            "{name} must reject unknown fields"
        );
        assert!(
            Request::parse(write(), name, args.clone()).is_ok(),
            "{name} must parse with write access"
        );
    }
    assert!(
        Request::parse(
            write(),
            "media_import",
            json!({"extension":"png","data_base64":"AA==","host_path":"/tmp"})
        )
        .is_err()
    );
}

#[test]
fn new_operations_check_if_revision_rebind_selection_and_expose_groups() {
    let mut s = Session::preview(Board::default(), PathBuf::new());
    let a = s.create(Kind::Text, [0., 0.], "A", "").unwrap();
    let b = s.create(Kind::Image, [300., 80.], "B", "").unwrap();
    let c = s.create(Kind::Video, [600., 160.], "C", "").unwrap();
    s.link(a, b, true).unwrap();

    // Group + stale revision check
    let stale = s.revision - 1;
    let before_json = s.board.to_json().unwrap();
    let before_sel = s.selected.clone();
    assert!(
        commit(
            &mut s,
            "nodes_group",
            json!({"node_ids":[a,b],"title":"第一组","color":1,"if_revision":stale})
        )
        .is_err()
    );
    assert_eq!(s.board.to_json().unwrap(), before_json);
    assert_eq!(s.selected, before_sel);

    let rev = s.revision;
    let changes = commit(
        &mut s,
        "nodes_group",
        json!({"node_ids":[a,b],"title":"第一组","color":1,"if_revision":rev}),
    )
    .unwrap();
    assert!(changes.rebind_selection && changes.revised);
    assert_eq!(s.revision, rev + 1);

    let st = call(&mut s, "canvas_state", json!({})).unwrap();
    let gid = st["groups"][0]["group_id"].as_u64().unwrap();
    assert_eq!(st["groups"][0]["title"], "第一组");
    assert!(st["groups"][0]["bounds"].is_array());
    let nd = call(&mut s, "node_get", json!({"node_id":a})).unwrap();
    assert_eq!(nd["group_id"], gid);

    // Group update
    let r = s.revision;
    assert!(
        commit(
            &mut s,
            "group_update",
            json!({"group_id":gid,"title":"坏","if_revision":r-1})
        )
        .is_err()
    );
    assert!(
        commit(
            &mut s,
            "group_update",
            json!({"group_id":gid,"title":"新名","clear_color":true,"if_revision":r})
        )
        .unwrap()
        .rebind_selection
    );

    // Arrange
    let r = s.revision;
    assert!(
        commit(
            &mut s,
            "nodes_arrange",
            json!({"node_ids":[a,b],"mode":"align_top","if_revision":r-1})
        )
        .is_err()
    );
    assert!(
        commit(
            &mut s,
            "nodes_arrange",
            json!({"node_ids":[a,b],"mode":"align_top","if_revision":r})
        )
        .unwrap()
        .rebind_selection
    );

    // Clone
    let r = s.revision;
    assert!(
        commit(
            &mut s,
            "nodes_clone",
            json!({"node_ids":[a,b],"if_revision":r-1})
        )
        .is_err()
    );
    assert!(
        commit(
            &mut s,
            "nodes_clone",
            json!({"node_ids":[a,b],"offset":[0.,250.],"if_revision":r})
        )
        .unwrap()
        .rebind_selection
    );

    // Reconnect
    let r = s.revision;
    assert!(
        commit(
            &mut s,
            "nodes_reconnect",
            json!({"old_from":a,"old_to":b,"new_from":a,"new_to":c,"if_revision":r-1})
        )
        .is_err()
    );
    assert!(
        commit(
            &mut s,
            "nodes_reconnect",
            json!({"old_from":a,"old_to":b,"new_from":a,"new_to":c,"if_revision":r})
        )
        .unwrap()
        .rebind_selection
    );

    // Ungroup
    let r = s.revision;
    assert!(
        commit(
            &mut s,
            "nodes_ungroup",
            json!({"group_id":gid,"if_revision":r-1})
        )
        .is_err()
    );
    assert!(
        commit(
            &mut s,
            "nodes_ungroup",
            json!({"group_id":gid,"if_revision":r})
        )
        .unwrap()
        .rebind_selection
    );

    // Template
    let r = s.revision;
    assert!(
        commit(
            &mut s,
            "canvas_apply_template",
            json!({"template":"scene_lighting","if_revision":r-1})
        )
        .is_err()
    );
    assert!(
        commit(
            &mut s,
            "canvas_apply_template",
            json!({"template":"scene_lighting","anchor":[1000.,400.],"if_revision":r})
        )
        .unwrap()
        .rebind_selection
    );
}

#[test]
fn media_import_and_upload_begin_honor_optional_position() {
    let dir = std::env::temp_dir().join(format!("paida-pos-upload-{}", uid()));
    let mut s = Session::open(dir.clone()).unwrap();
    let png_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAYAAACp8Z5+AAAAEklEQVR4nGNwaDjwHxkzkC4AADqHJ/Gxa48KAAAAAElFTkSuQmCC";
    let imported = call(
        &mut s,
        "media_import",
        json!({"extension":"png","data_base64":png_b64,"position":[500.,400.]}),
    )
    .unwrap();
    let t1 = imported["task_id"].as_u64().unwrap();

    let raw = [
        137u8, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4, 8,
        6, 0, 0, 0, 169, 241, 158, 126, 0, 0, 0, 18, 73, 68, 65, 84, 120, 156, 99, 112, 104, 56,
        240, 31, 25, 51, 144, 46, 0, 0, 58, 135, 39, 241, 177, 107, 143, 10, 0, 0, 0, 0, 73, 69,
        78, 68, 174, 66, 96, 130,
    ];
    let begin = call(
        &mut s,
        "media_upload",
        json!({"transfer":{"step":"begin","extension":"png","total_bytes":raw.len(),"position":[900.,400.]}}),
    )
    .unwrap();
    let up = begin["upload_id"].as_u64().unwrap();
    call(
        &mut s,
        "media_upload",
        json!({"transfer":{"step":"part","upload_id":up,"offset":0,"data_base64":png_b64}}),
    )
    .unwrap();
    let finished = call(
        &mut s,
        "media_upload",
        json!({"transfer":{"step":"finish","upload_id":up}}),
    )
    .unwrap();
    let t2 = finished["task_id"].as_u64().unwrap();

    let start = std::time::Instant::now();
    while s.busy() {
        s.collect_media();
        assert!(start.elapsed().as_secs() < 10);
        std::thread::yield_now();
    }
    let r1 = s.jobs.receipt(t1).unwrap();
    let n1 = r1
        .node_id
        .unwrap_or_else(|| panic!("import failed: {} ({})", r1.status, r1.message));
    let r2 = s.jobs.receipt(t2).unwrap();
    let n2 = r2
        .node_id
        .unwrap_or_else(|| panic!("upload failed: {} ({})", r2.status, r2.message));
    assert!((s.node(n2).unwrap().pos[0] - s.node(n1).unwrap().pos[0] - 400.).abs() < 1.);
    drop(s);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn canvas_batch_supports_new_ops_and_rolls_back_on_error() {
    let mut s = Session::preview(Board::default(), PathBuf::new());
    let a = s.create(Kind::Text, [0., 0.], "A", "").unwrap();
    let b = s.create(Kind::Image, [300., 80.], "B", "").unwrap();
    let before = s.board.to_json().unwrap();
    assert!(
        call(
            &mut s,
            "canvas_batch",
            json!({"edits":[
                {"action":"group","node_ids":[a,b],"title":"批"},
                {"action":"reconnect","old_from":a,"old_to":b,"new_from":b,"new_to":a}
            ]})
        )
        .is_err()
    );
    assert_eq!(s.board.to_json().unwrap(), before);
}
