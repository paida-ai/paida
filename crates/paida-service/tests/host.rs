use paida_core::{Session, project::uid};
use paida_service::{
    Access, Operation,
    dispatch::Request,
    host::{self, Reply},
    operations::{Create, Type},
};
use serde_json::json;
use std::fs;

fn create() -> Operation {
    Operation::Create(Create {
        kind: Type::Text,
        position: [35., 40.],
        title: None,
        prompt: Some("灯光渐暗".into()),
        asset_role: None,
        inputs: vec![],
    })
}

#[test]
fn native_and_remote_edits_share_one_project_history_and_save() {
    let dir = std::env::temp_dir().join(format!("paida-host-{}", uid()));
    let writer = Access {
        write: true,
        ..Access::default()
    };
    let reader = Access::default();
    {
        let mut project = Session::open(dir.clone()).unwrap();
        let base = project.revision;
        assert!(Request::checked(reader, create(), None).is_err());
        let local = Request::checked(writer, create(), Some(base)).unwrap();
        let Reply::Applied { value, changes } = host::commit(&mut project, local).unwrap() else {
            panic!("text edit cannot be a player action");
        };
        assert!(changes.rebind_selection && changes.revised);
        assert_eq!(value["revision"], project.revision);
        let id = value["node_id"].as_u64().unwrap();

        let update = |revision| {
            Request::parse(
                writer,
                "node_update",
                json!({
                    "node_id": id, "prompt": "灯光亮起", "if_revision": revision
                }),
            )
            .unwrap()
        };
        assert!(host::commit(&mut project, update(base)).is_err());
        assert_eq!(project.node(id).unwrap().prompt, "灯光渐暗");
        let remote = update(project.revision);
        host::commit(&mut project, remote).unwrap();
        assert_eq!(project.node(id).unwrap().prompt, "灯光亮起");

        let undo = Request::checked(
            writer,
            Operation::Undo(paida_service::operations::Empty {}),
            None,
        )
        .unwrap();
        host::commit(&mut project, undo).unwrap();
        assert_eq!(project.node(id).unwrap().prompt, "灯光渐暗");
        assert!(Session::open(dir.clone()).is_err());
    }
    let reopened = Session::open(dir.clone()).unwrap();
    assert_eq!(reopened.node(1).unwrap().prompt, "灯光渐暗");
    drop(reopened);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn native_and_wire_calls_require_a_grant_and_explicit_generation_consent() {
    use paida_service::operations::Generate;
    for grant in [false, true] {
        for confirm in [false, true] {
            let access = Access {
                write: true,
                allow_generation: grant,
                ..Access::default()
            };
            let expected = grant && confirm;
            for key in ["image_generate", "video_generate"] {
                let intent = Generate {
                    node_id: 1,
                    prompt: "窗边".into(),
                    service_id: None,
                    model: None,
                    reference_ids: None,
                    size: None,
                    seconds: None,
                    aspect_ratio: None,
                    resolution: None,
                    generate_audio: None,
                    seed: None,
                    confirm,
                };
                let op = if key == "video_generate" {
                    Operation::Generate(intent)
                } else {
                    Operation::ImageGenerate(intent)
                };
                assert_eq!(Request::checked(access, op, None).is_ok(), expected);
                assert_eq!(
                    Request::parse(
                        access,
                        key,
                        json!({"node_id":1,"prompt":"窗边","confirm":confirm})
                    )
                    .is_ok(),
                    expected
                );
            }
            for (name, payload) in [
                (
                    "image_retouch",
                    json!({"node_id":1,"mode":"inpaint","confirm":confirm}),
                ),
                (
                    "panorama_create",
                    json!({"node_id":1,"method":"extend","confirm":confirm}),
                ),
            ] {
                assert_eq!(Request::parse(access, name, payload).is_ok(), expected);
            }
            for key in [
                "generation_configure",
                "connection_test",
                "credential_get",
                "local_path",
            ] {
                assert!(Request::parse(access, key, json!({})).is_err());
            }
        }
    }
}

#[test]
fn the_same_upload_receipt_feeds_the_desktop_and_the_protocol() {
    let dir = std::env::temp_dir().join(format!("paida-owner-{}", uid()));
    let mut project = Session::open(dir.clone()).unwrap();
    let access = Access {
        write: true,
        ..Access::default()
    };
    let request=Request::parse(access,"media_import",json!({
        "extension":"png",
        "data_base64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIW2P4//8/AwAI/AL+KDvougAAAABJRU5ErkJggg=="
    })).unwrap();
    let Reply::Applied { value, changes } = host::commit(&mut project, request).unwrap() else {
        unreachable!()
    };
    let task = changes
        .queued
        .expect("media import must return a typed ticket");
    assert_eq!(value["task_id"], task);
    assert!(project.jobs.receipt(task).is_some());
    drop(project);
    fs::remove_dir_all(dir).unwrap();
}
