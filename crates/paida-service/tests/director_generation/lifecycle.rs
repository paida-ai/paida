//! Real HTTP and Streamable HTTP MCP, with both upstreams confined to loopback.
use super::{
    PLAN, SUBMIT, media, proposal, submit_args,
    support::{IsolatedEnv, MockChat, MockPlan, SYNTH_KEY, chat_catalogue},
    transport::{Client, serve},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{
    Session,
    canvas::Kind,
    generation::{Capability, Catalogue, Credential, Driver, Profile, Settings},
    imagery,
    stage::{StageCaptureOptions, StageVideoOptions},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    sync::{Arc, Mutex, atomic::Ordering},
};

const EDITED_PROMPT: &str = "光从靠窗一侧照入";
const PRIVATE_TEXT: &str = "only-the-explicitly-approved-media-request-may-receive-this-text";

fn services(chat: &MockChat, media_url: &str) -> Catalogue {
    let conversation = chat_catalogue(&chat.base_url).profiles()[0].clone();
    let mut priced = media::plugin_profile("quoted", media_url);
    priced.credential = Some(Credential::Env("PAIDA_DIR_MCP_KEY".into()));
    let mut unpriced = Profile::new(Driver::Tela, "unpriced".into());
    unpriced.name = "无本地报价".into();
    unpriced.base_url = media_url.into();
    unpriced.model = "video-test".into();
    unpriced.capabilities = vec![Capability::Video];
    unpriced.credential = Some(Credential::Env("PAIDA_DIR_MCP_KEY".into()));
    Catalogue::new(Settings {
        version: 1,
        defaults: BTreeMap::from([
            (Capability::Chat, conversation.id.clone()),
            (Capability::Edit, priced.id.clone()),
            (Capability::Image, priced.id.clone()),
            (Capability::Video, unpriced.id.clone()),
        ]),
        services: vec![conversation, priced, unpriced],
    })
    .unwrap()
}

fn suggest(call_id: &'static str, arguments: Value) -> MockPlan {
    MockPlan::ToolCall {
        call_id,
        name: "propose_generation",
        arguments,
    }
}

fn send(client: &Client, refs: &[u64], call_id: &str) -> Value {
    let sent = client.call(
        "director_send",
        &json!({
            "service":"chat-dir","model":"director-v1","prompt":"请提出生成方案",
            "references":refs,"tools":true
        }),
    );
    let current = client.wait("director_current", &json!({}), "busy", json!(true));
    assert!(current["error"].is_null(), "{}", current["error"]);
    let thread = &current["thread"];
    assert_eq!(thread["id"], sent["thread_id"]);
    let last = thread["messages"].as_array().unwrap().last().unwrap();
    let proposal = &last["proposals"][0];
    assert_eq!(proposal["name"], "propose_generation");
    assert_eq!(proposal["call_id"], call_id);
    assert_eq!(proposal["status"], "pending");
    json!({"thread_id":thread["id"],"message_id":last["id"],"call_id":call_id})
}

fn no_leaks(value: &Value, root: &Path) {
    let wire = value.to_string();
    for private in [
        SYNTH_KEY,
        "PAIDA_DIR_MCP_KEY",
        "http://127.0.0.1:",
        "episodes/ep01/",
        "data:image/",
        "data:video/",
        "globalThis.paida",
        "wire_prompt",
        PRIVATE_TEXT,
        root.to_string_lossy().as_ref(),
    ] {
        assert!(!wire.contains(private), "review exposed private material");
    }
}

fn poll_task(client: &Client, submitted: &Value) -> u64 {
    assert_eq!(submitted["status"], "queued");
    let task = submitted["task_id"].as_u64().unwrap();
    let done = client.wait(
        "task_get",
        &json!({"task_id":task}),
        "status",
        json!("running"),
    );
    assert_eq!(done["status"], "completed", "{}", done["message"]);
    assert_eq!(done["node_id"], submitted["node_id"]);
    task
}

#[test]
fn two_step_review_checks_each_connection_and_submits_each_proposal_once() {
    let env = IsolatedEnv::new("generation");
    let project = env.base.join("project");
    let mut session = Session::open(project.clone()).unwrap();
    let stage = session
        .stage_create([0., 0.], None, Some("dialogue"))
        .unwrap();
    let capture = session
        .stage_capture(
            stage,
            StageCaptureOptions {
                width: Some(320),
                height: Some(180),
                include_depth: true,
                ..Default::default()
            },
        )
        .unwrap();
    let still = capture.created_nodes[0];
    let depth = capture.depth_nodes[0];
    let render = session
        .stage_render_video(
            stage,
            StageVideoOptions {
                start_frame: Some(0),
                end_frame: Some(6),
                fps: Some(24),
                width: Some(320),
                height: Some(180),
                ..Default::default()
            },
        )
        .unwrap();
    let local = media::wait_task(&mut session, render);
    assert_eq!(local["status"], "completed", "{}", local["message"]);
    let video = local["node_id"].as_u64().unwrap();
    let clip = session.board.get(video).unwrap().roll.main().unwrap();
    let chosen = clip.id;
    let paths = [
        clip.poster(),
        session.board.get(depth).unwrap().image.clone().unwrap(),
        session
            .board
            .get(stage)
            .unwrap()
            .stage
            .as_ref()
            .unwrap()
            .poster
            .clone()
            .unwrap(),
        session.board.get(still).unwrap().image.clone().unwrap(),
    ];
    let expected = paths.map(|file| imagery::load(&project.join(file)).unwrap().into_raw());
    let text = session
        .create(Kind::Text, [0., 450.], "旁白", PRIVATE_TEXT)
        .unwrap();
    let target = session.create(Kind::Image, [800., 0.], "留白", "").unwrap();
    session.flush().unwrap();

    let references = [video, depth, stage, still];
    let chat = MockChat::start(vec![
        suggest(
            "stage_image",
            json!({
                "kind":"image","title":"定帧","prompt":"原始提示词",
                "reference_ids":references, "text_reference_ids":[text], "target_node_id":target,
                "aspect_ratio":"16:9","resolution":"1K"
            }),
        ),
        suggest(
            "candidate",
            json!({
                "kind":"video","title":"同场景新候选","prompt":"沿站台向前移动",
                "reference_ids":[],"target_node_id":video
            }),
        ),
        suggest(
            "new_image",
            json!({
                "kind":"image", "title":"新镜头", "prompt":"薄雾", "reference_ids":[],
                "aspect_ratio":"1:1", "resolution":"1K"
            }),
        ),
        suggest(
            "stale",
            json!({
                "kind":"image","title":"另一帧","prompt":"换成夜景","reference_ids":[stage]
            }),
        ),
    ]);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&calls);
    let png = STANDARD.encode(media::solid_png([42, 91, 131, 255]));
    let movie =
        fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/window.mp4")).unwrap();
    let server = media::spawn_mock(move |method, path, body| {
        let payload = serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
        log.lock()
            .unwrap()
            .push((method.to_owned(), path.to_owned(), payload));
        match (method, path) {
            ("POST", "/api/v1/images/edits" | "/api/v1/images/generations") => (
                200,
                "application/json",
                serde_json::to_vec(&json!({
                    "status":"succeeded","b64_json":format!("data:image/png;base64,{png}")
                }))
                .unwrap(),
            ),
            ("POST", "/v1/videos") => (200, "video/mp4", movie.clone()),
            _ => (400, "application/json", b"{}".to_vec()),
        }
    });
    session.services = services(&chat, &server.url);
    let ((image_ticket, video_ticket, task_ids), queued) =
        serve(&mut session, |full, limited, ordinary| {
            for c in [&full, &limited] {
                c.check_catalogue(true);
            }
            ordinary.check_catalogue(false);
            ordinary.hidden(PLAN, proposal());
            ordinary.hidden(SUBMIT, submit_args(&proposal(), "ticket"));

            // Neither a chat turn nor a canvas approval can dispatch the proposal.
            // Its own plan and the submitting connection's media grant are required.
            let start = full.call("canvas_state", &json!({}));
            let ids = send(
                &limited,
                &[stage, video, still, depth, text, target],
                "stage_image",
            );
            let mut approval = ids.clone();
            approval["approve"] = json!(true);
            full.blocked("director_decide", &approval, "预检和提交");
            full.blocked(SUBMIT, &submit_args(&ids, "unreviewed"), "预检不存在");
            limited.blocked(PLAN, &ids, "--read-media");
            let mut request = ids.clone();
            request["service_id"] = json!("quoted");
            request["model"] = json!("generic-image-v1");
            request["prompt"] = json!(EDITED_PROMPT);
            request["parameters"] = json!({"reference_ids": [still]});
            full.blocked(PLAN, &request, "参数无效");
            request["parameters"] = json!({"aspect_ratio":"16:9", "resolution":"1K"});
            let review = full.http(PLAN, &request, 200);
            no_leaks(&review, &project);
            assert_eq!(review["estimate"]["estimate"]["amount"], 0.03);
            assert_eq!(review["estimate"]["estimate"]["unit"], "USD");
            assert_eq!(review["estimate"]["reference_ids"], json!(references));
            assert_eq!(review["estimate"]["text_reference_ids"], json!([text]));
            assert_eq!(review["preview"]["prompt"], EDITED_PROMPT);
            let sources = &review["preview"]["sources"];
            assert_eq!(sources[0]["take_id"], chosen);
            for (i, label) in [
                "3D 预演主候选封面",
                "3D 深度图",
                "3D 片场封面",
                "3D 机位照片",
                "文本正文",
            ]
            .iter()
            .enumerate()
            {
                assert_eq!(sources[i]["label"], *label);
            }
            assert_eq!(
                full.call("canvas_state", &json!({}))["revision"],
                start["revision"]
            );
            let image_ticket = submit_args(&ids, review["plan_id"].as_str().unwrap());
            limited.blocked(PLAN, &ids, "--read-media");
            limited.blocked(SUBMIT, &image_ticket, "--read-media");
            let mut denied = image_ticket.clone();
            denied["confirm"] = json!(false);
            full.blocked(SUBMIT, &denied, "confirm=false");
            denied = image_ticket.clone();
            denied["prompt"] = json!("not approved");
            full.blocked(SUBMIT, &denied, "参数无效");
            assert!(calls.lock().unwrap().is_empty());
            let submitted = full.call(SUBMIT, &image_ticket);
            no_leaks(&submitted, &project);
            assert_eq!(submitted["node_id"], target);
            let image_task = poll_task(&full, &submitted);
            full.blocked(SUBMIT, &image_ticket, "预检不存在");
            assert!(full.call("node_get", &json!({"node_id":target}))["image_available"] == true);
            {
                let requests = calls.lock().unwrap();
                assert_eq!(requests.len(), 1);
                let (method, route, body) = &requests[0];
                assert_eq!(
                    (method.as_str(), route.as_str()),
                    ("POST", "/api/v1/images/edits")
                );
                assert_eq!(body["prompt"], format!("{PRIVATE_TEXT}\n\n{EDITED_PROMPT}"));
                let pictures = body["images"].as_array().unwrap();
                assert_eq!(pictures.len(), 4);
                for (i, picture) in pictures.iter().enumerate() {
                    let encoded = picture
                        .as_str()
                        .unwrap()
                        .strip_prefix("data:image/png;base64,")
                        .unwrap();
                    let file = env.base.join(format!("outbound-{i}.png"));
                    fs::write(&file, STANDARD.decode(encoded).unwrap()).unwrap();
                    let delivered = imagery::load(&file).unwrap();
                    assert!(
                        delivered.as_raw() == &expected[i],
                        "wrong reference or order at {i}"
                    );
                }
                assert!(!body.to_string().contains("data:video"));
            }

            // Targeting an existing video does not imply transmitting that video
            // or its poster. This text-only turn can proceed without read_media.
            let ids = send(&limited, &[video], "candidate");
            let quote = limited.call(PLAN, &ids);
            no_leaks(&quote, &project);
            assert_eq!(quote["estimate"]["service_id"], "unpriced");
            assert!(quote["estimate"]["estimate"].is_null());
            let mut first = submit_args(&ids, quote["plan_id"].as_str().unwrap());
            first["accept_unknown_cost"] = json!(false);
            limited.blocked(SUBMIT, &first, "未提供报价");
            assert_eq!(calls.lock().unwrap().len(), 1);
            let quote = limited.call(PLAN, &ids);
            // An authorized submit needs only the bound ticket, even without pricing.
            let video_ticket = submit_args(&ids, quote["plan_id"].as_str().unwrap());
            let submitted = limited.http(SUBMIT, &video_ticket, 200);
            assert_eq!(submitted["node_id"], video);
            let video_task = poll_task(&limited, &submitted);
            let updated = limited.call("node_get", &json!({"node_id":video}));
            assert_eq!(updated["takes"].as_array().unwrap().len(), 2);
            assert_eq!(updated["main_take"], chosen);
            limited.blocked(SUBMIT, &video_ticket, "不能重复");
            {
                let requests = calls.lock().unwrap();
                assert_eq!(requests.len(), 2);
                assert_eq!(requests[1].1, "/v1/videos");
                assert!(!requests[1].2.to_string().contains("data:image"));
            }

            // Replacing a review invalidates the old ID. A predicted destination
            // must not appear on the canvas until the user actually submits it.
            let mut fresh = send(&limited, &[], "new_image");
            let first_review = limited.call(PLAN, &fresh);
            assert_eq!(first_review["estimate"]["resolution"], "1K");
            assert_eq!(first_review["estimate"]["aspect_ratio"], "1:1");
            let old_ticket = submit_args(&fresh, first_review["plan_id"].as_str().unwrap());
            fresh["parameters"] = json!({});
            let defaults = limited.call(PLAN, &fresh);
            assert!(defaults["estimate"]["resolution"].is_null());
            assert!(defaults["estimate"]["aspect_ratio"].is_null());
            fresh["prompt"] = json!("清晨的薄雾");
            fresh["parameters"] = json!({"aspect_ratio":"16:9", "resolution":"2K"});
            let revised = limited.http(PLAN, &fresh, 200);
            assert_eq!(revised["estimate"]["resolution"], "2K");
            assert_eq!(revised["estimate"]["aspect_ratio"], "16:9");
            assert_eq!(revised["estimate"]["estimate"]["amount"], 0.06);
            let predicted = revised["estimate"]["node_id"].as_u64().unwrap();
            assert_ne!(first_review["plan_id"], revised["plan_id"]);
            limited.blocked(SUBMIT, &old_ticket, "预检不存在");
            limited.http("node_get", &json!({"node_id":predicted}), 422);
            assert_eq!(calls.lock().unwrap().len(), 2);
            fresh.as_object_mut().unwrap().remove("prompt");
            fresh.as_object_mut().unwrap().remove("parameters");
            let approved = submit_args(&fresh, revised["plan_id"].as_str().unwrap());
            let mut swapped = approved.clone();
            swapped["parameters"] = json!({"resolution":"1K"});
            limited.blocked(SUBMIT, &swapped, "参数无效");
            let submitted = limited.call(SUBMIT, &approved);
            assert_eq!(submitted["node_id"], predicted);
            let create_task = poll_task(&limited, &submitted);
            let created = limited.call("node_get", &json!({"node_id":predicted}));
            assert_eq!(created["image_available"], true);
            {
                let requests = calls.lock().unwrap();
                assert_eq!(requests.len(), 3);
                assert_eq!(requests[2].1, "/api/v1/images/generations");
                assert_eq!(requests[2].2["prompt"], "清晨的薄雾");
                assert_eq!(requests[2].2["resolution"], "2K");
                assert_eq!(requests[2].2["aspect_ratio"], "16:9");
            }

            // The service rechecks the ticket even without an optional if_revision.
            let stale = send(&full, &[stage], "stale");
            let review = full.call(PLAN, &stale);
            let mut ticket = submit_args(&stale, review["plan_id"].as_str().unwrap());
            full.call(
                "stage_apply",
                &json!({"node_id":stage,
            "ops":[{"op":"update_actor","id":"actor-2","position":[2,0,1]}]}),
            );
            ticket["if_revision"] = review["revision"].clone();
            full.blocked(SUBMIT, &ticket, "canvas_state");
            ticket.as_object_mut().unwrap().remove("if_revision");
            let stale_error = full.http(SUBMIT, &ticket, 422);
            assert!(stale_error["error"].as_str().unwrap().contains("已改变"));
            full.blocked(SUBMIT, &ticket, "预检不存在");
            full.blocked(PLAN, &stale, "已改变");
            let mut rejection = stale;
            rejection["approve"] = json!(false);
            assert_eq!(full.call("director_decide", &rejection)["approved"], false);
            assert_eq!(
                full.call("canvas_state", &json!({}))["total"],
                start["total"].as_u64().unwrap() + 1
            );
            (
                image_ticket,
                video_ticket,
                vec![image_task, video_task, create_task],
            )
        });
    assert_eq!(queued, task_ids);
    assert_eq!(chat.hits.load(Ordering::SeqCst), 4);
    for request in chat.bodies.lock().unwrap().iter() {
        let tools = request["tools"].as_array().unwrap();
        assert!(
            tools
                .iter()
                .any(|t| t["function"]["name"] == "propose_generation")
        );
        assert!(!tools.iter().any(|t| t["function"]["name"] == SUBMIT));
        assert!(!request.to_string().contains("data:image"));
    }

    // Reopen with the same catalog so a stale approval could not be masked
    // by the absence of a configured service.
    drop(session);
    let mut reopened = Session::open(project).unwrap();
    reopened.services = services(&chat, &server.url);
    let (_, queued) = serve(&mut reopened, |full, _, _| {
        full.blocked(SUBMIT, &image_ticket, "预检不存在");
        full.blocked(SUBMIT, &video_ticket, "预检不存在");
    });
    assert!(queued.is_empty());
    assert_eq!(calls.lock().unwrap().len(), 3);
}

#[path = "motion.rs"]
mod motion;
#[path = "tela.rs"]
mod tela;
