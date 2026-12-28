//! Real project-service HTTP + Streamable HTTP MCP. The two dispatch paths
//! must produce the same request from the same ordered project materials.
use super::super::workflow_fixture as fixture;
use super::*;
use paida_core::{
    generation::flow::{validate_reference_audio, validate_reference_video},
    render::{prepare_reference_audio, prepare_reference_video},
};

fn inline_bytes(value: &Value, kind: &str) -> Vec<u8> {
    let (mime, encoded) = value.as_str().unwrap().split_once(";base64,").unwrap();
    assert_eq!(mime, kind);
    STANDARD.decode(encoded).unwrap()
}

#[test]
fn tela_canvas_and_director_send_the_same_explicit_tracks_over_http_and_mcp() {
    let env = IsolatedEnv::new("tela-both");
    let project = env.base.join("story");
    let mut session = Session::open(project.clone()).unwrap();
    let target = session
        .create(Kind::Video, [560., 220.], "主镜头", "")
        .unwrap();
    let still = media::import_png(&mut session, &media::solid_png([59, 55, 29, 255]));
    // The first source contains an audio stream which must not be shared.
    let first = fixture::import(&mut session, &fixture::track(&env.base, true), "mp4");
    let second = fixture::import(
        &mut session,
        include_bytes!("../../../../samples/turn.mp4"),
        "mp4",
    );
    let mut wav = fixture::track(&env.base, false);
    let foreground = fixture::import(&mut session, &wav, "wav");
    // Different PCM, same header, sample rate and duration.
    let start = wav.windows(4).position(|bytes| bytes == b"data").unwrap() + 8;
    for sample in wav[start..].chunks_exact_mut(2) {
        let level = i16::from_le_bytes([sample[0], sample[1]]) / 3;
        sample.copy_from_slice(&level.to_le_bytes());
    }
    let background = fixture::import(&mut session, &wav, "wav");
    let videos = [second, first];
    let audios = [background, foreground];
    let refs = [still, first, second, foreground, background];
    for id in refs {
        session.link(id, target, true).unwrap();
    }
    let expected_videos = videos.map(|id| {
        let clip = session.node(id).unwrap().roll.main().unwrap();
        prepare_reference_video(&project.join(&clip.file)).unwrap()
    });
    let expected_audios = audios.map(|id| {
        let sound = session.node(id).unwrap().audio.as_ref().unwrap();
        prepare_reference_audio(&project.join(&sound.file)).unwrap()
    });
    assert!(expected_videos[0] != expected_videos[1]);
    assert!(expected_audios[0] != expected_audios[1]);
    session.flush().unwrap();
    let phrase = format!(
        "@图片[{still}]，照@视频[{first}]的节奏转身，跟着@音频[{background}]，再看@视频[{second}]和@音频[{foreground}]"
    );
    let shot = json!({
        "prompt":phrase, "reference_ids":[still], "video_mode":"reference",
        "video_reference_ids":videos, "audio_reference_ids":audios,
        "seconds":5, "aspect_ratio":"9:16", "resolution":"720P", "generate_audio":true
    });
    let mut suggestion = shot.clone();
    suggestion["kind"] = "video".into();
    suggestion["title"] = "回身".into();
    let chat = MockChat::start(vec![suggest("ordered-av", suggestion)]);
    let conversation = chat_catalogue(&chat.base_url).profiles()[0].clone();
    let output = media::synth_mp4(&env.base, "return.mp4");
    let log = Arc::new(Mutex::new(Vec::<Value>::new()));
    let seen = log.clone();
    let server = media::spawn_mock(move |method, route, body| {
        assert_eq!((method, route), ("POST", "/v1/videos"));
        seen.lock()
            .unwrap()
            .push(serde_json::from_slice(body).unwrap());
        (200, "video/mp4", output.clone())
    });
    session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![conversation, fixture::tela(&server.url)],
        defaults: Default::default(),
    })
    .unwrap();
    let mut args = shot.clone();
    args["node_id"] = json!(target);
    args["service_id"] = "local-tela".into();
    args["model"] = "movie".into();
    args["seed"] = 311.into();
    let ((director_node, task), jobs) = serve(&mut session, |full, limited, _| {
        limited.blocked("generation_plan", &args, "--read-media");
        let review = full.call("generation_plan", &args);
        no_leaks(&review, &project);
        assert_eq!(review["size"], json!({"width":736,"height":1280}));
        assert_eq!(review["seconds"], 5);
        assert_eq!(review["frames"], 124);
        assert_eq!(review["fps"], 24);
        assert_eq!(review["video_reference_ids"], json!(videos));
        assert_eq!(review["audio_reference_ids"], json!(audios));
        args["if_input_fingerprint"] = review["input_fingerprint"].clone();
        limited.blocked("video_generate", &args, "--read-media");
        for field in ["video_reference_ids", "audio_reference_ids"] {
            let mut changed = args.clone();
            changed[field].as_array_mut().unwrap().reverse();
            full.blocked("video_generate", &changed, "重新预检");
        }
        let mut unselected = args.clone();
        unselected["audio_reference_ids"] = json!([foreground]);
        full.blocked("video_generate", &unselected, "请勾选");
        assert!(log.lock().unwrap().is_empty());
        let queued = full.http("video_generate", &args, 200);
        let completed = full.wait(
            "task_get",
            &json!({"task_id":queued["task_id"]}),
            "status",
            json!("running"),
        );
        assert_eq!(completed["status"], "completed", "{completed}");
        assert_eq!(log.lock().unwrap().len(), 1);
        let ids = send(&limited, &refs, "ordered-av");
        let mut plan = ids.clone();
        plan["service_id"] = args["service_id"].clone();
        plan["model"] = args["model"].clone();
        plan["parameters"] = json!({
            "seconds":5,"aspect_ratio":"9:16","resolution":"720P","generate_audio":true,"seed":311
        });
        limited.blocked(PLAN, &plan, "--read-media");
        let director = full.http(PLAN, &plan, 200);
        no_leaks(&director, &project);
        for field in [
            "capability",
            "size",
            "aspect_ratio",
            "resolution",
            "seconds",
            "fps",
            "frames",
            "generate_audio",
            "reference_ids",
            "video_reference_ids",
            "audio_reference_ids",
        ] {
            assert_eq!(director["estimate"][field], review[field], "{field}");
        }
        let ticket = submit_args(&ids, director["plan_id"].as_str().unwrap());
        limited.blocked(SUBMIT, &ticket, "--read-media");
        assert_eq!(log.lock().unwrap().len(), 1);
        let submitted = full.call(SUBMIT, &ticket);
        let task = poll_task(&full, &submitted);
        full.blocked(SUBMIT, &ticket, "预检不存在");
        (submitted["node_id"].as_u64().unwrap(), task)
    });
    assert_eq!(jobs, [task]);
    assert_ne!(target, director_node);
    let requests = log.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[0] == requests[1],
        "director and canvas requests diverged"
    );
    let body = &requests[0];
    assert_eq!(
        body["prompt"],
        "<Picture 1>，照<Video 2>的节奏转身，跟着<Audio 1>，再看<Video 1>和<Audio 2>"
    );
    assert_eq!(body["size"], "736x1280");
    assert_eq!(body["frames"], 124);
    assert_eq!(body["audio"], "generate");
    assert_eq!(body["seed"], 311);
    assert_eq!(body["refs"].as_array().unwrap().len(), 1);
    assert_eq!(body["videos"].as_array().unwrap().len(), 2);
    assert_eq!(body["audios"].as_array().unwrap().len(), 2);
    for i in 0..2 {
        // Default Tela H3 motion guidance uses balanced 0.23mp object encoding.
        let video_entry = &body["videos"][i];
        assert_eq!(video_entry["size"], "0.23mp");
        let video = inline_bytes(&video_entry["data"], "data:video/mp4");
        let audio = inline_bytes(&body["audios"][i], "data:audio/wav");
        validate_reference_video(&video, true).unwrap();
        validate_reference_audio(&audio).unwrap();
        assert!(video == expected_videos[i], "wrong video {i}");
        assert!(audio == expected_audios[i], "wrong audio {i}");
    }
    drop(requests);
    session.flush().unwrap();
    drop(session);
    let session = Session::open(project).unwrap();
    for node in [target, director_node] {
        let card = session.node(node).unwrap();
        let origin = card.roll.main().unwrap().generation.as_ref().unwrap();
        assert_eq!(origin.capability, Capability::ReferenceToVideo);
        assert_eq!(origin.references, [still]);
        let trace = origin.workflow.as_ref().unwrap();
        assert_eq!(trace.video_reference_ids, videos);
        assert_eq!(trace.audio_reference_ids, audios);
        assert_eq!(trace.source_fingerprints.len(), 5);
        assert_eq!(trace.plan.frames, Some(124));
        assert_eq!(trace.plan.fps, Some(24));
        assert_eq!(trace.plan.seed, Some(311));
        let prefs = card.shot.as_ref().unwrap();
        assert_eq!(prefs.video_reference_ids, videos);
        assert_eq!(prefs.audio_reference_ids, audios);
        assert_eq!(prefs.seconds, Some(5));
        assert_eq!(card.prompt, phrase);
    }
    let journal = fs::read_to_string(env.base.join("tasks.json")).unwrap();
    let chat_calls = chat.bodies.lock().unwrap();
    assert_eq!(chat_calls.len(), 1);
    for raw in [&journal, &chat_calls[0].to_string()] {
        for private in [
            "data:audio/",
            "data:video/",
            "data:image/",
            "<Audio 1>",
            "<Video 1>",
            "127.0.0.1",
        ] {
            assert!(
                !raw.contains(private),
                "leaked material in chat or task journal"
            );
        }
    }
}
