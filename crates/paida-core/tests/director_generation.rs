//! Exercise the actual stage, director SSE, local price review, media POSTs,
//! asynchronous publishing and durable approval using only loopback services.
#[path = "director_generation/loopback.rs"]
mod loopback;
#[path = "director_generation/scene.rs"]
mod scene;

use loopback::{SECRET_ENV, Server};
use paida_core::{
    Session,
    canvas::Id,
    conversations::{Delivery, Role, Store},
    director::{GenerationChoice, GenerationReview, GenerationSubmission, SendTurn},
    generation::Capability,
    jobs::{TaskJournal, project_key, task_journal_path},
    project::uid,
};
use scene::{Scene, png_url, wait_task};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

/// Run in a child with private catalogue, receipts, task ledger and SQLite paths.
/// Session::open reads its catalogue before the test can supply in-memory profiles.
#[test]
fn reviewed_stage_generation() {
    const ROOT: &str = "PAIDA_TEST_DIRECTOR_STAGE_ROOT";
    if let Some(path) = std::env::var_os(ROOT) {
        exercise(Path::new(&path));
        return;
    }
    let base = std::env::temp_dir().join(format!("paida-stage-generation-{}", uid()));
    fs::create_dir_all(base.join("device")).unwrap();
    let device = base.join("device");
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "reviewed_stage_generation", "--nocapture"])
        .env(ROOT, &base)
        .env("PAIDA_DIALOGUE_DB", device.join("director.sqlite"))
        .env("PAIDA_RECEIPTS_PATH", device.join("receipts.json"))
        .env("PAIDA_TASK_JOURNAL_PATH", device.join("tasks.json"))
        .env("PAIDA_GENERATION_CONFIG", device.join("catalogue.json"))
        .env(SECRET_ENV, "synthetic-stage-review-key")
        .env("NO_PROXY", "127.0.0.1")
        .env("no_proxy", "127.0.0.1")
        .status()
        .unwrap();
    assert!(
        result.success(),
        "isolated generation test failed in {base:?}"
    );
    fs::remove_dir_all(base).unwrap();
}

fn exercise(base: &Path) {
    let project = base.join("project");
    fs::create_dir(&project).unwrap();
    let mut s = Session::open(project.clone()).unwrap();
    let scene = Scene::create(&mut s);
    let shot_path = s
        .root
        .join(s.node(scene.shot).unwrap().image.as_ref().unwrap());
    let clip_path = s.root.join(&scene.main.file);
    let server = Server::start(fs::read(&shot_path).unwrap(), fs::read(&clip_path).unwrap());
    s.services = server.catalogue();
    let image = quoted_image(&mut s, &scene, &server);
    let single = video_from_preview(&mut s, &scene, &server);
    let paired = video_from_first_last(&mut s, &scene, &server);
    assert_eq!(server.count(), (3, 3));
    s.flush().unwrap();
    drop(s);

    let mut reopened = Session::open(project).unwrap();
    reopened.services = server.catalogue();
    assert!(reopened.node(scene.empty).unwrap().image.is_some());
    let video = reopened.node(scene.video).unwrap();
    assert_eq!(video.roll.len(), 2);
    assert_eq!(video.roll.main().unwrap().id, scene.main.id);
    assert_eq!(video.roll.main().unwrap().file, scene.main.file);
    let journal = TaskJournal::load(&task_journal_path().unwrap());
    assert_eq!(journal.for_project(&project_key(&reopened.root)).len(), 3);
    for review in [image, single, paired] {
        let (tid, mid, call) = (review.thread_id, review.message_id, &review.call_id);
        reopened.director_open(tid).unwrap();
        let turn = reopened.director_thread(tid).unwrap();
        assert!(
            !serde_json::to_string(&turn)
                .unwrap()
                .contains(&review.plan_id)
        );
        let msg = turn.messages.iter().find(|m| m.id == mid).unwrap();
        assert_eq!(msg.proposals[0].status, "executed");
        assert_eq!(msg.proposals[1].status, "rejected");
        let note = turn.messages.last().unwrap();
        assert_eq!(note.role, Role::Tool);
        let record: Value = serde_json::from_str(&note.text).unwrap();
        assert_eq!(record["call_id"], call.as_str());
        assert_eq!(record["affected_nodes"], json!([review.estimate.node_id]));
        let confirmation = record["note"].as_str().unwrap();
        if let Some(quote) = &review.estimate.estimate {
            assert!(confirmation.contains(&format!("确认时预估 {} {}", quote.amount, quote.unit)));
        } else {
            assert!(confirmation.contains("已接受未知费用"));
        }
        assert_eq!(
            confirmation.contains("已调整提示词"),
            msg.proposals[0].arguments["prompt"].as_str() != Some(review.preview.prompt.as_str())
        );
        let task = record["task_id"].as_u64().unwrap();
        let receipt = reopened.jobs.receipt(task).unwrap();
        assert_eq!(receipt.status, "completed");
        assert_eq!(receipt.node_id, Some(review.estimate.node_id));
        let saved = journal.get(task).unwrap();
        assert_eq!(saved.service_id, review.estimate.service_id);
        assert_eq!(saved.prompt, review.preview.prompt);
        assert_eq!(saved.text_sources, review.estimate.text_reference_ids);
        let inputs: Vec<_> = saved.originals.iter().map(|x| x.node_id).collect();
        assert_eq!(inputs, review.estimate.reference_ids);
        assert!(reopened.director_decide(tid, mid, call, true).is_err());
        assert!(
            reopened
                .director_generation_plan(tid, mid, call, Default::default())
                .is_err()
        );
        assert!(
            reopened
                .director_generation_submit(tid, mid, call, &review.plan_id, true, true)
                .is_err()
        );
    }
    reopened.collect_media();
    assert_eq!(server.count(), (3, 3));
}

fn review(
    s: &mut Session,
    server: &Server,
    call: &str,
    args: Value,
    refs: Vec<Id>,
    choice: GenerationChoice,
) -> GenerationReview {
    let (chats, posts) = server.count();
    let board = serde_json::to_vec(&s.board).unwrap();
    let revision = s.revision;
    let tasks = s.jobs.receipts().count();
    let mut alternate = args.clone();
    alternate["prompt"] = json!("不提交的另一种构图");
    server.propose(&[(call, &args), ("alternate", &alternate)]);
    let tid = s
        .director_send(SendTurn {
            thread_id: None,
            service: None,
            model: None,
            prompt: "把片场预演制作成分镜，请先给我两个备选提案。".into(),
            references: refs,
            include_images: false,
            tools: true,
            reasoning_level: None,
            confirm: true,
        })
        .unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    while s.director_busy() {
        s.director_tick();
        assert!(Instant::now() < until, "director did not finish");
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(s.director_error(), None);
    let turn = s.director_thread(tid).unwrap();
    let msg = turn.messages.last().unwrap();
    assert_eq!(msg.role, Role::Assistant);
    assert_eq!(msg.state, Delivery::Complete);
    assert_eq!(msg.proposals.len(), 2);
    assert_eq!(msg.proposals[1].status, "pending");
    assert_eq!(msg.proposals[0].status, "pending");
    assert_eq!(msg.proposals[0].arguments, args);
    let mid = msg.id;
    server.verify_last_turn();
    assert_eq!(server.count(), (chats + 1, posts));
    assert!(s.director_decide(tid, mid, call, true).is_err());
    assert!(
        s.director_decide(tid, mid, "alternate", false)
            .unwrap()
            .is_empty()
    );
    let turn = s.director_thread(tid).unwrap();
    let assistant = turn.messages.iter().find(|m| m.id == mid).unwrap();
    assert_eq!(assistant.proposals[0].status, "pending");
    assert_eq!(assistant.proposals[1].status, "rejected");
    assert!(
        s.director_generation_plan(tid, mid, "alternate", choice.clone())
            .is_err()
    );
    let plan = s.director_generation_plan(tid, mid, call, choice).unwrap();
    assert_eq!(plan.thread_id, tid);
    assert_eq!(plan.message_id, mid);
    assert_eq!(plan.call_id, call);
    assert_eq!(plan.canvas_id, s.board.active_canvas_id());
    assert_eq!(plan.revision, revision);
    assert!(plan.expires_in_secs > 0 && !plan.plan_id.is_empty());
    assert!(
        serde_json::to_value(&plan)
            .unwrap()
            .get("wire_prompt")
            .is_none()
    );
    assert!(
        s.director_generation_submit(tid, mid, call, &plan.plan_id, false, true)
            .is_err()
    );
    if plan.estimate.estimate.is_none() {
        assert!(
            s.director_generation_submit(tid, mid, call, &plan.plan_id, true, false)
                .is_err()
        );
    }
    assert_eq!(s.director_thread(tid).unwrap(), turn);
    let persisted = Store::for_project(&s.root)
        .unwrap()
        .get(tid)
        .unwrap()
        .unwrap();
    assert_eq!(persisted, turn);
    assert_eq!(s.jobs.receipts().count(), tasks);
    assert_eq!(s.revision, revision);
    assert_eq!(serde_json::to_vec(&s.board).unwrap(), board);
    assert_eq!(server.count(), (chats + 1, posts));
    plan
}

fn submit(s: &mut Session, server: &Server, plan: &GenerationReview) -> GenerationSubmission {
    let (chats, posts) = server.count();
    let (tid, mid, call) = (plan.thread_id, plan.message_id, &plan.call_id);
    let accept_unknown = plan.estimate.estimate.is_none();
    let result = s
        .director_generation_submit(tid, mid, call, &plan.plan_id, true, accept_unknown)
        .unwrap();
    assert_eq!(result.status, "queued");
    assert_eq!(result.node_id, plan.estimate.node_id);
    assert!(
        s.director_generation_submit(tid, mid, call, &plan.plan_id, true, true)
            .is_err()
    );
    assert_eq!(wait_task(s, result.task_id), result.node_id);
    for source in &plan.preview.sources {
        assert!(s.board.has_link(source.node_id, result.node_id));
    }
    assert_eq!(server.count(), (chats, posts + 1));
    result
}

fn quoted_image(s: &mut Session, scene: &Scene, server: &Server) -> GenerationReview {
    let plan = review(
        s,
        server,
        "paint",
        json!({
            "kind":"image", "title":"上色分镜", "prompt":"导演原建议",
            "reference_ids":[scene.depth, scene.shot],
            "text_reference_ids":[scene.style, scene.script],
            "aspect_ratio":"16:9", "resolution":"1K", "target_node_id":scene.empty,
        }),
        vec![
            scene.script,
            scene.shot,
            scene.depth,
            scene.style,
            scene.empty,
        ],
        GenerationChoice {
            service_id: Some("illustration".into()),
            model: Some("generic-image-v1".into()),
            prompt: Some("手绘水彩".into()),
            ..Default::default()
        },
    );
    assert_eq!(plan.estimate.capability, Capability::Edit);
    assert_eq!(plan.estimate.reference_ids, [scene.depth, scene.shot]);
    assert_eq!(
        plan.estimate.text_reference_ids,
        [scene.style, scene.script]
    );
    let quote = plan.estimate.estimate.as_ref().unwrap();
    assert_eq!(quote.unit, "USD");
    assert!((quote.amount - 0.03).abs() < 1e-6);
    let source_ids: Vec<_> = plan.preview.sources.iter().map(|x| x.node_id).collect();
    assert_eq!(
        source_ids,
        [scene.depth, scene.shot, scene.style, scene.script]
    );
    assert_eq!(plan.preview.sources[0].label, "3D 深度图");
    assert_eq!(plan.preview.sources[1].label, "3D 机位照片");
    assert_eq!(plan.wire_prompt, "日落暖光\n\n旅客走向站台\n\n手绘水彩");
    let count = s.board.nodes.len();
    let job = submit(s, server, &plan);
    assert_eq!(job.node_id, scene.empty);
    assert_eq!(s.board.nodes.len(), count);
    let image = s.node(scene.empty).unwrap();
    assert!(s.root.join(image.image.as_ref().unwrap()).is_file());
    assert_eq!(image.prompt, "手绘水彩");
    let origin = image.generation.as_ref().unwrap();
    assert_eq!(origin.references, [scene.depth, scene.shot]);
    assert_eq!(origin.text_reference_ids, [scene.style, scene.script]);
    assert_eq!(
        s.ordered_text_inputs(scene.empty),
        [scene.style, scene.script]
    );
    let (path, body) = server.media(0);
    assert_eq!(path, "/api/v1/images/edits");
    let images: Vec<_> = [scene.depth, scene.shot]
        .iter()
        .map(|id| png_url(&s.root.join(s.node(*id).unwrap().image.as_ref().unwrap())))
        .collect();
    assert!(
        body == json!({
            "model":"generic-image-v1", "prompt":plan.wire_prompt, "images":images,
            "aspect_ratio":"16:9", "resolution":"1K"
        }),
        "image payload must contain only approved fields and ordered PNGs"
    );
    plan
}

fn video_from_preview(s: &mut Session, scene: &Scene, server: &Server) -> GenerationReview {
    let plan = review(
        s,
        server,
        "animate",
        json!({
            "kind":"video", "title":"预演延展", "prompt":"沿站台移动",
            "reference_ids":[scene.video], "seconds":2
        }),
        vec![scene.video],
        motion(),
    );
    assert_eq!(plan.estimate.capability, Capability::ImageToVideo);
    assert!(plan.estimate.estimate.is_none());
    assert_eq!(plan.preview.sources[0].take_id, Some(scene.main.id));
    assert_eq!(plan.preview.sources[0].label, "3D 预演主候选封面");
    let count = s.board.nodes.len();
    let job = submit(s, server, &plan);
    assert_ne!(job.node_id, scene.video);
    assert_eq!(s.board.nodes.len(), count + 1);
    let clip = s.node(job.node_id).unwrap().roll.main().unwrap();
    assert_eq!(clip.generation.as_ref().unwrap().references, [scene.video]);
    let (path, body) = server.media(1);
    assert_eq!(path, "/v1/videos");
    let cover = png_url(&s.root.join(scene.main.poster()));
    assert!(
        body == json!({
            "model":"motion-v1", "prompt":"沿站台移动", "seconds":2,
            "input_reference":cover, "seed":clip.generation.as_ref().unwrap().seed,
        }),
        "video proposal must upload exactly the selected poster, never the MP4"
    );
    plan
}

fn video_from_first_last(s: &mut Session, scene: &Scene, server: &Server) -> GenerationReview {
    let plan = review(
        s,
        server,
        "pair",
        json!({
            "kind":"video", "title":"双帧运镜", "prompt":"从近景拉远",
            "reference_ids":[scene.shot, scene.stage], "video_mode":"first_last_frame",
            "seconds":2, "target_node_id":scene.video
        }),
        vec![scene.stage, scene.video, scene.shot],
        motion(),
    );
    assert_eq!(plan.estimate.capability, Capability::FirstLastFrame);
    assert!(plan.estimate.estimate.is_none());
    assert_eq!(plan.preview.sources[1].label, "3D 片场封面");
    let job = submit(s, server, &plan);
    assert_eq!(job.node_id, scene.video);
    let video = s.node(scene.video).unwrap();
    assert_eq!(video.roll.main(), Some(&scene.main));
    assert_eq!(video.roll.len(), 2);
    let new_clip = video
        .roll
        .iter()
        .find(|clip| clip.id != scene.main.id)
        .unwrap();
    assert_eq!(
        new_clip.generation.as_ref().unwrap().references,
        [scene.shot, scene.stage]
    );
    let shot = s.node(scene.shot).unwrap().image.as_ref().unwrap();
    let poster = s
        .node(scene.stage)
        .unwrap()
        .stage
        .as_ref()
        .unwrap()
        .poster
        .as_ref()
        .unwrap();
    let first = png_url(&s.root.join(shot));
    let last = png_url(&s.root.join(poster));
    assert!(first != last);
    let (path, body) = server.media(2);
    assert_eq!(path, "/v1/videos");
    assert!(
        body == json!({
            "model":"motion-v1", "prompt":"从近景拉远", "seconds":2, "seed":new_clip.generation.as_ref().unwrap().seed,
            "first_frame":first, "last_frame":last,
        }),
        "first and last must match only their reviewed PNGs, never the GLB"
    );
    plan
}

fn motion() -> GenerationChoice {
    GenerationChoice {
        service_id: Some("motion".into()),
        ..Default::default()
    }
}
