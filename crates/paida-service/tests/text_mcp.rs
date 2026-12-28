//! Unit tests for `text_generate` and `text_generation_status` schema,
//! permission matrix, explicit refusal, batch isolation, and invalid payloads.
use paida_core::Session;
use paida_service::{
    Access, Operation, Permission, catalogue,
    dispatch::{self, Request},
    host,
    operations::{Task, TextGenerate},
};
use serde_json::{Value, json};
use std::collections::HashSet;

const TEXT_OPS: [&str; 2] = ["text_generate", "text_generation_status"];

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

fn director_text_access() -> Access {
    Access {
        write: true,
        allow_generation: true,
        allow_director: true,
        ..Default::default()
    }
}

fn director_media_access() -> Access {
    Access {
        write: true,
        read_media: true,
        allow_generation: true,
        allow_director: true,
        ..Default::default()
    }
}

fn write_only() -> Access {
    Access {
        write: true,
        ..Default::default()
    }
}

fn required_set(schema: &Value) -> HashSet<&str> {
    schema["required"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

#[test]
fn text_ops_catalogue_and_schema() {
    let all = catalogue(full_access());
    let again = catalogue(full_access());
    assert_eq!(all.len(), 78);
    assert_eq!(
        all.iter()
            .map(|s| (s.name, &s.input_schema))
            .collect::<Vec<_>>(),
        again
            .iter()
            .map(|s| (s.name, &s.input_schema))
            .collect::<Vec<_>>()
    );

    let names: HashSet<&str> = all.iter().map(|s| s.name).collect();
    for forbidden_stop in [
        "text_stop",
        "text_cancel",
        "text_generation_stop",
        "text_generation_cancel",
    ] {
        assert!(
            !names.contains(forbidden_stop),
            "unexpected {forbidden_stop}"
        );
    }
    assert!(
        all.iter()
            .any(|s| s.name == "task_get" && s.permission == Permission::Read)
    );
    assert!(
        all.iter()
            .any(|s| s.name == "task_cancel" && s.permission == Permission::Write)
    );

    for name in TEXT_OPS {
        let spec = all.iter().find(|s| s.name == name).unwrap();
        assert_eq!(spec.permission, Permission::Director);
        assert_eq!(spec.input_schema["type"], "object");
        assert_eq!(spec.input_schema["additionalProperties"], false);
    }

    let gen_spec = all.iter().find(|s| s.name == "text_generate").unwrap();
    let gen_props = gen_spec.input_schema["properties"].as_object().unwrap();
    for field in [
        "node_id",
        "instruction",
        "service",
        "model",
        "references",
        "include_current",
        "include_images",
        "reasoning_level",
        "confirm",
        "if_revision",
    ] {
        assert!(
            gen_props.contains_key(field),
            "text_generate missing {field}"
        );
    }
    assert_eq!(
        required_set(&gen_spec.input_schema),
        HashSet::from(["node_id", "instruction"])
    );

    let status_spec = all
        .iter()
        .find(|s| s.name == "text_generation_status")
        .unwrap();
    let status_props = status_spec.input_schema["properties"].as_object().unwrap();
    for field in ["task_id", "if_revision"] {
        assert!(
            status_props.contains_key(field),
            "text_generation_status missing {field}"
        );
    }
    assert_eq!(
        required_set(&status_spec.input_schema),
        HashSet::from(["task_id"])
    );
}

#[test]
fn text_ops_full_permission_matrix_wire_and_typed() {
    for write in [false, true] {
        for read_media in [false, true] {
            for allow_generation in [false, true] {
                for allow_director in [false, true] {
                    for allow_copy in [false, true] {
                        for desktop in [false, true] {
                            let access = Access {
                                write,
                                read_media,
                                allow_generation,
                                allow_director,
                                allow_copy,
                                desktop,
                            };
                            let dir_ok = write && allow_generation && allow_director;
                            let list = catalogue(access);
                            for op in TEXT_OPS {
                                assert_eq!(
                                    list.iter().any(|s| s.name == op),
                                    dir_ok,
                                    "{op} {access:?}"
                                );
                            }

                            assert_eq!(
                                Request::parse(
                                    access,
                                    "text_generation_status",
                                    json!({"task_id": 1})
                                )
                                .is_ok(),
                                dir_ok,
                                "status wire {access:?}"
                            );
                            assert_eq!(
                                Request::checked(
                                    access,
                                    Operation::TextGenerationStatus(Task { task_id: 1 }),
                                    None
                                )
                                .is_ok(),
                                dir_ok,
                                "status typed {access:?}"
                            );

                            // Omitting the legacy flag never bypasses the caller's grants.
                            assert_eq!(
                                Request::parse(
                                    access,
                                    "text_generate",
                                    json!({"node_id": 1, "instruction": "润色"})
                                )
                                .is_ok(),
                                dir_ok,
                                "direct request {access:?}"
                            );
                            // Omitted include_images defaults to false and does not need read_media.
                            assert_eq!(
                                Request::parse(
                                    access,
                                    "text_generate",
                                    json!({"node_id": 1, "instruction": "润色", "confirm": true})
                                )
                                .is_ok(),
                                dir_ok,
                                "default include_images {access:?}"
                            );

                            for include_images in [false, true] {
                                for confirm in [false, true] {
                                    let expected =
                                        dir_ok && confirm && (!include_images || read_media);
                                    assert_eq!(
                                        Request::parse(
                                            access,
                                            "text_generate",
                                            json!({
                                                "node_id": 1,
                                                "instruction": "润色",
                                                "include_images": include_images,
                                                "confirm": confirm,
                                            })
                                        )
                                        .is_ok(),
                                        expected,
                                        "gen wire img={include_images} confirm={confirm} {access:?}"
                                    );
                                    let typed = Operation::TextGenerate(TextGenerate {
                                        node_id: 1,
                                        instruction: "润色".into(),
                                        service: None,
                                        model: None,
                                        references: vec![],
                                        include_current: false,
                                        include_images,
                                        reasoning_level: None,
                                        confirm,
                                    });
                                    assert_eq!(
                                        Request::checked(access, typed, None).is_ok(),
                                        expected,
                                        "gen typed img={include_images} confirm={confirm} {access:?}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn text_ops_reject_invalid_requests_unknown_fields_and_batch_bypass() {
    let media_dir = director_media_access();
    let text_dir = director_text_access();

    let full_payload = json!({
        "node_id": 7,
        "instruction": "改写结尾",
        "service": "svc-text",
        "model": "text-v1",
        "references": [1, 2],
        "include_current": true,
        "include_images": true,
        "reasoning_level": "low",
        "confirm": true,
        "if_revision": 3
    });
    assert!(Request::parse(media_dir, "text_generate", full_payload.clone()).is_ok());
    assert!(Request::parse(text_dir, "text_generate", full_payload).is_err());

    for non_obj in [json!([]), json!(null), json!("hi"), json!(42)] {
        assert!(Request::parse(media_dir, "text_generate", non_obj.clone()).is_err());
        assert!(Request::parse(media_dir, "text_generation_status", non_obj).is_err());
    }

    for bad_gen in [
        json!({}),
        json!({"node_id": 1, "confirm": true}),
        json!({"instruction": "润色", "confirm": true}),
        json!({"node_id": "1", "instruction": "润色", "confirm": true}),
        json!({"node_id": -1, "instruction": "润色", "confirm": true}),
        json!({"node_id": 1, "instruction": 123, "confirm": true}),
        json!({"node_id": 1, "instruction": "润色", "references": ["1"], "confirm": true}),
        json!({"node_id": 1, "instruction": "润色", "references": null, "confirm": true}),
        json!({"node_id": 1, "instruction": "润色", "include_current": "true", "confirm": true}),
        json!({"node_id": 1, "instruction": "润色", "include_images": 1, "confirm": true}),
        json!({"node_id": 1, "instruction": "润色", "confirm": "true"}),
        json!({"node_id": 1, "instruction": "润色", "confirm": 1}),
        json!({"node_id": 1, "instruction": "润色", "confirm": true, "if_revision": -1}),
        json!({"node_id": 1, "instruction": "润色", "confirm": true, "if_revision": "1"}),
    ] {
        assert!(
            Request::parse(media_dir, "text_generate", bad_gen.clone()).is_err(),
            "accepted bad text_generate: {bad_gen}"
        );
    }

    for field in [
        "host_path",
        "url",
        "api_key",
        "headers",
        "body",
        "reasoning_mapping",
        "reasoning_effort",
        "system_prompt",
        "tools",
        "data_base64",
    ] {
        let mut payload = json!({"node_id": 1, "instruction": "润色", "confirm": true});
        payload[field] = json!("untrusted");
        assert!(
            Request::parse(media_dir, "text_generate", payload).is_err(),
            "accepted unknown field {field}"
        );
    }

    for bad_status in [
        json!({}),
        json!({"task_id": "1"}),
        json!({"task_id": -1}),
        json!({"task_id": 1.5}),
        json!({"task_id": null}),
        json!({"task_id": 1, "if_revision": "bad"}),
        json!({"task_id": 1, "include_content": true}),
        json!({"task_id": 1, "prompt": "leak"}),
        json!({"task_id": 1, "host_path": "/etc/passwd"}),
        json!({"task_id": 1, "confirm": true}),
    ] {
        assert!(
            Request::parse(media_dir, "text_generation_status", bad_status.clone()).is_err(),
            "accepted bad text_generation_status: {bad_status}"
        );
    }

    for stop_op in [
        "text_stop",
        "text_cancel",
        "text_generation_stop",
        "text_generation_cancel",
    ] {
        assert!(Request::parse(full_access(), stop_op, json!({"task_id": 1})).is_err());
    }

    // canvas_batch must not allow invoking or bypassing authorization for text ops.
    for access in [full_access(), write_only()] {
        for edit in [
            json!({"action": "text_generate", "node_id": 1, "instruction": "绕过", "confirm": true}),
            json!({"action": "text_generate", "node_id": 1, "instruction": "绕过", "include_images": true, "confirm": true}),
            json!({"action": "text_generation_status", "task_id": 1}),
        ] {
            assert!(
                Request::parse(access, "canvas_batch", json!({"edits": [edit]})).is_err(),
                "batch bypassed {access:?}"
            );
        }
    }
}

#[test]
fn text_ops_reject_stale_revision_and_missing_targets_without_network() {
    let mut session = Session::default();
    let base = session.revision;
    let stale = base.saturating_add(1);
    let access = director_media_access();

    for (name, args) in [
        (
            "text_generate",
            json!({
                "node_id": 1,
                "instruction": "润色",
                "confirm": true,
                "if_revision": stale,
            }),
        ),
        (
            "text_generation_status",
            json!({"task_id": 1, "if_revision": stale}),
        ),
    ] {
        let req = Request::parse(access, name, args).unwrap();
        let err = host::commit(&mut session, req).unwrap_err();
        assert!(err.contains("画布已变化"), "{name}: {err}");
        assert_eq!(session.revision, base);
    }

    let missing_task = Request::parse(
        access,
        "text_generation_status",
        json!({"task_id": 999_999}),
    )
    .unwrap();
    assert!(dispatch::execute(&mut session, missing_task).is_err());

    let missing_node = Request::parse(
        access,
        "text_generate",
        json!({"node_id": 999_999, "instruction": "润色", "confirm": true}),
    )
    .unwrap();
    assert!(dispatch::execute(&mut session, missing_node).is_err());
    assert_eq!(session.revision, base);
}
