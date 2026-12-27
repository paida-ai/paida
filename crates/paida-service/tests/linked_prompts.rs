//! Integration tests for explicit upstream `text_reference_ids` across
//! `Session::linked_texts`, `render::Options`, `generation_plan`,
//! `image_generate`, and `video_generate`.
#[allow(dead_code)]
#[path = "media_plan/support.rs"]
mod support;

use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{
    Session,
    canvas::Kind,
    generation::{Capability, Catalogue, Credential, Driver, Profile, Settings},
    render::Options,
};
use paida_service::{Access, Permission, catalogue, dispatch::Request, host};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use support::*;

fn open_with_tela(env: &IsolatedEnv, base_url: &str) -> (Session, Profile) {
    let mut profile = Profile::new(Driver::Tela, "tela-lp".into());
    profile.name = "Tela Linked Mock".into();
    profile.base_url = base_url.to_owned();
    profile.model = "tela-v1".into();
    profile.capabilities = vec![
        Capability::Image,
        Capability::Edit,
        Capability::Video,
        Capability::ImageToVideo,
    ];
    profile.poll_ms = 50;
    profile.credential = Some(Credential::Env(SECRET_ENV.into()));
    let defaults = profile
        .capabilities
        .iter()
        .map(|&c| (c, "tela-lp".into()))
        .collect();
    let mut session = Session::open(env.base.join("proj")).unwrap();
    session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![profile.clone()],
        defaults,
    })
    .unwrap();
    (session, profile)
}

#[test]
fn linked_texts_plan_order_mixed_refs_submit_and_preserve_local_prompt() {
    let env = IsolatedEnv::new("happy");
    let mp4 = Arc::new(synth_mp4(&env.base, "clip.mp4"));
    let out_png = Arc::new(solid_png([16, 160, 80, 255]));
    let posts = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let (mp4_s, png_s, posts_s) = (mp4.clone(), out_png.clone(), posts.clone());
    let server = spawn_mock(move |method, target, body| {
        if method != "POST" {
            return (404, "application/json", br#"{}"#.to_vec());
        }
        let payload: Value = serde_json::from_slice(body).unwrap();
        posts_s.lock().unwrap().push((target.to_owned(), payload));
        match target {
            "/v1/images/generations" | "/v1/images/edits" => {
                let b64 = STANDARD.encode(png_s.as_slice());
                let resp = json!({ "b64_json": format!("data:image/png;base64,{b64}") });
                (200, "application/json", serde_json::to_vec(&resp).unwrap())
            }
            "/v1/videos" => (200, "video/mp4", mp4_s.as_ref().clone()),
            other => panic!("unexpected POST {other}"),
        }
    });

    let (mut s, profile) = open_with_tela(&env, &server.url);
    let t1 = s.create(Kind::Text, [0., 0.], "t1", "  雨夜  ").unwrap();
    let t2 = s.create(Kind::Text, [0., 120.], "t2", "  neon  ").unwrap();
    let blank_t = s.create(Kind::Text, [0., 240.], "blank", " \n\t ").unwrap();
    let indirect_t = s
        .create(Kind::Text, [-200., 0.], "indirect", "间接")
        .unwrap();
    let _unlinked_t = s
        .create(Kind::Text, [-200., 120.], "unlinked", "未连")
        .unwrap();
    s.link(indirect_t, t1, true).unwrap();
    let img_ref = import_png(&mut s, &solid_png([200, 20, 20, 255]));

    let img_text = s.create(Kind::Image, [300., 0.], "img-text", "").unwrap();
    let img_omit = s.create(Kind::Image, [300., 140.], "img-omit", "").unwrap();
    let img_empty = s
        .create(Kind::Image, [300., 280.], "img-empty", "")
        .unwrap();
    let img_mix = s
        .create(Kind::Image, [300., 420.], "img-mix", "LOCAL_MIX")
        .unwrap();
    let vid_node = s
        .create(Kind::Video, [600., 0.], "vid", "KEEP_VID")
        .unwrap();
    for src in [t1, t2, blank_t, img_ref] {
        s.link(src, img_text, true).unwrap();
    }
    s.link(t1, img_omit, true).unwrap();
    for src in [t1, img_ref] {
        s.link(src, img_empty, true).unwrap();
    }
    for src in [t1, t2, img_ref] {
        s.link(src, img_mix, true).unwrap();
        s.link(src, vid_node, true).unwrap();
    }

    assert_eq!(s.linked_texts(img_text), vec![t1, t2]);
    s.link(t1, img_text, false).unwrap();
    assert_eq!(s.linked_texts(img_text), vec![t2]);
    assert!(s.undo());
    assert_eq!(s.linked_texts(img_text), vec![t1, t2]);

    let opts = Options {
        text_reference_ids: vec![t2, t1],
        ..Default::default()
    };
    let core_plan = json!(s.generation_plan(img_text, Kind::Image, "", opts).unwrap());
    assert_eq!(core_plan["capability"], "edit");
    assert_eq!(core_plan["reference_ids"], json!([img_ref]));
    assert_eq!(core_plan["text_reference_ids"], json!([t2, t1]));
    assert_eq!(core_plan["text_reference_chars"], 6);

    let check_plan =
        |s: &mut Session, args: Value, cap: &str, imgs: Value, txts: Value, chars: u64| {
            let plan = call(s, gen_access(), "generation_plan", args).unwrap();
            assert_eq!(plan["capability"], cap);
            assert_eq!(plan["reference_ids"], imgs);
            assert_eq!(plan["text_reference_ids"], txts);
            assert_eq!(plan["text_reference_chars"], chars);
            assert_no_leaks(&plan, &profile, &server.url, "雨夜", &env.base);
            let blob = plan.to_string();
            assert!(!blob.contains("neon") && !blob.contains("LOCAL_PLAN_SECRET"));
        };
    check_plan(
        &mut s,
        json!({"node_id": img_text, "prompt": "", "reference_ids": [], "text_reference_ids": [t2, t1]}),
        "image",
        json!([]),
        json!([t2, t1]),
        6,
    );
    check_plan(
        &mut s,
        json!({"node_id": img_text, "prompt": "LOCAL_PLAN_SECRET", "reference_ids": [img_ref], "text_reference_ids": [t1]}),
        "edit",
        json!([img_ref]),
        json!([t1]),
        2,
    );
    check_plan(
        &mut s,
        json!({"node_id": img_text, "prompt": "LOCAL_PLAN_SECRET"}),
        "edit",
        json!([img_ref]),
        json!([]),
        0,
    );
    check_plan(
        &mut s,
        json!({"node_id": img_text, "prompt": "LOCAL_PLAN_SECRET", "text_reference_ids": []}),
        "edit",
        json!([img_ref]),
        json!([]),
        0,
    );
    check_plan(
        &mut s,
        json!({"node_id": vid_node, "prompt": "", "reference_ids": [], "text_reference_ids": [t2, t1]}),
        "video",
        json!([]),
        json!([t2, t1]),
        6,
    );
    check_plan(
        &mut s,
        json!({"node_id": vid_node, "prompt": "LOCAL_PLAN_SECRET", "reference_ids": [img_ref], "text_reference_ids": [t1]}),
        "image_to_video",
        json!([img_ref]),
        json!([t1]),
        2,
    );
    assert_eq!(posts.lock().unwrap().len(), 0);

    let jobs = [
        (
            "image_generate",
            json!({"node_id": img_text, "prompt": "", "reference_ids": [], "text_reference_ids": [t2, t1], "confirm": true}),
        ),
        (
            "image_generate",
            json!({"node_id": img_omit, "prompt": "  keep raw  ", "confirm": true}),
        ),
        (
            "image_generate",
            json!({"node_id": img_empty, "prompt": "  raw edit  ", "reference_ids": [img_ref], "text_reference_ids": [], "confirm": true}),
        ),
        (
            "image_generate",
            json!({"node_id": img_mix, "prompt": "LOCAL_MIX", "reference_ids": [img_ref], "text_reference_ids": [t2, t1], "confirm": true}),
        ),
        (
            "video_generate",
            json!({"node_id": vid_node, "prompt": "", "reference_ids": [], "text_reference_ids": [t2, t1], "confirm": true}),
        ),
        (
            "video_generate",
            json!({"node_id": vid_node, "prompt": "LOCAL_VID", "reference_ids": [img_ref], "text_reference_ids": [t1], "confirm": true}),
        ),
        (
            "video_generate",
            json!({"node_id": vid_node, "prompt": "  raw vid  ", "reference_ids": [], "text_reference_ids": [], "confirm": true}),
        ),
    ];
    for (tool, args) in jobs {
        let tid = call(&mut s, gen_access(), tool, args).unwrap()["task_id"]
            .as_u64()
            .unwrap();
        let done = wait_task(&mut s, tid);
        assert_eq!(done["status"], "completed", "{tool}: {done}");
    }

    let log = posts.lock().unwrap();
    let expected = [
        ("/v1/images/generations", "neon\n\n雨夜", None),
        ("/v1/images/generations", "  keep raw  ", None),
        ("/v1/images/edits", "  raw edit  ", Some("image")),
        (
            "/v1/images/edits",
            "neon\n\n雨夜\n\nLOCAL_MIX",
            Some("image"),
        ),
        ("/v1/videos", "neon\n\n雨夜", None),
        ("/v1/videos", "雨夜\n\nLOCAL_VID", Some("input_reference")),
        ("/v1/videos", "  raw vid  ", None),
    ];
    assert_eq!(log.len(), expected.len());
    for ((path, body), (exp_path, exp_prompt, img_key)) in log.iter().zip(expected) {
        assert_eq!(path.as_str(), exp_path);
        assert_eq!(body["prompt"], exp_prompt);
        if let Some(key) = img_key {
            assert!(
                body[key]
                    .as_str()
                    .unwrap()
                    .starts_with("data:image/png;base64,")
            );
        }
    }
    drop(log);

    assert_eq!(s.node(img_text).unwrap().prompt, "");
    assert_eq!(s.node(img_mix).unwrap().prompt, "LOCAL_MIX");
    assert_eq!(s.node(vid_node).unwrap().prompt, "KEEP_VID");
    assert_eq!(s.ordered_text_inputs(img_mix), [t2, t1]);
    assert_eq!(s.ordered_text_inputs(vid_node), [t2, t1]);
    let clips = s
        .node(vid_node)
        .unwrap()
        .roll
        .iter()
        .map(|c| c.generation.as_ref().unwrap().text_reference_ids.clone())
        .collect::<Vec<_>>();
    assert_eq!(clips, [vec![t2, t1], vec![t1], vec![]]);
}

#[test]
fn editing_an_existing_image_preserves_text_order_without_copying_or_reviving_sources() {
    let env = IsolatedEnv::new("image-repeat");
    let png = solid_png([24, 50, 90, 255]);
    let data = STANDARD.encode(&png);
    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    let server = spawn_mock(move |method, url, body| {
        assert_eq!((method, url), ("POST", "/v1/images/edits"));
        let p: Value = serde_json::from_slice(body).unwrap();
        assert_eq!(
            p["prompt"],
            "水面

白舟

雨丝"
        );
        assert!(
            p["image"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
        count.fetch_add(1, Ordering::SeqCst);
        (
            200,
            "application/json",
            serde_json::to_vec(&json!({"b64_json": data})).unwrap(),
        )
    });
    let (mut s, _) = open_with_tela(&env, &server.url);
    let white = s.create(Kind::Text, [0., 0.], "颜色", "白舟").unwrap();
    let water = s.create(Kind::Text, [0., 140.], "倒影", "水面").unwrap();
    let unused = s
        .create(Kind::Text, [0., 280.], "旁注", "不可带出")
        .unwrap();
    let original = import_png(&mut s, &png);
    for id in [white, water, unused] {
        s.link(id, original, true).unwrap();
    }
    let submit = |s: &mut Session, id| {
        call(
            s,
            gen_access(),
            "image_generate",
            json!({
                "node_id": id, "prompt": "雨丝", "reference_ids": [id],
                "text_reference_ids": [water, white], "confirm": true
            }),
        )
        .unwrap()["task_id"]
            .as_u64()
            .unwrap()
    };
    let job = submit(&mut s, original);
    let first = wait_task(&mut s, job);
    assert_eq!(first["status"], "completed", "{first}");
    let next = first["node_id"].as_u64().unwrap();
    assert_ne!(next, original);
    assert_eq!(s.ordered_text_inputs(next), [water, white]);
    assert_eq!(s.node(next).unwrap().prompt, "雨丝");
    assert!(s.board.has_link(original, next));
    assert!(!s.board.has_link(unused, next));
    s.flush().unwrap();
    let catalog = s.services.clone();
    drop(s);
    let mut s = Session::open(env.base.join("proj")).unwrap();
    s.services = catalog;
    assert_eq!(s.ordered_text_inputs(next), [water, white]);
    let job = submit(&mut s, next);
    // Job publication only happens at collect_media. This edit comes after
    // the snapshot and must not be silently reversed at publication.
    s.link(white, next, false).unwrap();
    let second = wait_task(&mut s, job);
    assert_eq!(second["status"], "completed", "{second}");
    let dest = second["node_id"].as_u64().unwrap();
    assert_eq!(s.ordered_text_inputs(dest), [water]);
    assert!(!s.board.has_link(white, dest));
    assert_eq!(s.node(dest).unwrap().prompt, "雨丝");
    assert_eq!(
        s.node(dest)
            .unwrap()
            .generation
            .as_ref()
            .unwrap()
            .text_reference_ids,
        [water, white]
    );
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    assert!(s.undo());
    assert!(s.board.get(dest).is_none());
    assert!(s.redo());
    assert_eq!(s.ordered_text_inputs(dest), [water]);
}

#[test]
fn inline_image_ids_expand_only_in_local_prompt_and_follow_actual_upload_order() {
    let env = IsolatedEnv::new("mentions");
    let png = solid_png([255, 0, 0, 255]);
    let encoded = STANDARD.encode(&png);
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    let server = spawn_mock(move |method, url, body| {
        assert_eq!((method, url), ("POST", "/v1/images/edits"));
        let p: Value = serde_json::from_slice(body).unwrap();
        log.lock().unwrap().push(p);
        (
            200,
            "application/json",
            serde_json::to_vec(&json!({"b64_json": encoded})).unwrap(),
        )
    });
    let (mut s, _) = open_with_tela(&env, &server.url);
    let a = import_png(&mut s, &png);
    let b = import_png(&mut s, &solid_png([0, 255, 0, 255]));
    let c = import_png(&mut s, &solid_png([0, 0, 255, 255]));
    let t = s
        .create(Kind::Text, [0., 0.], "剧本", "照录 @图片[999]")
        .unwrap();
    let local = format!("从@图片[{a}]移动到@图片[{b}]，回到@图片[{a}]");
    let id = s.create(Kind::Image, [126., 288.], "连拍", &local).unwrap();
    for source in [a, b, t] {
        s.link(source, id, true).unwrap();
    }
    assert_eq!(
        s.preview_media_prompt(id, &local, &[t], &[b, a], Driver::Tela)
            .unwrap(),
        "照录 @图片[999]\n\n从<Picture 2>移动到<Picture 1>，回到<Picture 2>"
    );
    assert_eq!(
        s.preview_media_prompt(id, &local, &[], &[a, b], Driver::Openai)
            .unwrap(),
        "从参考图 1移动到参考图 2，回到参考图 1"
    );
    let clone = s
        .clone_nodes(&[a, b, id], None, None, false)
        .unwrap()
        .node_ids;
    let copied = s.node(clone[2]).unwrap();
    assert_eq!(
        copied.prompt,
        format!(
            "从@图片[{}]移动到@图片[{}]，回到@图片[{}]",
            clone[0], clone[1], clone[0]
        )
    );
    assert_eq!(
        s.preview_media_prompt(copied.id, &copied.prompt, &[], &clone[..2], Driver::Tela)
            .unwrap(),
        "从<Picture 1>移动到<Picture 2>，回到<Picture 1>"
    );
    for bad in [
        local.clone(),
        format!("@图片[{c}]"),
        "@图片[1".to_owned(),
        "@图片[x]".to_owned(),
    ] {
        let req = json!({"node_id":id,"prompt":bad,"reference_ids":[b,c],"confirm":true});
        assert!(call(&mut s, gen_access(), "image_generate", req).is_err());
    }
    assert!(requests.lock().unwrap().is_empty());
    let job = call(&mut s,gen_access(),"image_generate",
        json!({"node_id":id,"prompt":local,"reference_ids":[b,a],"text_reference_ids":[t],"confirm":true})).unwrap()["task_id"].as_u64().unwrap();
    let done = wait_task(&mut s, job);
    assert_eq!(done["status"], "completed", "{done}");
    let posts = requests.lock().unwrap();
    assert_eq!(posts.len(), 1);
    assert_eq!(
        posts[0]["prompt"],
        "照录 @图片[999]\n\n从<Picture 2>移动到<Picture 1>，回到<Picture 2>"
    );
    let refs = posts[0]["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 2);
    for (i, color) in [[0u8, 255, 0, 255], [255, 0, 0, 255]].iter().enumerate() {
        let payload = refs[i]
            .as_str()
            .unwrap()
            .strip_prefix("data:image/png;base64,")
            .unwrap();
        let path = env.base.join(format!("input-{i}.png"));
        std::fs::write(&path, STANDARD.decode(payload).unwrap()).unwrap();
        let frame = paida_core::media::capture(
            std::process::Command::new(paida_core::media::binary("ffmpeg"))
                .args(["-v", "error", "-i"])
                .arg(path)
                .args([
                    "-frames:v",
                    "1",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgba",
                    "pipe:1",
                ]),
        )
        .unwrap()
        .stdout;
        assert_eq!(frame.len(), 32 * 32 * 4);
        assert!(frame.chunks_exact(4).all(|pixel| pixel == color));
    }
    assert_eq!(s.node(id).unwrap().prompt, local);
    assert_eq!(
        s.node(id).unwrap().generation.as_ref().unwrap().references,
        [b, a]
    );
}

#[test]
fn rejects_invalid_text_refs_and_stale_revision_before_submit() {
    let env = IsolatedEnv::new("reject");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_s = hits.clone();
    let server = spawn_mock(move |_, _, _| {
        hits_s.fetch_add(1, Ordering::SeqCst);
        (
            500,
            "application/json",
            br#"{"error":"unexpected"}"#.to_vec(),
        )
    });
    let (mut s, _) = open_with_tela(&env, &server.url);
    let img = s.create(Kind::Image, [0., 0.], "img", "").unwrap();
    let vid = s.create(Kind::Video, [300., 0.], "vid", "").unwrap();
    let img_ref = import_png(&mut s, &solid_png([10, 10, 10, 255]));
    let t_ok = s.create(Kind::Text, [0., 120.], "ok", "valid").unwrap();
    let blank_t = s.create(Kind::Text, [0., 240.], "blank", " \n\t ").unwrap();
    let unlinked_t = s.create(Kind::Text, [-200., 0.], "unlinked", "x").unwrap();
    let indirect_t = s
        .create(Kind::Text, [-200., 120.], "indirect", "y")
        .unwrap();
    let t_a = s
        .create(Kind::Text, [0., 360.], "a", &"a".repeat(5000))
        .unwrap();
    let t_b = s
        .create(Kind::Text, [0., 480.], "b", &"b".repeat(4000))
        .unwrap();
    s.link(indirect_t, t_ok, true).unwrap();
    for target in [img, vid] {
        for src in [t_ok, blank_t, t_a, t_b, img_ref] {
            s.link(src, target, true).unwrap();
        }
    }

    let rev = s.revision;
    let stale = rev.saturating_add(1);
    let local_long = "x".repeat(3200);
    for (tool, node) in [
        ("generation_plan", img),
        ("image_generate", img),
        ("video_generate", vid),
    ] {
        for mut payload in [
            json!({"node_id": node, "prompt": "ok", "text_reference_ids": [unlinked_t], "confirm": true}),
            json!({"node_id": node, "prompt": "ok", "text_reference_ids": [indirect_t], "confirm": true}),
            json!({"node_id": node, "prompt": "ok", "text_reference_ids": [node], "confirm": true}),
            json!({"node_id": node, "prompt": "ok", "text_reference_ids": [t_ok, t_ok], "confirm": true}),
            json!({"node_id": node, "prompt": "ok", "text_reference_ids": [img_ref], "confirm": true}),
            json!({"node_id": node, "prompt": "ok", "reference_ids": [t_ok], "confirm": true}),
            json!({"node_id": node, "prompt": "ok", "text_reference_ids": [blank_t], "confirm": true}),
            json!({"node_id": node, "prompt": "", "confirm": true}),
            json!({"node_id": node, "prompt": "  ", "text_reference_ids": [], "confirm": true}),
            json!({"node_id": node, "prompt": "", "text_reference_ids": [t_a, t_b], "confirm": true}),
            json!({"node_id": node, "prompt": local_long, "text_reference_ids": [t_a], "confirm": true}),
        ] {
            if tool == "generation_plan" {
                payload.as_object_mut().unwrap().remove("confirm");
            }
            assert!(call(&mut s, gen_access(), tool, payload).is_err(), "{tool}");
        }
        let mut stale_args = json!({"node_id": node, "prompt": "", "text_reference_ids": [t_ok], "if_revision": stale});
        if tool != "generation_plan" {
            stale_args["confirm"] = json!(true);
        }
        let err = host::commit(
            &mut s,
            Request::parse(gen_access(), tool, stale_args).unwrap(),
        )
        .unwrap_err();
        assert!(err.contains("画布已变化"), "{tool}: {err}");
        assert_eq!(s.revision, rev);
    }
    assert!(
        Request::parse(
            gen_access(),
            "generation_plan",
            json!({"node_id": img, "text_reference_ids": ["1"]})
        )
        .is_err()
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn linked_text_uses_generation_grants_and_respects_explicit_refusal() {
    let all = catalogue(full_access());
    for name in ["generation_plan", "image_generate", "video_generate"] {
        let spec = all.iter().find(|s| s.name == name).unwrap();
        assert_eq!(spec.permission, Permission::Generation);
        assert_eq!(spec.input_schema["additionalProperties"], false);
        assert!(
            spec.input_schema["properties"]
                .as_object()
                .unwrap()
                .contains_key("text_reference_ids")
        );
        let mut req = spec.input_schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str);
        assert!(!req.any(|k| k == "text_reference_ids"));
    }
    for write in [false, true] {
        for allow_generation in [false, true] {
            let access = Access {
                write,
                allow_generation,
                ..Default::default()
            };
            let allowed = write && allow_generation;
            assert_eq!(
                Request::parse(
                    access,
                    "generation_plan",
                    json!({"node_id": 1, "text_reference_ids": [2]})
                )
                .is_ok(),
                allowed
            );
            for name in ["image_generate", "video_generate"] {
                assert_eq!(
                    Request::parse(
                        access,
                        name,
                        json!({"node_id": 1, "prompt": "", "text_reference_ids": [2]})
                    )
                    .is_ok(),
                    allowed
                );
                for confirm in [false, true] {
                    assert_eq!(Request::parse(access, name, json!({"node_id": 1, "prompt": "", "text_reference_ids": [2], "confirm": confirm})).is_ok(), allowed && confirm);
                }
            }
        }
    }
    assert!(Request::parse(gen_access(), "image_generate", json!({"node_id": 1, "prompt": "", "text_reference_ids": [2], "text_body": "x", "confirm": true})).is_err());
}
