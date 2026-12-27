//! The model may name motion/sound inputs. It cannot pick a workflow revision,
//! assign an account, see raw tracks, set a seed or approve the proposal.
use super::super::workflow_fixture as flow;
use super::*;
use paida_core::generation::flow::{validate_reference_audio, validate_reference_video};

#[test]
fn director_media_needs_separate_access_and_operator_approval_before_sending() {
    let env = IsolatedEnv::new("director-motion");
    let root = env.base.join("scene");
    let mut session = Session::open(root.clone()).unwrap();
    let video = flow::import(&mut session, &flow::track(&env.base, true), "mp4");
    let sound = flow::import(&mut session, &flow::track(&env.base, false), "wav");
    let phrase = format!("跟随@视频[{video}]慢慢转身，使用@音频[{sound}]雨声");
    // Omit images so a check relying only on the legacy list would fail.
    let chat = MockChat::start(vec![suggest(
        "av",
        json!({
            "kind":"video","title":"回望","prompt":phrase,"reference_ids":[],
            "video_reference_ids":[video],"audio_reference_ids":[sound],
            "video_mode":"reference","seconds":5
        }),
    )]);
    let account = chat_catalogue(&chat.base_url).profiles()[0].clone();
    let output = media::synth_mp4(&env.base, "return.mp4");
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let log = calls.clone();
    let media = media::spawn_mock(move |method, route, body| {
        let reply = match (method, route) {
            ("POST", "/api/upload/image") => {
                let video = body.windows(5).any(|w| w == b".mp4\"");
                let name = if video { "clip.mp4" } else { "rain.wav" };
                let start = body.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                let end = body[start..]
                    .windows(4)
                    .position(|w| w == b"\r\n--")
                    .unwrap()
                    + start;
                if video {
                    validate_reference_video(&body[start..end], true).unwrap();
                } else {
                    validate_reference_audio(&body[start..end]).unwrap();
                }
                log.lock().unwrap().push(name.into());
                json!({"name":name,"subfolder":"","type":"input"})
            }
            ("POST", "/api/prompt") => {
                let wire = serde_json::from_slice::<Value>(body).unwrap();
                let g = &wire["prompt"];
                assert!(g.get("1").is_none());
                assert_eq!(
                    g["9"]["inputs"]["prompt"],
                    "跟随<Video 1>慢慢转身，使用<Audio 1>雨声"
                );
                assert_eq!(g["9"]["inputs"]["length"], 243);
                assert_eq!(g["11"]["inputs"]["seed"], 188);
                assert_eq!(g["11"]["inputs"]["weight"], 0.8);
                log.lock().unwrap().push("prompt".into());
                json!({"prompt_id":"review127"})
            }
            ("GET", "/api/history/review127") => json!({
                "review127":{"status":{"completed":true,"status_str":"success"},
                    "outputs":{"12":{"gifs":[{"filename":"approved.mp4","type":"output"}]}}}
            }),
            ("GET", path) if path.starts_with("/api/view?") => {
                return (200, "video/mp4", output.clone());
            }
            _ => return (404, "application/json", b"{}".to_vec()),
        };
        (200, "application/json", serde_json::to_vec(&reply).unwrap())
    });
    let generated = flow::catalogue(&media.url).profiles()[0].clone();
    session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![account, generated],
        defaults: Default::default(),
    })
    .unwrap();
    let ((result, task), jobs) = serve(&mut session, |full, limited, _| {
        let ids = send(&limited, &[video, sound], "av");
        limited.blocked(PLAN, &ids, "--read-media");
        let mut choice = ids.clone();
        choice["service_id"] = json!("studio-test");
        choice["model"] = json!("camera");
        choice["parameters"] = json!({"seed":188,"seconds":10});
        let review = full.call(PLAN, &choice);
        no_leaks(&review, &root);
        assert_eq!(review["estimate"]["frames"], 243);
        assert_eq!(review["preview"]["video_reference_ids"], json!([video]));
        assert_eq!(review["preview"]["audio_reference_ids"], json!([sound]));
        assert_eq!(
            review["preview"]["sources"][0]["label"],
            "视频主候选画面（无声）"
        );
        assert_eq!(
            review["preview"]["sources"][1]["label"],
            "参考音频（完整声音）"
        );
        assert!(review["preview"].get("flow").is_none());
        assert!(review["estimate"].get("workflow").is_none());
        let plan = review["plan_id"].as_str().unwrap();
        let mut ticket = submit_args(&ids, plan);
        limited.blocked(SUBMIT, &ticket, "--read-media");
        ticket["confirm"] = json!(true);
        ticket["accept_unknown_cost"] = json!(false);
        full.blocked(SUBMIT, &ticket, "未提供报价");
        assert!(calls.lock().unwrap().is_empty());
        ticket["accept_unknown_cost"] = json!(true);
        let result = full.call(SUBMIT, &ticket);
        let task = poll_task(&full, &result);
        (result["node_id"].as_u64().unwrap(), task)
    });
    assert_eq!(jobs, [task]);
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        ["clip.mp4", "rain.wav", "prompt"]
    );
    let node = session.node(result).unwrap();
    let track = node.roll.main().unwrap();
    let origin = track.generation.as_ref().unwrap();
    assert_eq!(origin.seed, Some(188));
    let wf = origin.workflow.as_ref().unwrap();
    assert_eq!(wf.plan.selection.version, 2);
    assert_eq!(wf.audio_reference_ids, [sound]);
    assert_eq!(wf.video_reference_ids, [video]);
}
