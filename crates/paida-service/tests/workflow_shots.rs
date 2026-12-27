//! A shot edit is a project operation, not a connection edit or generation grant.
#[allow(dead_code)]
#[path = "media_plan/support.rs"]
mod support;

use paida_core::{
    Session,
    canvas::Kind,
    render::{VideoMode, workflow_prompt},
};
use paida_service::{Access, dispatch::Request};
use serde_json::{Value, json};
use support::*;

#[test]
fn preview_and_submission_require_media_grants_even_for_direct_requests() {
    for field in ["video_reference_ids", "audio_reference_ids"] {
        let mut args = json!({
            "node_id":7,"prompt":"停步","video_mode":"reference","reference_ids":[]
        });
        args[field] = json!([2]);
        for name in ["generation_plan", "video_generate"] {
            if name == "video_generate" {
                args["if_input_fingerprint"] = json!("example");
                let mut declined = args.clone();
                declined["confirm"] = json!(false);
                assert!(Request::parse(full_access(), name, declined).is_err());
            }
            for grant in [
                Access::default(),
                gen_access(),
                Access {
                    write: true,
                    read_media: true,
                    ..Default::default()
                },
                Access {
                    read_media: true,
                    allow_generation: true,
                    ..Default::default()
                },
            ] {
                assert!(Request::parse(grant, name, args.clone()).is_err());
            }
            assert!(Request::parse(full_access(), name, args.clone()).is_ok());
            for key in [
                "graph",
                "base_url",
                "credential",
                "bindings",
                "enabled",
                "model_path",
                "flow",
                "workflow",
                "variant_id",
                "overrides",
                "steps",
                "cfg",
            ] {
                let mut bad = args.clone();
                bad[key] = json!("not-an-option");
                assert!(Request::parse(full_access(), name, bad).is_err(), "{key}");
            }
        }
    }
}

#[test]
fn media_chips_bind_to_their_selected_source_and_never_remap_a_dangling_label() {
    let prompt = "引用@图片[8]，按@视频[5]的动作。@音频[2]是雨声。再看@图片[8]";
    assert_eq!(
        workflow_prompt(prompt, &[3, 8], &[5], &[1, 2]).unwrap(),
        "引用<Picture 2>，按<Video 1>的动作。<Audio 2>是雨声。再看<Picture 2>"
    );
    assert_eq!(
        workflow_prompt(prompt, &[8, 3], &[5], &[2, 1]).unwrap(),
        "引用<Picture 1>，按<Video 1>的动作。<Audio 1>是雨声。再看<Picture 1>"
    );
    assert!(workflow_prompt(prompt, &[8], &[5], &[]).is_err());
    for raw in [
        "@音频[00]",
        "@视频[0]",
        "@视频[5",
        "@图片[8] @音频[2]] @图片[03]",
        "@视频[+5]",
    ] {
        assert!(workflow_prompt(raw, &[3, 8], &[5], &[2]).is_err(), "{raw}");
    }
}

fn node(s: &mut Session, id: u64) -> Value {
    call(s, Access::default(), "node_get", json!({"node_id":id})).unwrap()
}

#[test]
fn drafts_round_trip_undo_and_copy_without_enqueuing_or_exposing_service_configuration() {
    let env = IsolatedEnv::new("shot-draft");
    let project = env.base.join("proj");
    let mut s = Session::open(project.clone()).unwrap();
    let pic = s.create(Kind::Image, [0., 0.], "参考图", "").unwrap();
    let src = s.create(Kind::Video, [0., 360.], "参考视频", "").unwrap();
    let audio = s.create(Kind::Audio, [0., 720.], "参考音频", "").unwrap();
    let target = s.create(Kind::Video, [640., 0.], "镜头", "").unwrap();
    for id in [pic, src, audio] {
        s.link(id, target, true).unwrap();
    }
    let prompt = format!("@图片[{pic}] @视频[{src}] @音频[{audio}]");
    let request = json!({
        "node_id":target,"title":"雨巷","prompt":prompt,
        "shot":{"model_id":"test-video","service_id":"test-service",
            "image_reference_ids":[pic],"video_reference_ids":[src],
            "audio_reference_ids":[audio],"seconds":5,"seed":73,"aspect_ratio":"16:9",
            "alternate":{"prompt":"留出起幅","settings":{
                "video_mode":"first_last_frame","keyframes":[null,pic],
                "image_reference_ids":[]
            }}
        }
    });
    let write = Access {
        write: true,
        ..Default::default()
    };
    assert!(call(&mut s, Access::default(), "node_update", request.clone()).is_err());
    assert!(s.node(target).unwrap().shot.is_none());
    call(&mut s, write, "node_update", request.clone()).unwrap();
    let snapshot = node(&mut s, target);
    assert!(snapshot["shot"].get("flow").is_none());
    assert_eq!(snapshot["shot"]["model_id"], "test-video");
    assert_eq!(snapshot["shot"]["aspect_ratio"], "16:9");
    assert_eq!(
        snapshot["shot"]["alternate"]["settings"]["keyframes"],
        json!([null, pic])
    );
    assert!(s.undo());
    assert_eq!(s.node(target).unwrap().title, "镜头");
    assert!(s.node(target).unwrap().shot.is_none());
    assert!(s.redo());
    for (field, value) in [
        ("base_url", json!("https://invalid.invalid")),
        ("credential", json!("unknown")),
        ("workflow", json!({"graph":{}})),
        ("seconds", json!(601)),
        ("flow", json!({"variant_id":"ref","version":2})),
        ("steps", json!(15)),
        ("video_reference_ids", json!([src, src])),
        (
            "flow",
            json!({"variant_id":"same","version":1,"overrides":{"cfg":[1,2]}}),
        ),
        (
            "flow",
            json!({"variant_id":"same","version":1,"overrides":{"file":"file:///tmp"}}),
        ),
        (
            "alternate",
            json!({"prompt":"bad","settings":{"video_mode":"reference"}}),
        ),
    ] {
        let mut invalid = request.clone();
        invalid["title"] = json!("不应保存");
        invalid["shot"][field] = value;
        assert!(
            call(&mut s, write, "node_update", invalid).is_err(),
            "{field}"
        );
        assert_eq!(s.node(target).unwrap().title, "雨巷");
    }
    let copied = s
        .clone_nodes(&[pic, src, audio, target], Some([1100., 0.]), None, false)
        .unwrap();
    let ids = copied.node_ids;
    let clone = s.node(ids[3]).unwrap();
    assert_eq!(
        clone.prompt,
        format!("@图片[{}] @视频[{}] @音频[{}]", ids[0], ids[1], ids[2])
    );
    let settings = clone.shot.as_deref().unwrap();
    assert_eq!(settings.video_reference_ids, [ids[1]]);
    assert_eq!(settings.audio_reference_ids, [ids[2]]);
    assert_eq!(
        settings.alternate.as_ref().unwrap().settings.keyframes,
        Some((None, Some(ids[0])))
    );
    s.flush().unwrap();
    drop(s);
    let mut s = Session::open(project).unwrap();
    let reopened = node(&mut s, target);
    assert_eq!(reopened["shot"], snapshot["shot"]);
    assert_eq!(
        s.node(target).unwrap().shot.as_ref().unwrap().video_mode,
        VideoMode::Reference
    );
    let listed = call(&mut s, Access::default(), "task_list", json!({})).unwrap();
    assert_eq!(listed["tasks"], json!([]));
    call(
        &mut s,
        write,
        "node_update",
        json!({"node_id":target,"shot":{}}),
    )
    .unwrap();
    assert!(s.node(target).unwrap().shot.is_none());
}
