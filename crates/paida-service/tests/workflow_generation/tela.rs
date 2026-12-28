//! The canvas and API request the same shot. Only a configured model may
//! translate it to a specific Tela contract, even on a shared connection.
use super::*;
use paida_core::{
    generation::{Capability, Catalogue, Profile, Settings},
    jobs::journal::TaskJournal,
};
use paida_service::Access;

fn install(s: &mut Session, profile: Profile) {
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults: Default::default(),
    })
    .unwrap();
}

fn inspect(s: &mut Session, args: &Value) -> Value {
    let result = call(s, full_access(), "generation_plan", args.clone()).unwrap();
    assert_eq!(result["input_fingerprint"].as_str().unwrap().len(), 64);
    for hidden in [
        "workflow",
        "first_frame",
        "refs",
        "audios",
        "videos",
        "tela",
    ] {
        assert!(result.get(hidden).is_none(), "{hidden}");
    }
    result
}

fn submit(s: &mut Session, mut args: Value, estimate: &Value) -> Result<u64, String> {
    args["if_input_fingerprint"] = estimate["input_fingerprint"].clone();
    let queued = call(s, full_access(), "video_generate", args)?;
    Ok(queued["task_id"].as_u64().unwrap())
}

#[test]
fn tela_single_photo_retains_intent_and_rejects_stale_or_unconfigured_bindings() {
    let env = IsolatedEnv::new("tela-one-photo");
    let log = Arc::new(Mutex::new(Vec::<Value>::new()));
    let seen = log.clone();
    let mp4 = synth_mp4(&env.base, "take.mp4");
    let server = spawn_mock(move |method, route, body| {
        assert_eq!((method, route), ("POST", "/v1/videos"));
        seen.lock()
            .unwrap()
            .push(serde_json::from_slice(body).unwrap());
        (200, "video/mp4", mp4.clone())
    });
    let root = env.base.join("story");
    let mut s = Session::open(root.clone()).unwrap();
    let camera = fixture::tela(&server.url);
    install(&mut s, camera.clone());
    let photo = import_png(&mut s, &solid_png([13, 49, 81, 255]));
    let blank = s.create(Kind::Image, [300., 300.], "远景", "").unwrap();
    let image_plan = inspect(
        &mut s,
        &json!({
            "node_id":blank, "service_id":"local-tela", "model":"movie",
            "reference_ids":[], "prompt":"海岸", "size":{"width":1280, "height":720}
        }),
    );
    assert_eq!(image_plan["size"], json!({"width":1280, "height":736}));
    for property in ["frames", "fps", "seconds", "generate_audio"] {
        assert!(image_plan[property].is_null(), "image has {property}");
    }
    let services = call(&mut s, full_access(), "generation_services", json!({})).unwrap();
    assert_eq!(services["confirmation_required"], false);
    let schema = services.to_string();
    for private in [
        "variant_id",
        "force_reference_audio",
        "127.0.0.1",
        "tela-h3",
    ] {
        assert!(
            !schema.contains(private),
            "model internals exposed in catalogue: {private}"
        );
    }
    let shot = s.create(Kind::Video, [300., 0.], "经过", "").unwrap();
    s.link(photo, shot, true).unwrap();
    let first = json!({
        "node_id":shot, "service_id":"local-tela", "model":"movie",
        "reference_ids":[photo], "video_mode":"first_last_frame",
        "prompt":"沿着站台移动", "aspect_ratio":"5:3", "resolution":"384P",
        "generate_audio":false, "seed":29
    });
    let mut reference = first.clone();
    reference["video_mode"] = json!("reference");
    let classify = |s: &Session, mode| {
        paida_core::render::capability_for_services(
            &s.services,
            Some("local-tela"),
            Kind::Video,
            1,
            mode,
        )
        .unwrap()
    };
    assert_eq!(
        classify(&s, Some(VideoMode::Reference)),
        Capability::ReferenceToVideo
    );
    assert_eq!(
        classify(&s, Some(VideoMode::FirstLastFrame)),
        Capability::ImageToVideo
    );
    assert_eq!(classify(&s, None), Capability::ImageToVideo);
    let first_plan = inspect(&mut s, &first);
    let reference_plan = inspect(&mut s, &reference);
    assert_eq!(first_plan["capability"], "image_to_video");
    assert_eq!(reference_plan["capability"], "reference_to_video");
    assert_ne!(
        first_plan["input_fingerprint"],
        reference_plan["input_fingerprint"]
    );
    for plan in [&first_plan, &reference_plan] {
        assert_eq!(plan["size"], json!({"width":640,"height":384}));
        assert_eq!(plan["frames"], 56);
        assert_eq!(plan["seconds"], 2);
        assert_eq!(plan["fps"], 24);
        assert_eq!(plan["generate_audio"], false);
    }
    // Changing the mode, the model parameters or the service binding
    // invalidates a preview even if both requests contain the same PNG.
    assert!(submit(&mut s, reference.clone(), &first_plan).is_err());
    let mut changed = camera.clone();
    changed.models[0].tela.as_mut().unwrap().default_seconds = 5;
    install(&mut s, changed);
    assert_eq!(inspect(&mut s, &first)["frames"], 124);
    assert!(submit(&mut s, first.clone(), &first_plan).is_err());
    let mut legacy = camera.clone();
    legacy.models[0].tela = None;
    install(&mut s, legacy);
    assert_eq!(
        classify(&s, Some(VideoMode::Reference)),
        Capability::ImageToVideo
    );
    let legacy_plan = call(&mut s, full_access(), "generation_plan", reference.clone()).unwrap();
    assert_eq!(legacy_plan["capability"], "image_to_video");
    assert!(legacy_plan.get("input_fingerprint").is_none());
    assert!(submit(&mut s, reference.clone(), &reference_plan).is_err());
    install(&mut s, camera);
    for invalid in [
        json!({"frames":56}),
        json!({"audio":"forced"}),
        json!({"refs":[]}),
        json!({"tela":{"force_reference_audio":true}}),
        json!({"first_frame":"fake"}),
        json!({"videos":[]}),
        json!({"audios":[]}),
        json!({"size":{"width":1280,"height":720}}),
        json!({"video_reference_ids":[photo]}),
        json!({"seconds":16}),
        json!({"seed":0}),
    ] {
        let mut bad = first.clone();
        bad.as_object_mut()
            .unwrap()
            .extend(invalid.as_object().unwrap().clone());
        assert!(call(&mut s, full_access(), "generation_plan", bad.clone()).is_err());
        assert!(submit(&mut s, bad, &first_plan).is_err());
    }
    assert!(log.lock().unwrap().is_empty());
    for (args, plan) in [(first, first_plan), (reference, reference_plan)] {
        let id = submit(&mut s, args, &plan).unwrap();
        let done = wait_task(&mut s, id);
        assert_eq!(done["status"], "completed", "{done}");
    }
    let records = log.lock().unwrap();
    assert_eq!(records.len(), 2);
    let actual = records[0]["first_frame"].as_str().unwrap();
    assert!(actual.starts_with("data:image/png;base64,"));
    assert!(records[0].get("refs").is_none());
    assert!(records[0].get("last_frame").is_none());
    assert!(records[1].get("first_frame").is_none());
    assert_eq!(records[1]["refs"], json!([actual]));
    for body in records.iter() {
        assert!(body.get("input_reference").is_none());
        assert_eq!(body["size"], "640x384");
        assert_eq!(body["frames"], 56);
        assert_eq!(body["audio"], "none");
        assert_eq!(body["seed"], 29);
    }
    drop(records);
    s.flush().unwrap();
    drop(s);
    let s = Session::open(root).unwrap();
    let node = s.node(shot).unwrap();
    let draft = node.shot.as_ref().unwrap();
    assert_eq!(draft.keyframes, Some((Some(photo), None)));
    assert_eq!(draft.video_mode, VideoMode::FirstLastFrame);
    assert_eq!(draft.seconds, None, "inherited duration stays editable");
    assert_eq!(draft.seed, Some(29));
    let main = node.roll.main().unwrap().id;
    let clips: Vec<_> = node.roll.iter().collect();
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0].id, main);
    for (clip, cap) in clips
        .iter()
        .zip([Capability::ImageToVideo, Capability::ReferenceToVideo])
    {
        let origin = clip.generation.as_ref().unwrap();
        assert_eq!(origin.capability, cap);
        assert_eq!(origin.references, [photo]);
        let wf = origin.workflow.as_ref().unwrap();
        assert_eq!(wf.plan.capability, cap);
        assert_eq!(wf.plan.seconds, Some(2));
        assert_eq!(wf.plan.frames, Some(56));
        assert_eq!(wf.plan.fps, Some(24));
        assert_eq!(wf.requested.as_ref().unwrap().seconds, None);
    }
}

#[test]
fn interrupted_tela_reference_reopens_with_one_order_and_the_original_audio() {
    let env = IsolatedEnv::new("tela-recover");
    let root = env.base.join("story");
    let mut s = Session::open(root.clone()).unwrap();
    let audio = import(&mut s, &track(&env.base, false), "wav");
    let shot = s.create(Kind::Video, [420., 0.], "独白", "").unwrap();
    s.link(audio, shot, true).unwrap();
    // Linking an image must not opt it into an audio-only reference request.
    let unused = import_png(&mut s, &solid_png([55, 41, 62, 255]));
    s.link(unused, shot, true).unwrap();
    let output = synth_mp4(&env.base, "reply.mp4");
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = log.clone();
    let server = spawn_mock(move |method, route, body| {
        let mut visits = seen.lock().unwrap();
        visits.push(format!("{method} {route}"));
        let response = match (method, route) {
            ("POST", "/v1/videos") => {
                let data: Value = serde_json::from_slice(body).unwrap();
                assert_eq!(data["audio"], "generate");
                assert_eq!(data["prompt"], "平静地听完<Audio 1>");
                assert_eq!(data["frames"], 192);
                assert!(data["seed"].as_u64().unwrap() > 0);
                assert_eq!(data["audios"].as_array().unwrap().len(), 1);
                assert!(data.get("refs").is_none() && data.get("videos").is_none());
                json!({"id":"already-accepted","status":"queued"})
            }
            // The connection was lost after acceptance. Return an incomplete
            // status rather than a terminal failure. Never accept a resubmit.
            ("GET", "/v1/videos/already-accepted") => match visits.len() {
                2 => json!({"id":"already-accepted"}),
                3 => json!({"id":"already-accepted","status":"in_progress"}),
                _ => json!({"id":"already-accepted","status":"completed"}),
            },
            ("GET", "/v1/videos/already-accepted/content") => {
                return (200, "video/mp4", output.clone());
            }
            _ => return (404, "application/json", b"{}".to_vec()),
        };
        (
            200,
            "application/json",
            serde_json::to_vec(&response).unwrap(),
        )
    });
    let profile = fixture::tela(&server.url);
    install(&mut s, profile.clone());
    let args = json!({"service_id":"local-tela","model":"movie","node_id":shot,
        "video_mode":"reference","audio_reference_ids":[audio],
        "prompt":format!("平静地听完@音频[{audio}]"),"seconds":8});
    let review = inspect(&mut s, &args);
    assert_eq!(review["capability"], "reference_to_video");
    let probe = s.generation_probe(
        shot,
        Kind::Video,
        args["prompt"].as_str().unwrap(),
        Options {
            service_id: Some("local-tela".into()),
            model: Some("movie".into()),
            references: Some(vec![]),
            audio_reference_ids: vec![audio],
            video_mode: Some(VideoMode::Reference),
            seconds: Some(8),
            ..Default::default()
        },
    );
    let background = std::thread::spawn(probe).join().unwrap().unwrap();
    assert_eq!(review["input_fingerprint"], background.input_fingerprint);
    let mut silent = args.clone();
    silent["generate_audio"] = false.into();
    assert!(call(&mut s, full_access(), "generation_plan", silent).is_err());
    let mut forced = profile.clone();
    forced.models[0]
        .tela
        .as_mut()
        .unwrap()
        .force_reference_audio = true;
    install(&mut s, forced.clone());
    let locked = inspect(&mut s, &args);
    assert_eq!(review["generate_audio"], locked["generate_audio"]);
    assert_ne!(review["input_fingerprint"], locked["input_fingerprint"]);
    assert!(submit(&mut s, args.clone(), &review).is_err());
    assert!(log.lock().unwrap().is_empty());
    install(&mut s, profile.clone());
    let id = submit(&mut s, args, &review).unwrap();
    let receipt = wait_task(&mut s, id);
    assert_eq!(receipt["status"], "needs_reconciliation", "{receipt}");
    assert!(s.node(shot).unwrap().roll.is_empty());
    s.flush().unwrap();
    drop(s);

    let mut s = Session::open(root).unwrap();
    install(&mut s, profile.clone());
    let journal = env.base.join("tasks.json");
    let mut entries = TaskJournal::load(&journal);
    let entry = entries.get_mut(id).unwrap();
    assert_eq!(entry.external_id.as_deref(), Some("already-accepted"));
    assert_eq!(
        entry.workflow.as_ref().unwrap().audio_reference_ids,
        [audio]
    );
    let key = entry.idempotency_key.replace("other-job".into());
    entries.save(&journal).unwrap();
    assert!(s.reconcile_task(id, false).is_err());
    entries.get_mut(id).unwrap().idempotency_key = key;
    entries.save(&journal).unwrap();
    // A matching service ID alone must not authorize a lookup after the
    // model binding changes. The unmodified account can still finish it.
    install(&mut s, forced);
    let mismatch = s.reconcile_task(id, false).unwrap();
    assert_eq!(wait_task(&mut s, mismatch)["status"], "failed");
    install(&mut s, profile);
    let reconcile = json!({"task_id":id});
    assert!(
        call(
            &mut s,
            Access::default(),
            "task_reconcile",
            reconcile.clone()
        )
        .is_err()
    );
    assert_eq!(log.lock().unwrap().len(), 2);
    for status in ["pending", "completed"] {
        let message = call(&mut s, full_access(), "task_reconcile", reconcile.clone()).unwrap();
        let checked = wait_task(&mut s, message["task_id"].as_u64().unwrap());
        assert_eq!(checked["status"], status, "{checked}");
    }
    let clip = s.node(shot).unwrap().roll.main().unwrap();
    let origin = clip.generation.as_ref().unwrap();
    assert!(origin.references.is_empty());
    assert_eq!(origin.capability, Capability::ReferenceToVideo);
    assert_eq!(
        origin.workflow.as_ref().unwrap().audio_reference_ids,
        [audio]
    );
    assert_eq!(s.node(shot).unwrap().shot.as_ref().unwrap().seed, None);
    assert_eq!(
        log.lock().unwrap().as_slice(),
        [
            "POST /v1/videos",
            "GET /v1/videos/already-accepted",
            "GET /v1/videos/already-accepted",
            "GET /v1/videos/already-accepted",
            "GET /v1/videos/already-accepted/content"
        ]
    );
}
