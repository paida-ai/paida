//! Exercise the project host with real imported media, bounded protocol
//! fixtures and no network access beyond loopback.
#[path = "workflow_generation/contract.rs"]
mod contract;
#[path = "workflow_generation/fixture.rs"]
mod fixture;
#[path = "workflow_generation/masked.rs"]
mod masked;
#[allow(dead_code)]
#[path = "media_plan/support.rs"]
mod media;
#[path = "workflow_generation/tela.rs"]
mod tela;
use fixture::{catalogue, import, track};
use media::*;
use paida_core::{
    Session,
    canvas::Kind,
    generation::flow,
    render::{Options, VideoMode},
};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Arc, Mutex},
};

fn payload(body: &[u8]) -> &[u8] {
    let head = body.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let line = body.windows(2).position(|w| w == b"\r\n").unwrap();
    let boundary = [&b"\r\n"[..], &body[..line]].concat();
    let tail = head
        + body[head..]
            .windows(boundary.len())
            .position(|w| w == boundary)
            .unwrap();
    &body[head..tail]
}

#[test]
fn reviewed_files_are_separate_and_changed_assets_or_options_block_all_uploads() {
    let env = IsolatedEnv::new("motion-review");
    let output = synth_mp4(&env.base, "result.mp4");
    let log = Arc::new(Mutex::new(Vec::<(String, Vec<u8>)>::new()));
    let seen = log.clone();
    let server = spawn_mock(move |method, route, body| {
        let response = match (method, route) {
            ("POST", "/api/upload/image") => {
                let ext = if body.windows(5).any(|v| v == b".mp4\"") {
                    "mp4"
                } else if body.windows(5).any(|v| v == b".wav\"") {
                    "wav"
                } else {
                    "png"
                };
                seen.lock()
                    .unwrap()
                    .push((ext.into(), payload(body).to_vec()));
                json!({"name":format!("shot.{ext}"),"type":"input","subfolder":""})
            }
            ("POST", "/api/prompt") => {
                seen.lock().unwrap().push(("prompt".into(), body.to_vec()));
                json!({"prompt_id":"task127"})
            }
            ("GET", "/api/history/task127") => json!({
                "task127":{"status":{"completed":true,"status_str":"success"},"outputs":{
                    "12":{"gifs":[{"filename":"shot-out.mp4","type":"output"}]}
                }}
            }),
            ("GET", v) if v.starts_with("/api/view?") => return (200, "video/mp4", output.clone()),
            _ => return (404, "application/json", b"{}".to_vec()),
        };
        (
            200,
            "application/json",
            serde_json::to_vec(&response).unwrap(),
        )
    });
    let project = env.base.join("film");
    let mut s = Session::open(project.clone()).unwrap();
    s.services = catalogue(&server.url);
    let pic = import_png(&mut s, &solid_png([12, 34, 56, 255]));
    let video = import(&mut s, &track(&env.base, true), "mp4");
    let audio = import(&mut s, &track(&env.base, false), "wav");
    let writing = s
        .create(Kind::Text, [0., 0.], "旁白", "文字：@图片[77]")
        .unwrap();
    let target = s.create(Kind::Video, [700., 0.], "生成", "").unwrap();
    for id in [audio, pic, writing] {
        s.link(id, target, true).unwrap();
    }
    let local = format!("以@图片[{pic}]为构图，按@视频[{video}]运动，参考@音频[{audio}]");
    let args = json!({"node_id":target,"service_id":"studio-test","model":"camera",
        "prompt":local,"reference_ids":[pic],"video_reference_ids":[video],
        "audio_reference_ids":[audio],"text_reference_ids":[writing],
        "video_mode":"reference","seconds":10,"seed":42});
    let plan =
        |s: &mut Session, input: &Value| call(s, full_access(), "generation_plan", input.clone());
    assert!(
        plan(&mut s, &args).is_err(),
        "must require a direct connection"
    );
    s.link(video, target, true).unwrap();
    for (name, value) in [
        ("video_mode", json!("first_last_frame")),
        ("video_reference_ids", json!([pic])),
        ("video_reference_ids", json!([video, video])),
        ("audio_reference_ids", json!([])),
        ("flow", json!({"variant_id":"dual","version":1})),
        (
            "flow",
            json!({"variant_id":"dual","version":2,"overrides":{"steps":9}}),
        ),
    ] {
        let mut invalid = args.clone();
        invalid[name] = value;
        assert!(plan(&mut s, &invalid).is_err(), "{name}");
    }
    let review = plan(&mut s, &args).unwrap();
    assert_eq!(review["frames"], 243);
    assert_eq!(review["fps"], 24);
    assert!(review.get("workflow").is_none());
    let catalogue_info = call(&mut s, full_access(), "generation_services", json!({})).unwrap();
    assert_eq!(catalogue_info["confirmation_required"], false);
    let public = catalogue_info.to_string();
    assert!(public.contains("reference_to_video"));
    for private in [
        "variant_id",
        "selflift",
        "Sampler",
        "weight",
        "steps",
        "graph",
        "overrides",
    ] {
        assert!(
            !public.contains(private),
            "private {private} exposed to client"
        );
    }
    assert_eq!(review["input_fingerprint"].as_str().unwrap().len(), 64);
    let safe = review.to_string();
    for hidden in [
        "127.0.0.1",
        "graph",
        "do_not_send",
        "@图片[",
        "文字：",
        "LoadAudio",
        "9.prompt",
    ] {
        assert!(!safe.contains(hidden), "leaked {hidden}");
    }
    let probe = s.generation_probe(
        target,
        Kind::Video,
        &local,
        Options {
            service_id: Some("studio-test".into()),
            model: Some("camera".into()),
            references: Some(vec![pic]),
            text_reference_ids: vec![writing],
            video_reference_ids: vec![video],
            audio_reference_ids: vec![audio],
            video_mode: Some(VideoMode::Reference),
            seconds: Some(10),
            seed: Some(42),
            ..Default::default()
        },
    );
    let background = std::thread::spawn(probe).join().unwrap().unwrap();
    assert_eq!(review["input_fingerprint"], background.input_fingerprint);
    let mut approved = args.clone();
    approved["if_input_fingerprint"] = review["input_fingerprint"].clone();
    let submit =
        |s: &mut Session, input: &Value| call(s, full_access(), "video_generate", input.clone());
    let mut unreviewed = approved.clone();
    unreviewed
        .as_object_mut()
        .unwrap()
        .remove("if_input_fingerprint");
    assert!(
        submit(&mut s, &unreviewed)
            .unwrap_err()
            .contains("if_input_fingerprint")
    );
    // Same logical model and creative input. Editing a private default
    // between preflight and submission must invalidate the original plan.
    let mut different = s.services.profiles()[0].clone();
    let parameter = different.workflows[0]
        .parameters
        .iter_mut()
        .find(|value| value.key == "weight")
        .unwrap();
    parameter.default = json!(0.7);
    s.services = paida_core::generation::Catalogue::new(paida_core::generation::Settings {
        version: 1,
        services: vec![different],
        defaults: Default::default(),
    })
    .unwrap();
    assert!(submit(&mut s, &approved).is_err());
    s.services = catalogue(&server.url);
    let mut changed = approved.clone();
    changed["seed"] = 79.into();
    assert!(submit(&mut s, &changed).is_err());
    let old = s.root.join(s.node(pic).unwrap().image.as_deref().unwrap());
    let saved = fs::read(&old).unwrap();
    fs::write(&old, solid_png([94, 37, 14, 255])).unwrap();
    assert!(submit(&mut s, &approved).is_err());
    fs::write(&old, saved).unwrap();
    let audio_file = s
        .root
        .join(&s.node(audio).unwrap().audio.as_ref().unwrap().file);
    let mut sound = fs::read(&audio_file).unwrap();
    let last = sound.len() - 10;
    sound[last] ^= 64;
    fs::write(&audio_file, &sound).unwrap();
    assert!(submit(&mut s, &approved).is_err());
    sound[last] ^= 64;
    fs::write(&audio_file, &sound).unwrap();
    assert!(log.lock().unwrap().is_empty());
    let queued = submit(&mut s, &approved).unwrap();
    let receipt = wait_task(&mut s, queued["task_id"].as_u64().unwrap());
    assert_eq!(receipt["status"], "completed", "{receipt}");
    let records = log.lock().unwrap();
    assert_eq!(
        records.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
        ["png", "mp4", "wav", "prompt"]
    );
    flow::validate_reference_video(&records[1].1, true).unwrap();
    flow::validate_reference_audio(&records[2].1).unwrap();
    let wire: Value = serde_json::from_slice(&records[3].1).unwrap();
    let graph = &wire["prompt"];
    assert_eq!(graph["9"]["inputs"]["length"], 243);
    assert_eq!(
        graph["9"]["inputs"]["prompt"],
        "文字：@图片[77]\n\n以<Picture 1>为构图，按<Video 1>运动，参考<Audio 1>"
    );
    assert_eq!(graph["11"]["inputs"]["seed"], 42);
    assert_eq!(graph["11"]["inputs"]["weight"], 0.8);
    assert!(!graph.to_string().contains("do_not_send"));
    drop(records);
    s.flush().unwrap();
    drop(s);
    let s = Session::open(project).unwrap();
    let result_node = s.node(target).unwrap();
    let prefs = result_node.shot.as_ref().unwrap();
    assert_eq!(prefs.model_id.as_deref(), Some("camera"));
    assert!(serde_json::to_value(prefs).unwrap().get("flow").is_none());
    assert_eq!(prefs.video_reference_ids, [video]);
    assert_eq!(prefs.seed, Some(42));
    assert_eq!(prefs.seconds, Some(10));
    assert_eq!(
        prefs.generate_audio, None,
        "a model setting must remain inherited"
    );
    assert_eq!(prefs.audio_reference_ids, [audio]);
    assert_eq!(result_node.prompt, local);
    let take = result_node.roll.main().unwrap();
    let origin = take.generation.as_ref().unwrap();
    assert_eq!(origin.references, vec![pic]);
    let trace = origin.workflow.as_ref().unwrap();
    assert_eq!(trace.video_reference_ids, [video]);
    assert_eq!(trace.audio_reference_ids, [audio]);
    assert_eq!(trace.plan.frames, Some(243));
    assert_eq!(trace.plan.selection.version, 2);
    assert_eq!(trace.source_fingerprints.len(), 3);
    let raw = fs::read_to_string(env.base.join("tasks.json")).unwrap();
    for private in [
        "文字：",
        "<Video 1>",
        "127.0.0.1",
        "VHS_LoadVideo",
        "ref_videos.",
    ] {
        assert!(!raw.contains(private));
    }
}

#[test]
fn explicit_reference_never_runs_the_first_frame_path_with_a_single_picture() {
    use paida_core::generation::{Capability, Catalogue, Settings, WorkflowPreset};
    let env = IsolatedEnv::new("one-image");
    let mut s = Session::open(env.base.join("story")).unwrap();
    let pic = import_png(&mut s, &solid_png([78, 102, 92, 255]));
    let target = s.create(Kind::Video, [520., 0.], "视频", "").unwrap();
    s.link(pic, target, true).unwrap();
    let base = catalogue("http://127.0.0.1:1");
    let mut profile = base.profiles()[0].clone();
    let anchor: WorkflowPreset = serde_json::from_value(json!({
        "model_id":"camera","variant_id":"start","version":1,"enabled":true,"default":true,
        "label":"单图首帧","capability":"image_to_video","frames":124,"fps":24,"durations":[5],
        "audio":"unsupported","dimensions":{"width":768,"height":448},
        "slots":[{"kind":"first","target":"4.image"}],
        "workflow":{"output_node":"6","bindings":{"prompt":["5.prompt"]},
            "graph":{
                "4":{"class_type":"LoadImage","inputs":{"image":""}},
                "5":{"class_type":"MiniMaxH3ImageToVideo","inputs":{
                    "first_frame":["4",0],"prompt":"","length":124,"width":768,"height":448}},
                "6":{"class_type":"VHS_VideoCombine","inputs":{"images":["5",0],"frame_rate":24}}
            }
        }
    }))
    .unwrap();
    profile.models[0]
        .capabilities
        .push(Capability::ImageToVideo);
    profile.workflows.push(anchor);
    profile.sync_capabilities_from_models();
    let opts = Options {
        model: Some("camera".into()),
        service_id: Some(profile.id.clone()),
        references: Some(vec![pic]),
        video_mode: Some(VideoMode::Reference),
        ..Default::default()
    };
    for enabled in [true, false] {
        profile.workflows[0].enabled = enabled;
        s.services = Catalogue::new(Settings {
            version: 1,
            services: vec![profile.clone()],
            defaults: Default::default(),
        })
        .unwrap();
        let plan = |opt: Options| s.generation_plan(target, Kind::Video, "回望", opt);
        let first = plan(Options {
            video_mode: Some(VideoMode::FirstLastFrame),
            ..opts.clone()
        })
        .unwrap();
        assert_eq!(first.capability, Capability::ImageToVideo);
        assert_eq!(first.workflow.unwrap().selection.variant_id, "start");
        if enabled {
            let refs = plan(opts.clone()).unwrap();
            assert_eq!(refs.capability, Capability::ReferenceToVideo);
            assert_eq!(refs.workflow.unwrap().selection.variant_id, "dual");
            let implicit = plan(Options {
                video_mode: None,
                ..opts.clone()
            })
            .unwrap();
            assert_eq!(implicit.capability, Capability::ImageToVideo);
            assert_ne!(implicit.input_fingerprint, refs.input_fingerprint);
            let missing = plan(Options {
                references: None,
                ..opts.clone()
            });
            assert!(missing.is_err());
        } else {
            assert!(plan(opts.clone()).is_err());
        }
    }
}

#[test]
fn retired_workflow_recovery_pins_the_original_receipt_and_rejects_a_replaced_file() {
    use paida_core::{
        generation::{Catalogue, Settings},
        jobs::journal::TaskJournal,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    let env = IsolatedEnv::new("retired-workflow");
    let output = synth_mp4(&env.base, "reply.mp4");
    let network = Arc::new(AtomicUsize::new(0));
    let posts = network.clone();
    let server = spawn_mock(move |method, route, _| {
        let reply = match (method, route) {
            ("POST", "/api/upload/image") => json!({"name":"reference.png"}),
            ("POST", "/api/prompt") => {
                posts.fetch_add(1, Ordering::SeqCst);
                json!({"prompt_id":"retired42"})
            }
            ("GET", "/api/history/retired42") => json!({
                "retired42":{"status":{"completed":true,"status_str":"success"},
                    "outputs":{"12":{"gifs":[{"filename":"v2.mp4","type":"output"}]}}}
            }),
            ("GET", p) if p.starts_with("/api/view?filename=v2.mp4") => {
                return (200, "video/mp4", output.clone());
            }
            _ => return (404, "application/json", b"{}".to_vec()),
        };
        (200, "application/json", serde_json::to_vec(&reply).unwrap())
    });
    let project = env.base.join("reopen");
    let mut s = Session::open(project.clone()).unwrap();
    s.services = catalogue(&server.url);
    let pic = import_png(&mut s, &solid_png([80, 30, 90, 255]));
    let target = s.create(Kind::Video, [480., 10.], "创建", "").unwrap();
    s.link(pic, target, true).unwrap();
    let path = s.root.join(s.node(pic).unwrap().image.as_ref().unwrap());
    let original = fs::read(&path).unwrap();
    let mut request = json!({"node_id":target,"service_id":"studio-test","model":"camera",
        "prompt":"向前一步","video_mode":"reference","reference_ids":[pic]});
    let estimate = call(&mut s, full_access(), "generation_plan", request.clone()).unwrap();
    request["confirm"] = true.into();
    request["if_input_fingerprint"] = estimate["input_fingerprint"].clone();
    let task = call(&mut s, full_access(), "video_generate", request.clone()).unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let ok = wait_task(&mut s, task);
    assert_eq!(ok["status"], "completed", "{ok}");
    // Replay the on-disk state immediately after provider acceptance.
    assert!(s.undo());
    assert!(s.node(target).unwrap().roll.is_empty());
    s.flush().unwrap();
    let mut p = s.services.profiles()[0].clone();
    p.workflows[0].enabled = false;
    drop(s);
    let file = env.base.join("tasks.json");
    let mut journal = TaskJournal::load(&file);
    let entry = journal.get_mut(task).unwrap();
    entry.status = "interrupted".to_owned();
    entry.result_take_id = None;
    entry.result_node_id = None;
    let key = entry.idempotency_key.replace("stale".into());
    journal.save(&file).unwrap();
    let mut s = Session::open(project).unwrap();
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults: Default::default(),
    })
    .unwrap();
    assert!(call(&mut s, full_access(), "video_generate", request).is_err());
    assert!(s.reconcile_task(task, false).is_err());
    journal.get_mut(task).unwrap().idempotency_key = key;
    journal.save(&file).unwrap();
    fs::write(&path, solid_png([65, 35, 75, 255])).unwrap();
    let check = s.reconcile_task(task, false).unwrap();
    let stale = wait_task(&mut s, check);
    assert_ne!(stale["status"], "completed");
    assert!(s.node(target).unwrap().roll.is_empty());
    fs::write(&path, original).unwrap();
    let restored = s.reconcile_task(task, false).unwrap();
    let result = wait_task(&mut s, restored);
    assert_eq!(result["status"], "completed", "{result}");
    assert_eq!(network.load(Ordering::SeqCst), 1);
    let n = s.node(target).unwrap();
    let origin = n.roll.main().unwrap().generation.as_ref().unwrap();
    assert_eq!(origin.workflow.as_ref().unwrap().plan.selection.version, 2);
    let draft = n.shot.as_ref().unwrap();
    assert_eq!(draft.model_id.as_deref(), Some("camera"));
    assert_eq!(draft.seed, None, "a random take must not pin a new shot");
    assert_eq!(draft.seconds, None, "default duration must remain implicit");
    assert_eq!(origin.workflow.as_ref().unwrap().plan.seconds, Some(5));
}
