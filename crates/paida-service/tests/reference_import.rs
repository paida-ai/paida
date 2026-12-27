//! The same write-only transport action is used by MCP and HTTP. No generated
//! media, network services, credentials or host paths enter these requests.
#[allow(dead_code)]
#[path = "media_plan/support.rs"]
mod support;
use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{
    Session,
    canvas::{Kind, ProjectKind},
    jobs::FrameRole,
};
use paida_service::Access;
use serde_json::{Value, json};
use support::{IsolatedEnv, call, wait_task};

fn write() -> Access {
    Access {
        write: true,
        ..Default::default()
    }
}
fn shot(s: &mut Session) -> u64 {
    let owner = s.create(Kind::Video, [260., 150.], "末班车", "").unwrap();
    call(s,write(),"node_update",json!({
        "node_id":owner,"shot":{"video_mode":"first_last_frame","keyframes":[null,null],"seconds":5}
    })).unwrap();
    owner
}
fn payload(owner: u64) -> Value {
    json!({"extension":"jpg","data_base64":STANDARD.encode(include_bytes!("../../../samples/portrait.jpg")),"reference_for":owner})
}
fn upload(s: &mut Session, owner: u64, role: &str) -> Result<u64, String> {
    let mut args = payload(owner);
    args["frame_role"] = json!(role);
    Ok(call(s, write(), "media_import", args)?["task_id"]
        .as_u64()
        .unwrap())
}
fn binding(s: &Session, owner: u64) -> (Option<u64>, Option<u64>) {
    s.board.nodes[&owner]
        .shot
        .as_ref()
        .unwrap()
        .keyframes
        .unwrap()
}
fn complete(s: &mut Session, task: u64) -> u64 {
    let r = wait_task(s, task);
    assert_eq!(r["status"], "completed", "{r}");
    r["node_id"].as_u64().unwrap()
}

#[test]
fn tail_first_is_never_promoted_and_import_and_binding_undo_as_one_change() {
    let env = IsolatedEnv::new("slot-reversal");
    let mut s = Session::create_project(&env.base, ProjectKind::Drama).unwrap();
    let id = shot(&mut s);
    let task = upload(&mut s, id, "last").unwrap();
    assert!(s.pending_keyframe(id, FrameRole::Last));
    assert!(upload(&mut s, id, "last").is_err());
    let tail = complete(&mut s, task);
    assert!(s.board.has_link(tail, id));
    assert_eq!(binding(&s, id), (None, Some(tail)));
    let task = upload(&mut s, id, "first").unwrap();
    let head = complete(&mut s, task);
    assert_ne!(head, tail);
    assert_eq!(binding(&s, id), (Some(head), Some(tail)));
    assert!(s.undo());
    assert_eq!(binding(&s, id), (None, Some(tail)));
    assert!(!s.board.has_link(head, id) && s.board.get(head).is_none());
    assert!(s.redo());
    assert_eq!(binding(&s, id), (Some(head), Some(tail)));
    assert!(s.board.has_link(head, id));
    assert_eq!(s.board.nodes[&id].shot.as_ref().unwrap().seconds, Some(5));
    let new = upload(&mut s, id, "first").unwrap();
    let replacement = complete(&mut s, new);
    assert_eq!(binding(&s, id), (Some(replacement), Some(tail)));
    assert!(
        s.board.has_link(head, id),
        "previous source remains available"
    );
}

#[test]
fn concurrent_jobs_follow_the_original_canvas_and_do_not_touch_a_different_project() {
    let env = IsolatedEnv::new("slot-concurrency");
    let mut first = Session::create_project(&env.base, ProjectKind::Drama).unwrap();
    let mut second = Session::create_project(&env.base, ProjectKind::Drama).unwrap();
    let id = shot(&mut first);
    assert_eq!(shot(&mut second), id);
    let original = first.board.active_canvas_id();
    let last = upload(&mut first, id, "last").unwrap();
    let head = upload(&mut first, id, "first").unwrap();
    let other = first.create_canvas("另一场").unwrap();
    let anchor = first.create(Kind::Text, [250., 10.], "旁白", "").unwrap();
    first.selected = vec![anchor];
    let a = complete(&mut first, head);
    let b = complete(&mut first, last);
    assert_eq!(first.board.active_canvas_id(), other);
    assert_eq!(first.selected, [anchor]);
    assert_eq!(first.board.nodes.len(), 1);
    first.switch_canvas(original).unwrap();
    assert_eq!(binding(&first, id), (Some(a), Some(b)));
    assert_eq!(binding(&second, id), (None, None));
    assert_eq!(second.board.nodes.len(), 1);
    assert!(second.jobs.receipt(head).is_none());
}

#[test]
fn deleted_or_reassigned_slots_and_bad_files_never_attach_over_the_edit() {
    let env = IsolatedEnv::new("slot-deleted");
    for case in ["deleted", "changed", "switched", "broken", "cancelled"] {
        let mut s = Session::create_project(&env.base, ProjectKind::Drama).unwrap();
        let id = shot(&mut s);
        let task = if case == "broken" {
            s.upload_reference(id, Some(FrameRole::First), "png", b"bad file".to_vec())
                .unwrap()
        } else {
            upload(&mut s, id, "first").unwrap()
        };
        match case {
            "deleted" => s.delete(&[id]).unwrap(),
            "changed" => {
                let source = s.create(Kind::Image, [0., 0.], "新选择", "").unwrap();
                s.link(source, id, true).unwrap();
                call(&mut s,write(),"node_update",json!({"node_id":id,"shot":{"video_mode":"first_last_frame","keyframes":[source,null]}})).unwrap();
            }
            "switched" => {
                call(
                    &mut s,
                    write(),
                    "node_update",
                    json!({"node_id":id,"shot":{"video_mode":"reference"}}),
                )
                .unwrap();
            }
            "cancelled" => assert!(s.jobs.cancel(task)),
            _ => {}
        }
        let nodes = s.board.nodes.clone();
        let links = s.board.links().collect::<Vec<_>>();
        let receipt = wait_task(&mut s, task);
        assert_ne!(receipt["status"], "completed", "{case}: {receipt}");
        assert_eq!(s.board.nodes, nodes);
        assert_eq!(s.board.links().collect::<Vec<_>>(), links);
        assert!(!s.pending_keyframe(id, FrameRole::First));
    }
}

#[test]
fn references_require_write_access_and_explicit_mutually_exclusive_destinations() {
    let env = IsolatedEnv::new("slot-access");
    let mut s = Session::create_project(&env.base, ProjectKind::Drama).unwrap();
    let id = shot(&mut s);
    let image = s.create(Kind::Image, [0., 0.], "图片", "").unwrap();
    let mut a = payload(id);
    a["frame_role"] = json!("last");
    assert!(call(&mut s, Access::default(), "media_import", a.clone()).is_err());
    assert!(
        call(
            &mut s,
            Access {
                read_media: true,
                ..Default::default()
            },
            "media_import",
            a.clone()
        )
        .is_err()
    );
    for (key, value) in [
        ("frame_role", json!("unknown")),
        ("reference_for", Value::Null),
        ("reference_for", json!(image)),
        ("reference_for", json!(id + 100)),
        ("path", json!("/tmp/unsent.jpg")),
        ("node_id", json!(image)),
        ("position", json!([0., 0.])),
        ("extension", json!("mp4")),
        ("extension", json!("wav")),
    ] {
        let mut invalid = a.clone();
        invalid[key] = value;
        assert!(
            call(&mut s, write(), "media_import", invalid).is_err(),
            "{key}"
        );
    }
    assert_eq!(s.jobs.receipts().count(), 0);
    assert_eq!(s.board.nodes.len(), 2);
    assert_eq!(binding(&s, id), (None, None));
}

#[test]
fn plain_reference_import_supports_text_and_stage_without_overwriting_either() {
    let env = IsolatedEnv::new("slot-plain");
    let mut s = Session::create_project(&env.base, ProjectKind::Drama).unwrap();
    for kind in [Kind::Text, Kind::Stage3D] {
        let owner = s.create(kind, [800., 200.], "雨夜", "").unwrap();
        let before = s.board.nodes[&owner].clone();
        let mut invalid = payload(owner);
        invalid["extension"] = json!("mp4");
        assert!(call(&mut s, write(), "media_import", invalid).is_err());
        let r = call(&mut s, write(), "media_import", payload(owner)).unwrap();
        let pic = complete(&mut s, r["task_id"].as_u64().unwrap());
        assert_ne!(pic, owner);
        assert!(s.board.has_link(pic, owner));
        assert_eq!(s.board.nodes[&owner], before);
        assert!(s.board.nodes[&pic].image.is_some());
    }
}
