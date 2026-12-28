//! One front-end request, three independently configured transports. All
//! providers run on loopback. Nothing in the client chooses an adapter.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{
    generation::{
        Capability, Catalogue, Driver, HttpMapping, ModelEntry, ModelModality, Profile, Settings,
    },
    render::CreationRequest,
};

fn model() -> ModelEntry {
    let mut entry = ModelEntry::new("movie".into(), ModelModality::Video);
    entry.capabilities = vec![Capability::FirstLastFrame];
    entry.aspect_ratios = vec!["16:9".into()];
    entry.resolutions = vec!["720P".into()];
    entry.max_input_images = Some(2);
    entry.durations = vec![5];
    entry
}

fn services(base: &str) -> Catalogue {
    let mut graph = Profile::new(Driver::Comfyui, "local-film".into());
    graph.name = "First Studio".into();
    graph.base_url = format!("{base}/api");
    graph.poll_ms = 100;
    graph.models = vec![model()];
    graph.sync_capabilities_from_models();
    graph.workflows = vec![
        serde_json::from_value(json!({
            "model_id":"movie","variant_id":"guides","version":9,"label":"双端引导",
            "capability":"first_last_frame","enabled":true,"frames":124,"fps":24,
            "durations":[5],
            "formats":[{"ratio":"16:9","resolution":"720P","width":1280,"height":736}],
            "parameters":[{"key":"steps","default":17,"label":"步数","placement":"fixed"}],
            "slots":[{"kind":"first","target":"4.image"},{"kind":"last","target":"2.image"}],
            "workflow":{
                "output_node":"7",
                "bindings":{
                    "prompt":["1.prompt"],"last_index":["5.frame_idx"],"seed":["6.seed"],
                    "width":["1.width"],"height":["1.height"],"steps":["6.steps"]
                },
                "graph":{
                    "1":{"class_type":"MiniMaxH3ReferenceToVideo","inputs":{
                        "prompt":"","length":124,"width":768,"height":448}},
                    "2":{"class_type":"LoadImage","inputs":{"image":""}},
                    "3":{"class_type":"MiniMaxH3AddGuide","inputs":{
                        "positive":["1",0],"image":["4",0],"frame_idx":0}},
                    "4":{"class_type":"LoadImage","inputs":{"image":""}},
                    "5":{"class_type":"MiniMaxH3AddGuide","inputs":{
                        "positive":["3",0],"image":["2",0],"frame_idx":39}},
                    "6":{"class_type":"KSampler","inputs":{
                        "seed":0,"steps":4,"positive":["5",0],"denoise":0.82}},
                    "7":{"class_type":"SaveVideo","inputs":{"video":["6",0]}}
                }
            }
        }))
        .unwrap(),
    ];
    let mut http = Profile::new(Driver::Custom, "cloud-film".into());
    http.name = "Second Studio".into();
    http.base_url = base.into();
    http.models = vec![model()];
    http.sync_capabilities_from_models();
    let mut mapping = HttpMapping::simple("action");
    mapping.body = json!({
        "lens":"{{model}}","direction":"{{prompt}}","start":"{{image}}","end":"{{last_frame}}",
        "duration":"{{seconds}}","ratio":"{{aspect_ratio}}","quality":"{{resolution}}",
        "noise":"{{seed}}","private_option":"cinema"
    });
    http.http = Some(mapping);
    let tela = fixture::tela(base);
    Catalogue::new(Settings {
        version: 1,
        services: vec![graph, http, tela],
        defaults: Default::default(),
    })
    .unwrap()
}

#[test]
fn one_anchor_request_routes_to_graph_http_or_tela_without_private_caller_fields() {
    let env = IsolatedEnv::new("three-adapters");
    let output = synth_mp4(&env.base, "finish.mp4");
    let log = Arc::new(Mutex::new(Vec::<(String, Vec<u8>)>::new()));
    let wire = log.clone();
    let server = spawn_mock(move |method, path, body| {
        let mut log = wire.lock().unwrap();
        let response = match (method, path) {
            ("POST", "/api/upload/image") => {
                let name = format!("{}.png", log.len());
                log.push((name.clone(), payload(body).to_vec()));
                json!({"name":name,"type":"input","subfolder":""})
            }
            ("POST", "/api/prompt") => {
                log.push(("comfy".into(), body.to_vec()));
                json!({"prompt_id":"result"})
            }
            ("GET", "/api/history/result") => json!({
                "result":{"status":{"completed":true,"status_str":"success"},
                    "outputs":{"7":{"videos":[{"filename":"out.mp4","type":"output"}]}}}
            }),
            ("GET", route) if route.starts_with("/api/view?") => {
                return (200, "video/mp4", output.clone());
            }
            ("POST", "/action") => {
                log.push(("custom".into(), body.to_vec()));
                json!({"data":[{"b64_json":STANDARD.encode(&output)}]})
            }
            ("POST", "/v1/videos") => {
                log.push(("tela".into(), body.to_vec()));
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
    let mut s = Session::open(env.base.join("story")).unwrap();
    s.services = services(&server.url);
    let start = import_png(&mut s, &solid_png([120, 15, 12, 255]));
    let end = import_png(&mut s, &solid_png([0, 76, 196, 255]));
    let node = s.create(Kind::Video, [520., 0.], "试拍", "").unwrap();
    for id in [start, end] {
        s.link(id, node, true).unwrap();
    }
    let creative = json!({
        "node_id":node,"model":"movie","prompt":"由静止缓慢推进","reference_ids":[start,end],
        "video_mode":"first_last_frame","aspect_ratio":"16:9","resolution":"720P",
        "seconds":5,"seed":431
    });
    for service in ["local-film", "cloud-film", "local-tela"] {
        let mut submit = creative.clone();
        submit["service_id"] = json!(service);
        let review = call(&mut s, full_access(), "generation_plan", submit.clone()).unwrap();
        for key in [
            "seconds",
            "aspect_ratio",
            "resolution",
            "reference_ids",
            "model",
        ] {
            assert_eq!(review[key], creative[key], "{service}: {key}");
        }
        assert_eq!(review["capability"], "first_last_frame");
        assert!(review.get("workflow").is_none());
        if let Some(digest) = review.get("input_fingerprint") {
            submit["if_input_fingerprint"] = digest.clone();
        }
        if service != "cloud-film" {
            assert_eq!(review["frames"], 124);
            assert_eq!(review["fps"], 24);
            assert_eq!(review["size"], json!({"width":1280, "height":736}));
        }
        let receipt = call(&mut s, full_access(), "video_generate", submit).unwrap();
        let response = wait_task(&mut s, receipt["task_id"].as_u64().unwrap());
        assert_eq!(response["status"], "completed", "{service} {response}");
    }
    let events = log.lock().unwrap();
    assert_eq!(
        events
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["0.png", "1.png", "comfy", "custom", "tela"]
    );
    let graph: Value = serde_json::from_slice(&events[2].1).unwrap();
    let nodes = &graph["prompt"];
    assert_eq!(nodes["4"]["inputs"]["image"], "0.png");
    assert_eq!(nodes["2"]["inputs"]["image"], "1.png");
    assert_eq!(nodes["5"]["inputs"]["frame_idx"], 123);
    assert_eq!(nodes["6"]["inputs"]["steps"], 17);
    assert_eq!(nodes["6"]["inputs"]["denoise"], 0.82);
    assert_eq!(nodes["6"]["inputs"]["seed"], 431);
    assert_eq!(nodes["1"]["inputs"]["width"], 1280);
    assert_eq!(nodes["1"]["inputs"]["height"], 736);
    let custom: Value = serde_json::from_slice(&events[3].1).unwrap();
    assert_eq!(custom["direction"], nodes["1"]["inputs"]["prompt"]);
    assert_eq!(custom["duration"], 5);
    assert_eq!(custom["lens"], "movie");
    assert_eq!(custom["ratio"], "16:9");
    assert_eq!(custom["quality"], "720P");
    assert_eq!(custom["private_option"], "cinema");
    assert_eq!(custom["noise"], 431);
    assert!(!custom.to_string().contains("steps"));
    for (slot, index) in [("start", 0), ("end", 1)] {
        assert_eq!(
            custom[slot],
            format!(
                "data:image/png;base64,{}",
                STANDARD.encode(&events[index].1)
            )
        );
    }
    assert_ne!(custom["start"], custom["end"]);
    let tela: Value = serde_json::from_slice(&events[4].1).unwrap();
    assert_eq!(tela["model"], custom["lens"]);
    assert_eq!(tela["prompt"], custom["direction"]);
    assert_eq!(tela["seed"], custom["noise"]);
    assert_eq!(tela["first_frame"], custom["start"]);
    assert_eq!(tela["last_frame"], custom["end"]);
    assert_eq!(tela["frames"], 124);
    assert_eq!(tela["size"], "1280x736");
    assert_eq!(tela["audio"], "generate");
    for key in [
        "seconds",
        "aspect_ratio",
        "resolution",
        "generate_audio",
        "refs",
        "input_reference",
    ] {
        assert!(
            !tela.as_object().unwrap().contains_key(key),
            "unexpected {key}"
        );
    }
}

#[test]
fn creation_boundary_has_no_provider_extensions() {
    let request = json!({
        "capability":"first_last_frame","prompt":"匀速横移","model":"camera",
        "aspect_ratio":"16:9","seconds":5,"resolution":"720P"
    });
    assert!(serde_json::from_value::<CreationRequest>(request.clone()).is_ok());
    for field in [
        "flow",
        "workflow",
        "driver",
        "version",
        "inputs",
        "extra",
        "overrides",
        "tela",
        "first_frame",
        "last_frame",
        "frames",
        "refs",
        "videos",
        "audios",
        "audio",
        "steps",
        "url",
    ] {
        let mut bad = request.clone();
        bad[field] = json!({"foo":"bar"});
        assert!(
            serde_json::from_value::<CreationRequest>(bad).is_err(),
            "{field}"
        );
    }
}
