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
        square_text: false,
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
fn native_and_wire_media_commands_require_a_grant_and_respect_explicit_refusal() {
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
                    if_input_fingerprint: None,
                    node_id: 1,
                    prompt: "窗边".into(),
                    service_id: None,
                    model: None,
                    reference_ids: None,
                    text_reference_ids: Vec::new(),
                    video_reference_ids: Vec::new(),
                    audio_reference_ids: Vec::new(),
                    video_mode: None,
                    size: None,
                    seconds: None,
                    aspect_ratio: None,
                    resolution: None,
                    generate_audio: None,
                    seed: None,
                    confirm,
                    ..Default::default()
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
fn submit_defaults_apply_only_to_authorized_generation_commands() {
    let caller = Access {
        write: true,
        allow_generation: true,
        allow_director: true,
        ..Access::default()
    };
    let ops = paida_service::catalogue(caller);
    for (name, args) in [
        ("image_generate", json!({"node_id":1,"prompt":"窗边"})),
        ("video_generate", json!({"node_id":1,"prompt":"镜头推进"})),
        ("image_retouch", json!({"node_id":1,"mode":"inpaint"})),
        ("panorama_create", json!({"node_id":1,"method":"extend"})),
        (
            "audio_generate",
            json!({"node_id":1,"prompt":"雨声","capability":"sound_effect"}),
        ),
        ("director_send", json!({"prompt":"列出机位"})),
        ("text_generate", json!({"node_id":1,"instruction":"润色"})),
        (
            "director_generation_submit",
            json!({
                "thread_id":1,"message_id":2,"call_id":"proposal","plan_id":"local-plan"
            }),
        ),
    ] {
        let spec = ops.iter().find(|spec| spec.name == name).unwrap();
        let schema = &spec.input_schema;
        assert_eq!(schema["properties"]["confirm"]["default"], true, "{name}");
        assert!(
            !schema["required"]
                .as_array()
                .unwrap()
                .contains(&json!("confirm"))
        );
        let direct = |access| Request::parse(access, name, args.clone()).is_ok();
        assert!(direct(caller), "{name}");
        assert!(
            !direct(Access {
                write: false,
                ..caller
            }),
            "{name}"
        );
        assert!(
            !direct(Access {
                allow_generation: false,
                ..caller
            }),
            "{name}"
        );
        assert_eq!(
            direct(Access {
                allow_director: false,
                ..caller
            }),
            spec.permission != paida_service::Permission::Director,
            "{name}"
        );
        for value in [
            json!(true),
            json!(false),
            json!(null),
            json!(0),
            json!("true"),
        ] {
            let mut old = args.clone();
            old["confirm"] = value.clone();
            assert_eq!(
                Request::parse(caller, name, old).is_ok(),
                value == true,
                "{name} {value}"
            );
        }
        let mut override_attempt = args;
        override_attempt["credential"] = json!("untrusted");
        assert!(
            Request::parse(caller, name, override_attempt).is_err(),
            "{name}"
        );
    }

    // A direct request never opts the caller into sending protected media.
    for (name, args) in [
        (
            "text_generate",
            json!({"node_id":1,"instruction":"润色","include_images":true}),
        ),
        (
            "director_send",
            json!({"prompt":"参考","include_images":true}),
        ),
        (
            "video_generate",
            json!({"node_id":1,"video_reference_ids":[2]}),
        ),
        (
            "video_generate",
            json!({"node_id":1,"audio_reference_ids":[2]}),
        ),
    ] {
        assert!(
            Request::parse(caller, name, args.clone()).is_err(),
            "{name}"
        );
        assert!(
            Request::parse(
                Access {
                    read_media: true,
                    ..caller
                },
                name,
                args
            )
            .is_ok(),
            "{name}"
        );
    }
    // Offline image changes still use only write permission.
    let writer = Access {
        write: true,
        ..Access::default()
    };
    assert!(Request::parse(writer, "image_retouch", json!({"node_id":1,"mode":"tint"})).is_ok());
    assert!(
        Request::parse(
            writer,
            "panorama_create",
            json!({"node_id":1,"method":"frame"})
        )
        .is_ok()
    );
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

#[test]
fn square_text_is_an_authorized_opt_in_and_does_not_change_existing_layouts() {
    use paida_core::canvas::Kind;
    let reader = Access::default();
    let writer = Access {
        write: true,
        ..reader
    };
    let mut s = Session::default();
    let args = json!({"kind":"text", "position":[0,0], "square_text":true});
    assert!(Request::parse(reader, "node_create", args.clone()).is_err());
    let make = |data| Request::parse(writer, "node_create", data).unwrap();
    let base = s.revision;
    let mut stale = args.clone();
    stale["if_revision"] = json!(base);
    host::commit(&mut s, make(args.clone())).unwrap();
    assert!(host::commit(&mut s, make(stale)).is_err());
    assert_eq!(s.node(1).unwrap().size, Kind::Text.blank_size());
    assert!(s.undo());
    assert!(s.board.nodes.is_empty());
    assert!(s.redo());
    assert_eq!(s.node(1).unwrap().size, [336., 336.]);
    let mut bad = args;
    bad["kind"] = json!("image");
    assert!(host::commit(&mut s, make(bad)).is_err());
    assert_eq!(s.board.nodes.len(), 1);
    host::commit(&mut s, make(json!({"kind":"text", "position":[480,0]}))).unwrap();
    assert_eq!(s.node(2).unwrap().size, [252., 138.]);
}

#[test]
fn paper_changes_share_authorization_undo_and_persistence_with_text() {
    use paida_core::canvas::{Board, Kind, TextPaper};
    use paida_service::dispatch::execute;
    let dir = std::env::temp_dir().join(format!("paida-paper-{}", uid()));
    let reader = Access::default();
    let writer = Access {
        write: true,
        ..reader
    };
    let set = |value| Request::parse(writer, "node_update", value).unwrap();
    let tinted = json!({"node_id": 1, "paper": "yellow", "prompt": "灯光亮起"});
    assert!(Request::parse(reader, "node_update", tinted.clone()).is_err());
    assert!(Request::parse(writer, "node_update", json!({"node_id":1, "paper":"rgb"})).is_err());
    {
        let mut s = Session::open(dir.clone()).unwrap();
        s.create_writing_card([1., 2.], "文本 1", "夜景", None)
            .unwrap();
        s.create(Kind::Image, [400., 2.], "站台", "").unwrap();
        let mut old = serde_json::to_value(&s.board).unwrap();
        assert!(old["nodes"]["1"].get("paper").is_none());
        let before = Board::from_json(&serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!(before.get(1).unwrap().paper, TextPaper::Default);
        old["nodes"]["2"]["paper"] = json!("green");
        assert!(Board::from_json(&serde_json::to_vec(&old).unwrap()).is_err());
        let rev = s.revision;
        let bad = json!({"node_id":2, "title":"不能改名", "paper":"blue"});
        assert!(execute(&mut s, set(bad)).is_err());
        assert_eq!(s.revision, rev);
        assert_eq!(s.node(2).unwrap().title, "站台");
        execute(&mut s, set(tinted)).unwrap();
        assert_eq!(s.node(1).unwrap().paper, TextPaper::Yellow);
        assert!(s.undo());
        assert_eq!(s.node(1).unwrap().paper, TextPaper::Default);
        assert_eq!(s.node(1).unwrap().prompt, "夜景");
        assert!(s.redo());
        assert_eq!(s.node(1).unwrap().prompt, "灯光亮起");
        execute(&mut s, set(json!({"node_id":1, "title":"开场"}))).unwrap();
        assert_eq!(s.node(1).unwrap().paper, TextPaper::Yellow);
        let copy = s.duplicate(1).unwrap();
        assert_eq!(s.node(copy).unwrap().paper, TextPaper::Yellow);
        execute(&mut s, set(json!({"node_id":copy, "paper":"default"}))).unwrap();
        assert_eq!(s.node(copy).unwrap().paper, TextPaper::Default);
        let get = Request::parse(reader, "node_get", json!({"node_id":1})).unwrap();
        assert_eq!(execute(&mut s, get).unwrap()["paper"], "yellow");
        execute(
            &mut s,
            Request::parse(writer, "project_save", json!({})).unwrap(),
        )
        .unwrap();
    }
    let s = Session::open(dir.clone()).unwrap();
    assert_eq!(s.node(1).unwrap().paper, TextPaper::Yellow);
    assert_eq!(s.node(1).unwrap().size, Kind::Text.blank_size());
    assert_eq!(s.node(3).unwrap().paper, TextPaper::Default);
    drop(s);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tags_are_typed_project_edits_for_all_node_kinds_and_round_trip_as_one_change() {
    use paida_core::canvas::{Kind, NodeTag, TextPaper};
    use paida_service::dispatch::execute;
    let dir = std::env::temp_dir().join(format!("paida-tag-{}", uid()));
    let reader = Access::default();
    let writer = Access {
        write: true,
        ..reader
    };
    let value = json!({"node_id":1, "tag":"orange"});
    assert!(Request::parse(reader, "node_update", value.clone()).is_err());
    assert!(Request::parse(writer, "node_update", json!({"node_id":1, "tag":99})).is_err());
    let set = |args| Request::parse(writer, "node_update", args).unwrap();
    {
        let mut s = Session::open(dir.clone()).unwrap();
        for kind in [Kind::Text, Kind::Image, Kind::Video, Kind::Audio] {
            let id = s.create(kind, [0., 1.], "测试", "").unwrap();
            assert_eq!(s.node(id).unwrap().tag, NodeTag::None);
            execute(&mut s, set(json!({"node_id":id, "tag":"teal"}))).unwrap();
            assert_eq!(s.node(id).unwrap().tag, NodeTag::Teal);
        }
        let base = s.revision;
        let dual = json!({"node_id":1, "tag":"yellow", "paper":"blue", "if_revision":base});
        execute(&mut s, set(dual.clone())).unwrap();
        assert!(execute(&mut s, set(dual)).is_err());
        assert!(s.undo());
        assert_eq!(s.node(1).unwrap().tag, NodeTag::Teal);
        assert_eq!(s.node(1).unwrap().paper, TextPaper::Default);
        assert!(s.redo());
        assert_eq!(s.node(1).unwrap().paper, TextPaper::Blue);
        assert_eq!(s.node(1).unwrap().tag, NodeTag::Yellow);
        let id = s.duplicate(1).unwrap();
        assert_eq!(s.node(id).unwrap().tag, NodeTag::Yellow);
        execute(&mut s, set(json!({"node_id":id, "tag":"none"}))).unwrap();
        assert_eq!(s.node(id).unwrap().tag, NodeTag::None);
        assert_eq!(s.node(id).unwrap().paper, TextPaper::Blue);
        let get = Request::parse(reader, "node_get", json!({"node_id":1})).unwrap();
        assert_eq!(execute(&mut s, get).unwrap()["tag"], "yellow");
        let bad = json!({"edits":[
            {"action":"text","node_id":1,"tag":"purple"},
            {"action":"text","node_id":2,"paper":"yellow"}
        ]});
        assert!(execute(&mut s, Request::parse(writer, "canvas_batch", bad).unwrap()).is_err());
        assert_eq!(s.node(1).unwrap().tag, NodeTag::Yellow);
        execute(
            &mut s,
            Request::parse(writer, "project_save", json!({})).unwrap(),
        )
        .unwrap();
    }
    let s = Session::open(dir.clone()).unwrap();
    assert_eq!(s.node(1).unwrap().tag, NodeTag::Yellow);
    assert_eq!(s.node(4).unwrap().tag, NodeTag::Teal);
    assert_eq!(s.node(5).unwrap().tag, NodeTag::None);
    drop(s);
    fs::remove_dir_all(dir).unwrap();
}
