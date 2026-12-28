//! Failure handling for preflight and durable approval. A child per case keeps
//! the SQLite path, journals and synthetic provider independent from the device.
use super::*;
use crate::{
    canvas::{Kind, ProjectKind},
    conversations::{Message, Proposal, Role},
    generation::{Capability, Catalogue, Credential, Settings, install_plugin},
    project::{MEDIA, uid},
    stage::StageCaptureOptions,
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command};

const PLUGIN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../plugins/creative-provider/provider.js"
));
const CALL: &str = "generation_one";

fn isolated(run: impl FnOnce(&mut Session)) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if std::env::var("PAIDA_REVIEW_TEST").ok().as_deref() == Some(name) {
        let dir = PathBuf::from(std::env::var_os("PAIDA_LIBRARY_DIR").unwrap());
        let mut session = Session::create_project(&dir, ProjectKind::Drama).unwrap();
        session.services = provider(PLUGIN, "http://127.0.0.1:1");
        run(&mut session);
        return;
    }
    let dir = std::env::temp_dir().join(format!("paida-plan-{}", uid()));
    fs::create_dir(&dir).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("PAIDA_REVIEW_TEST", name)
        .env("PAIDA_NO_KEYCHAIN", "1")
        .env("PAIDA_LIBRARY_DIR", dir.join("library"))
        .env("PAIDA_DIALOGUE_DB", dir.join("state/chat.sqlite"))
        .env("PAIDA_GENERATION_CONFIG", dir.join("state/unused.json"))
        .env("PAIDA_TASK_JOURNAL_PATH", dir.join("tasks.json"))
        .env("PAIDA_RECEIPTS_PATH", dir.join("receipts.json"))
        .env("PAIDA_TEST_REVIEW_KEY", "synthetic-media-only")
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{stderr}"
    );
}

fn provider(script: &str, base: &str) -> Catalogue {
    let mut p = install_plugin(script.to_owned(), "studio-media".to_owned()).unwrap();
    p.base_url = base.to_owned();
    p.name = "本机演练".into();
    p.credential = Some(Credential::Env("PAIDA_TEST_REVIEW_KEY".into()));
    let defaults = p.capabilities.iter().map(|&c| (c, p.id.clone())).collect();
    Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults,
    })
    .unwrap()
}

fn seed(s: &mut Session, refs: &[Id], arguments: Value) -> (Id, Id) {
    let mut thread = Thread::new("试拍".into(), "chat".into(), "chat-v1".into());
    let mut user = Message::new(Role::User, "给我一份生成提案".into());
    user.refs = context::prepare_references(&s.board, &s.root, refs, false)
        .unwrap()
        .refs;
    thread.messages.push(user);
    let mut reply = Message::new(Role::Assistant, "等待确认".into());
    let canvas = s.board.active_canvas_id();
    reply.canvas_id = (canvas != 0).then_some(canvas);
    let msg = reply.id;
    reply.proposals.push(Proposal {
        call_id: CALL.into(),
        name: TOOL.into(),
        arguments,
        status: "pending".into(),
    });
    thread.messages.push(reply);
    Store::for_project(&s.root)
        .unwrap()
        .save(&mut thread)
        .unwrap();
    s.director_open(thread.id).unwrap();
    (thread.id, msg)
}

fn photo(s: &mut Session) -> Id {
    let id = s
        .stage_create([0., 0.], Some("拆景"), Some("office"))
        .unwrap();
    s.stage_capture(
        id,
        StageCaptureOptions {
            width: Some(192),
            height: Some(128),
            ..Default::default()
        },
    )
    .unwrap()
    .created_nodes[0]
}

fn image_request(refs: &[Id]) -> Value {
    let resolution = if refs.is_empty() { "2K" } else { "1K" };
    json!({"kind":"image","title":"窗边反打","prompt":"傍晚的窗边光线","reference_ids":refs,
        "resolution":resolution, "aspect_ratio":"16:9"})
}

fn quote(s: &mut Session, (thread, msg): (Id, Id)) -> GenerationReview {
    s.director_generation_plan(thread, msg, CALL, GenerationChoice::default())
        .unwrap()
}

fn no_send(s: &mut Session, review: &GenerationReview) -> String {
    let err = s
        .director_generation_submit(
            review.thread_id,
            review.message_id,
            &review.call_id,
            &review.plan_id,
            true,
            true,
        )
        .unwrap_err();
    assert!(!s.busy());
    assert_eq!(s.jobs.receipts().count(), 0);
    err
}

#[test]
fn chat_sees_stage_roles_but_no_local_task_ids() {
    isolated(|s| {
        let shot = photo(s);
        let video = s.create(Kind::Video, [500., 0.], "排练", "").unwrap();
        let clip = crate::video::Clip::new(
            93021256321,
            PathBuf::from("episodes/ep01/assets/private.mp4"),
            [1280, 720],
            2.,
        );
        assert!(s.board.receive(video, clip));
        let data = context::prepare_references(&s.board, &s.root, &[video, shot], false).unwrap();
        assert!(data.images.is_empty());
        let context: Value = serde_json::from_str(&data.context_json).unwrap();
        let rows = &context["references"];
        // Chat metadata keeps Director's deterministic sort. Generation has
        // its own explicit order to distinguish start and end frames.
        assert_eq!(rows[0]["node_id"], shot);
        assert_eq!(rows[0]["generation_reference"], "3D 机位照片");
        assert_eq!(rows[1]["node_id"], video);
        assert_eq!(rows[1]["generation_reference"], "视频主候选封面");
        assert!(!data.context_json.contains("main_take_id"));
        assert!(!data.context_json.contains("93021256321"));
        assert!(!data.context_json.contains("private.mp4"));
    });
}

#[test]
fn cost_review_uses_the_exact_sources_but_exposes_no_hidden_data() {
    isolated(|s| {
        let image = photo(s);
        let text = s
            .create(Kind::Text, [120., 340.], "口述", "灯光必须从左侧进入")
            .unwrap();
        let unrelated = s
            .create(Kind::Text, [400., 400.], "无关", "另一场的剧情")
            .unwrap();
        let mut args = image_request(&[image]);
        args["text_reference_ids"] = json!([text]);
        let ids = seed(s, &[image, text, unrelated], args);
        s.flush().unwrap();
        let old = s.board.to_json().unwrap();
        let revision = s.revision;
        let version = s.director_current().unwrap().version;
        s.selected = vec![unrelated];
        let review = quote(s, ids);
        assert_eq!(review.estimate.reference_ids, [image]);
        assert_eq!(review.estimate.text_reference_ids, [text]);
        assert_eq!(review.estimate.capability, Capability::Edit);
        assert_eq!(review.estimate.model.as_deref(), Some("generic-image-v1"));
        assert_eq!(review.estimate.estimate.as_ref().unwrap().amount, 0.03);
        assert_eq!(review.preview.sources[0].label, "3D 机位照片");
        assert_eq!(review.wire_prompt, "灯光必须从左侧进入\n\n傍晚的窗边光线");
        let output = serde_json::to_string(&review).unwrap();
        for secret in [
            "灯光必须",
            "另一场",
            "127.0.0.1",
            "synthetic-media",
            "PAIDA_TEST",
            MEDIA,
            "wire_prompt",
            "plugin.source",
            "api_key",
        ] {
            assert!(!output.contains(secret), "{secret}");
        }
        assert!(s.director_decide(ids.0, ids.1, CALL, true).is_err());
        assert!(
            s.director_generation_submit(ids.0, ids.1, CALL, &review.plan_id, false, true)
                .is_err()
        );
        assert_eq!(s.board.to_json().unwrap(), old);
        assert_eq!(s.revision, revision);
        assert_eq!(s.director_current().unwrap().version, version);
        assert_eq!(s.selected, [unrelated]);
        assert!(!crate::jobs::task_journal_path().unwrap().exists());
        s.director_decide(ids.0, ids.1, CALL, false).unwrap();
        no_send(s, &review);
        assert_eq!(s.board.to_json().unwrap(), old);
        assert_eq!(
            s.director_current().unwrap().messages[1].proposals[0].status,
            "rejected"
        );
    })
}

#[test]
fn changed_model_endpoint_quote_or_device_version_requires_reconfirmation() {
    isolated(|s| {
        let ids = seed(s, &[], image_request(&[]));
        let first = quote(s, ids);
        s.services = provider(PLUGIN, "http://127.0.0.1:2");
        assert!(no_send(s, &first).contains("变化"));
        let second = quote(s, ids);
        assert_eq!(first.estimate, second.estimate);
        s.services = provider(
            &PLUGIN.replace("0.06 : 0.03", "0.16 : 0.03"),
            "http://127.0.0.1:2",
        );
        assert!(no_send(s, &second).contains("费用"));
        let new_price = quote(s, ids);
        assert_eq!(new_price.estimate.estimate.as_ref().unwrap().amount, 0.16);
        let store = Store::for_project(&s.root).unwrap();
        let mut concurrently = store.get(ids.0).unwrap().unwrap();
        concurrently.title = "新的标题".into();
        store.save(&mut concurrently).unwrap();
        no_send(s, &new_price);
        let thread = store.get(ids.0).unwrap().unwrap();
        assert_eq!(thread.title, "新的标题");
        assert_eq!(thread.messages[1].proposals[0].status, "pending");
        assert!(s.board.nodes.is_empty());
    })
}

#[test]
fn old_handles_cannot_approve_different_prompts_threads_or_expired_reviews() {
    isolated(|s| {
        let ids = seed(s, &[], image_request(&[]));
        let first = quote(s, ids);
        let choice = GenerationChoice {
            prompt: Some("换成黎明".into()),
            ..Default::default()
        };
        let revised = s
            .director_generation_plan(ids.0, ids.1, CALL, choice)
            .unwrap();
        assert_eq!(revised.wire_prompt, "换成黎明");
        assert_ne!(first.plan_id, revised.plan_id);
        no_send(s, &first);
        let mut other = revised.clone();
        other.message_id += 1;
        no_send(s, &other);
        let bad_choice = GenerationChoice {
            service_id: Some("not-configured".into()),
            ..Default::default()
        };
        assert!(
            s.director_generation_plan(ids.0, ids.1, CALL, bad_choice)
                .is_err()
        );
        no_send(s, &revised);
        let discarded = quote(s, ids);
        s.director_generation_discard(&discarded.plan_id);
        no_send(s, &discarded);
        let expired = quote(s, ids);
        s.director.generation_reviews.0.front_mut().unwrap().issued -= LIFETIME;
        no_send(s, &expired);
        let switched = quote(s, ids);
        s.director_new().unwrap();
        no_send(s, &switched);
        let restart = quote(s, ids);
        let root = s.root.clone();
        drop(std::mem::take(s));
        let mut reopened = Session::open(root).unwrap();
        reopened.services = provider(PLUGIN, "http://127.0.0.1:1");
        no_send(&mut reopened, &restart);
    })
}

#[test]
fn read_only_preflight_rejects_wrong_canvas_deleted_or_replaced_assets() {
    isolated(|s| {
        let image = photo(s);
        let ids = seed(s, &[image], image_request(&[image]));
        let first = quote(s, ids);
        let canvas = s.board.active_canvas_id();
        s.create_canvas("隔壁场次").unwrap();
        assert!(no_send(s, &first).contains("画布"));
        assert!(s.board.nodes.is_empty());
        s.switch_canvas(canvas).unwrap();
        let next = quote(s, ids);
        let path = s.root.join(s.node(image).unwrap().image.as_ref().unwrap());
        let mut original = fs::read(&path).unwrap();
        original[25] ^= 1;
        fs::write(&path, original).unwrap();
        assert!(no_send(s, &next).contains("素材"));
        fs::remove_file(&path).unwrap();
        assert!(
            s.director_generation_plan(ids.0, ids.1, CALL, Default::default())
                .is_err()
        );
    })
}

#[test]
fn rejecting_bad_inputs_or_cycles_never_allocates_a_target() {
    isolated(|s| {
        let image = photo(s);
        let blank = s.create(Kind::Image, [1150., 120.], "结果", "").unwrap();
        let wrong = seed(s, &[], image_request(&[image]));
        assert!(
            s.director_generation_plan(wrong.0, wrong.1, CALL, Default::default())
                .is_err()
        );
        let mut filled = image_request(&[]);
        filled["target_node_id"] = json!(image);
        let ids = seed(s, &[image], filled);
        assert!(
            s.director_generation_plan(ids.0, ids.1, CALL, Default::default())
                .is_err()
        );
        let mut request = image_request(&[image]);
        request["target_node_id"] = json!(blank);
        let ids = seed(s, &[image, blank], request);
        s.link(blank, image, true).unwrap();
        let before = s.board.to_json().unwrap();
        let err = s
            .director_generation_plan(ids.0, ids.1, CALL, Default::default())
            .unwrap_err();
        assert!(err.contains("循环"));
        assert_eq!(s.board.to_json().unwrap(), before);
        assert!(!s.busy());
    })
}

#[test]
fn no_request_on_unwritable_journal_or_unsavable_canvas() {
    isolated(|s| {
        let image = photo(s);
        let ids = seed(s, &[image], image_request(&[image]));
        s.flush().unwrap();
        let before = s.board.to_json().unwrap();
        let revision = s.revision;
        let journal = crate::jobs::task_journal_path().unwrap();
        let review = quote(s, ids);
        fs::write(&journal, b"invalid local record").unwrap();
        assert!(no_send(s, &review).contains("任务日志"));
        assert_eq!(fs::read(&journal).unwrap(), b"invalid local record");
        fs::remove_file(&journal).unwrap();
        let file = s.root.join("episodes/ep01/canvases/main.canvas.json");
        let backup = file.with_extension("saved");
        let review = quote(s, ids);
        fs::rename(&file, &backup).unwrap();
        fs::create_dir(&file).unwrap();
        let err = no_send(s, &review);
        fs::remove_dir(&file).unwrap();
        fs::rename(&backup, &file).unwrap();
        assert!(err.contains("保存"), "{err}");
        assert_eq!(s.board.to_json().unwrap(), before);
        assert_eq!(s.revision, revision);
        assert!(crate::jobs::TaskJournal::load(&journal).entries.is_empty());
        let state = s.director_current().unwrap();
        assert_eq!(state.messages.len(), 2);
        assert_eq!(state.messages[1].proposals[0].status, "pending");
        let retry = quote(s, ids);
        assert_ne!(review.plan_id, retry.plan_id);
    })
}

#[test]
fn runtime_plugin_limits_apply_even_to_partial_model_catalogues() {
    isolated(|s| {
        // Older device catalogues may list 2K for the model without the
        // per-capability table. The plugin narrows Edit to 1K at runtime.
        let mut profile = install_plugin(PLUGIN.to_owned(), "studio-media".to_owned()).unwrap();
        profile.base_url = "http://127.0.0.1:1".into();
        for model in &mut profile.models {
            model.edit_profiles.clear();
        }
        let defaults = profile
            .capabilities
            .iter()
            .map(|&c| (c, profile.id.clone()))
            .collect();
        s.services = Catalogue::new(Settings {
            version: 1,
            services: vec![profile],
            defaults,
        })
        .unwrap();
        let shot = photo(s);
        let mut args = image_request(&[shot]);
        args["resolution"] = "2K".into();
        let (thread, msg) = seed(s, &[shot], args);
        let rejected = s.director_generation_plan(thread, msg, CALL, Default::default());
        assert!(
            rejected.is_err(),
            "runtime limits must block an unsupported quote"
        );
        let choice = GenerationChoice {
            parameters: Some(crate::director::GenerationParameters {
                resolution: Some("1K".into()),
                aspect_ratio: Some("16:9".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let approved = s
            .director_generation_plan(thread, msg, CALL, choice)
            .unwrap();
        assert_eq!(approved.estimate.estimate.unwrap().amount, 0.03);
        assert!(!s.busy());
    });
}

#[test]
fn operator_can_requote_unsupported_sizes_without_changing_the_proposal() {
    use crate::director::GenerationParameters;
    isolated(|s| {
        let image = photo(s);
        let mut args = image_request(&[image]);
        args["resolution"] = "2K".into();
        let ids = seed(s, &[image], args.clone());
        let error = s
            .director_generation_plan(ids.0, ids.1, CALL, Default::default())
            .unwrap_err();
        assert!(error.contains("不受当前模型支持"), "{error}");
        let choice = GenerationChoice {
            parameters: Some(GenerationParameters {
                resolution: Some("1K".into()),
                aspect_ratio: Some("16:9".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let selected = s
            .director_generation_plan(ids.0, ids.1, CALL, choice)
            .unwrap();
        assert_eq!(selected.estimate.resolution.as_deref(), Some("1K"));
        assert_eq!(selected.estimate.estimate.unwrap().amount, 0.03);
        assert_eq!(selected.estimate.reference_ids, [image]);
        let invalid = GenerationChoice {
            parameters: Some(GenerationParameters {
                seconds: Some(5),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(
            s.director_generation_plan(ids.0, ids.1, CALL, invalid)
                .is_err()
        );
        assert_eq!(
            s.director_current().unwrap().messages[1].proposals[0].arguments,
            args
        );
        assert!(!s.busy());
    });
}

#[test]
fn malformed_image_and_a_changed_reference_are_not_sent_to_a_provider() {
    isolated(|s| {
        let picture = photo(s);
        let file = s
            .root
            .join(s.node(picture).unwrap().image.as_ref().unwrap());
        fs::write(&file, b"not a photo").unwrap();
        let ids = seed(s, &[picture], image_request(&[picture]));
        assert!(
            s.director_generation_plan(ids.0, ids.1, CALL, Default::default())
                .is_err()
        );
        assert!(!s.busy());
    });
}

#[test]
fn anchored_reference_and_continuity_pack_proposals_enforce_scope_media_and_plan_cleanly() {
    isolated(|s| {
        let hero = photo(s);
        let f1 = photo(s);
        let f2 = photo(s);
        s.update_node_full(
            hero,
            Some("主角".into()),
            None,
            Some(crate::canvas::AssetRole::Character),
            None,
            None,
            None,
            Some(Some(crate::continuity::AssetCard {
                subject_key: "char-hero".into(),
                locked_traits: vec!["青灰长衫".into()],
                ..Default::default()
            })),
        )
        .unwrap();
        let pack = s
            .continuity_pack_create(crate::continuity::ContinuityPackCreate {
                name: "导演锁定包".into(),
                character_node_ids: vec![hero],
                no_onscreen_text: Some(true),
                ..Default::default()
            })
            .unwrap();

        // Context DATA exposes asset_card & continuity_pack summary and updates fingerprint.
        let before_refs = context::prepare_references(&s.board, &s.root, &[hero], false).unwrap();
        assert!(before_refs.context_json.contains("char-hero"));
        assert!(before_refs.context_json.contains("青灰长衫"));
        s.update_node_full(
            hero,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(Some(crate::continuity::AssetCard {
                subject_key: "char-hero".into(),
                locked_traits: vec!["青灰长衫".into(), "玉佩".into()],
                ..Default::default()
            })),
        )
        .unwrap();
        let after_refs = context::prepare_references(&s.board, &s.root, &[hero], false).unwrap();
        assert_ne!(before_refs.refs[0].version, after_refs.refs[0].version);

        // Configure Tela H3 for anchored ReferenceToVideo planning.
        let mut entry = crate::generation::ModelEntry::new(
            "h3-v3".into(),
            crate::generation::ModelModality::Video,
        );
        entry.enable_tela_h3();
        entry.tela.as_mut().unwrap().cfg = Some(2.0);
        let mut tela = crate::generation::Profile::new(
            crate::generation::Driver::Tela,
            "tela-h3".into(),
        );
        tela.name = "Tela H3".into();
        tela.base_url = "http://127.0.0.1:1".into();
        tela.models = vec![entry];
        tela.sync_capabilities_from_models();
        let defaults = tela
            .capabilities
            .iter()
            .map(|&c| (c, tela.id.clone()))
            .collect();
        s.services = Catalogue::new(Settings {
            version: 1,
            services: vec![tela],
            defaults,
        })
        .unwrap();

        // 1. Anchor outside explicit turn references must fail scope check.
        let bad = seed(
            s,
            &[hero],
            json!({
                "kind": "video",
                "title": "越权起幅",
                "prompt": "推进镜头",
                "reference_ids": [],
                "first_frame_id": f1,
                "continuity_pack_id": pack.id,
                "video_mode": "reference"
            }),
        );
        assert!(
            s.director_generation_plan(bad.0, bad.1, CALL, Default::default())
                .is_err()
        );

        // 2. Pack-only proposal (empty reference_ids, no anchors) still marks uses_media = true.
        let pack_only = seed(
            s,
            &[],
            json!({
                "kind": "video",
                "title": "纯锁定包镜头",
                "prompt": "人物转身",
                "reference_ids": [],
                "continuity_pack_id": pack.id,
                "video_mode": "reference"
            }),
        );
        assert!(
            s.director_generation_uses_media(pack_only.0, pack_only.1, CALL)
                .unwrap()
        );

        // 3. Valid anchored + pack proposal builds review cleanly without leaking wire_prompt.
        let ok = seed(
            s,
            &[f1, f2],
            json!({
                "kind": "video",
                "title": "锚定推镜",
                "prompt": "人物转身，画面无字",
                "reference_ids": [],
                "first_frame_id": f1,
                "last_frame_id": f2,
                "continuity_pack_id": pack.id,
                "video_mode": "reference",
                "anchor_strength": "balanced",
                "no_onscreen_text": true,
                "shot_scale": "近景"
            }),
        );
        let review = quote(s, ok);
        assert_eq!(review.preview.first_frame_id, Some(f1));
        assert_eq!(review.preview.last_frame_id, Some(f2));
        assert_eq!(review.preview.continuity_pack_id, Some(pack.id));
        assert_eq!(review.estimate.first_frame_id, Some(f1));
        assert_eq!(review.estimate.last_frame_id, Some(f2));
        assert_eq!(review.estimate.pack_asset_ids, vec![hero]);
        assert!(review.estimate.cfg_active);
        assert!(review.estimate.no_onscreen_text);
        assert!(!review.wire_prompt.contains("画面无字"));
        assert!(review.wire_prompt.contains("<Picture 1>"));
        let serialized = serde_json::to_string(&review).unwrap();
        assert!(!serialized.contains("wire_prompt"));
        assert!(!serialized.contains("wire_negative_prompt"));
    });
}
