//! End-to-end verification of Studio 12.11 core schema, A7 cross-canvas asset
//! variants, project-level continuity packs, `<Picture N>` anchor numbering,
//! anti-text hygiene, `#16` motion-guidance default, loopback Tela H3 wire,
//! and cross-canvas publish/copy.
#[path = "continuity_1211/loopback.rs"]
mod loopback;

use paida_core::{
    Session,
    audio::AudioAsset,
    canvas::{AssetRole, Board, Id, Kind, ProjectKind},
    continuity::{
        AssetCard, ContinuityPackCreate, ContinuityPackUpdate, StageAnchor, VariantCreate,
    },
    generation::{
        AnchorStrength, Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality,
        MotionGuidance, Profile, Settings,
    },
    media,
    project::{MEDIA, uid},
    render::{
        ANTI_TEXT_NEGATIVE_BASELINE, Options, ShotSettings, VideoMode, workflow_prompt_with_anchors,
    },
    stage3d::StageOp,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("paida-1211-{}", uid()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn isolated(run: impl FnOnce(&Path)) {
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if std::env::var("PAIDA_1211_ISOLATED").ok().as_deref() == Some(name) {
        let dir = PathBuf::from(std::env::var_os("PAIDA_1211_DIR").unwrap());
        run(&dir);
        return;
    }
    let tmp = Temp::new();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("PAIDA_1211_ISOLATED", name)
        .env("PAIDA_1211_DIR", &tmp.0)
        .env("PAIDA_NO_KEYCHAIN", "1")
        .env("PAIDA_DIALOGUE_DB", tmp.0.join("state/chat.sqlite"))
        .env("PAIDA_GENERATION_CONFIG", tmp.0.join("state/services.json"))
        .env("PAIDA_TASK_JOURNAL_PATH", tmp.0.join("state/tasks.json"))
        .env("PAIDA_RECEIPTS_PATH", tmp.0.join("state/receipts.json"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{stderr}"
    );
}

fn write_png(root: &Path, name: &str, rgba: [u8; 4]) -> PathBuf {
    let rel = Path::new(MEDIA).join(name);
    let full = root.join(&rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    let img = image::RgbaImage::from_pixel(64, 64, image::Rgba(rgba));
    image::DynamicImage::ImageRgba8(img)
        .save_with_format(&full, image::ImageFormat::Png)
        .unwrap();
    rel
}

fn make_tiny_mp4(root: &Path, name: &str) -> (PathBuf, Vec<u8>) {
    media::check_helpers().unwrap();
    let rel = Path::new(MEDIA).join(name);
    let full = root.join(&rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    let status = Command::new(media::binary("ffmpeg"))
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=0x224466:s=128x72:d=1:r=24",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-bf",
            "0",
            "-movflags",
            "+faststart",
        ])
        .arg(&full)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg fixture failed");
    let bytes = fs::read(&full).unwrap();
    (rel, bytes)
}

fn add_image_node(
    s: &mut Session,
    title: &str,
    role: AssetRole,
    file_name: &str,
    rgba: [u8; 4],
) -> Id {
    let rel = write_png(&s.root, file_name, rgba);
    let id = s
        .create_with_role(Kind::Image, [0., 0.], title, "定妆参考", Some(role))
        .unwrap();
    s.board.nodes.get_mut(&id).unwrap().image = Some(rel);
    id
}

fn add_audio_node(s: &mut Session, title: &str) -> Id {
    let rel = Path::new(MEDIA).join(format!("voice-{}.wav", uid()));
    let full = s.root.join(&rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(&full, b"RIFF\x24\0\0\0WAVEfmt ").unwrap();
    let id = s.create(Kind::Audio, [0., 0.], title, "人物原声").unwrap();
    s.board.nodes.get_mut(&id).unwrap().audio = Some(AudioAsset {
        id: uid(),
        file: rel,
        duration_ms: 1200,
        sample_rate: Some(16_000),
        channels: Some(1),
        peaks: vec![128; 16],
        capability: None,
        prompt: None,
        generation: None,
    });
    id
}

fn tela_catalogue(base_url: &str, cfg: Option<f32>) -> Catalogue {
    let mut entry = ModelEntry::new("h3-v3".into(), ModelModality::Video);
    entry.enable_tela_h3();
    if let Some(val) = cfg {
        entry.tela.as_mut().unwrap().cfg = Some(val);
    }
    let mut profile = Profile::new(Driver::Tela, "tela-h3".into());
    profile.name = "Tela H3".into();
    profile.base_url = base_url.to_owned();
    profile.models = vec![entry];
    profile.sync_capabilities_from_models();
    let defaults = profile
        .capabilities
        .iter()
        .map(|&c| (c, profile.id.clone()))
        .collect();
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults,
    })
    .unwrap()
}

fn openai_image_catalogue() -> Catalogue {
    let mut profile = Profile::new(Driver::Openai, "openai".into());
    profile.name = "OpenAI".into();
    profile.base_url = "http://127.0.0.1:1/v1".into();
    profile.model = "gpt-image-1".into();
    profile.capabilities = vec![Capability::Image, Capability::Edit];
    profile.credential = Some(Credential::Env("PAIDA_UNUSED_TEST_KEY".into()));
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults: [
            (Capability::Image, "openai".into()),
            (Capability::Edit, "openai".into()),
        ]
        .into(),
    })
    .unwrap()
}

fn wait_task(s: &mut Session, task_id: Id) -> paida_core::jobs::Receipt {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        s.collect_media();
        if let Some(r) = s.jobs.receipt(task_id)
            && !matches!(r.status, "running" | "stopping" | "pending")
        {
            return r.clone();
        }
        assert!(Instant::now() < deadline, "task {task_id} timed out");
        thread::sleep(Duration::from_millis(15));
    }
}

fn read_http_json(stream: &mut std::net::TcpStream) -> (String, Value) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let mut header_end = None;
    let mut content_len = 0usize;
    loop {
        let n = stream.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        if header_end.is_none()
            && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
        {
            header_end = Some(pos + 4);
            let headers = String::from_utf8_lossy(&raw[..pos]);
            for line in headers.lines() {
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
        }
        if let Some(end) = header_end
            && raw.len() >= end + content_len
        {
            break;
        }
    }
    let end = header_end.unwrap();
    let first_line = String::from_utf8_lossy(&raw[..end])
        .lines()
        .next()
        .unwrap_or("")
        .to_owned();
    let path = first_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("")
        .to_owned();
    let body: Value = serde_json::from_slice(&raw[end..end + content_len]).unwrap_or(Value::Null);
    (path, body)
}

#[test]
fn legacy_1210_project_json_flat_v1_v2_loads_and_serializes_unchanged() {
    let flat = json!({
        "view": {"offset": [0.0, 0.0], "zoom": 1.0},
        "next": 1,
        "nodes": {
            "1": {
                "id": 1, "pos": [10.0, 20.0], "size": [240.0, 164.0],
                "title": "旧图", "kind": "Image", "roll": {"clips": [], "main": null}, "prompt": "街角"
            }
        },
        "links": []
    });
    let board: Board = serde_json::from_value(flat).unwrap();
    assert!(board.continuity_packs.is_empty());
    assert!(board.get(1).unwrap().asset_card.is_none());
    let serialized = String::from_utf8(board.to_json().unwrap()).unwrap();
    for absent in [
        "continuity_packs",
        "asset_card",
        "continuity_pack_id",
        "anchor_strength",
        "motion_guidance",
        "no_onscreen_text",
        "shot_scale",
    ] {
        assert!(!serialized.contains(absent), "unexpected {absent}");
    }

    for format in ["paida.canvases.v1", "paida.canvases.v2"] {
        let multi = json!({
            "project_kind": "drama",
            "canvas_format": format,
            "next": 2,
            "active_canvas": 0,
            "canvases": [
                {"id": 0, "name": "主画布", "view": {"offset":[0.0,0.0], "zoom":1.0}, "nodes": {}, "links": []},
                {"id": 1, "name": "第二集", "view": {"offset":[0.0,0.0], "zoom":1.0}, "nodes": {}, "links": []}
            ]
        });
        let b: Board = serde_json::from_value(multi).unwrap();
        assert!(b.continuity_packs.is_empty());
        let out = String::from_utf8(b.to_json().unwrap()).unwrap();
        assert!(!out.contains("continuity_packs"));
    }
}

#[test]
fn asset_card_validation_and_a7_cross_canvas_variant_preserves_mother_and_ep1() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let mother = add_image_node(&mut s, "林岚", AssetRole::Character, "linlan-ep1.png", [200, 120, 90, 255]);
    let voice = add_audio_node(&mut s, "林岚声线");
    let stage = s.stage_create([400., 0.], Some("办公室片场"), Some("office")).unwrap();
    let text = s.create(Kind::Text, [0., 400.], "剧本", "第一集").unwrap();

    let card = AssetCard {
        subject_key: "char-linlan".into(),
        base_node_id: None,
        variant_label: Some("灰外套 · 第一集".into()),
        locked_traits: vec!["细圆框金属眼镜".into(), "右眉尾小痣".into()],
        variable_traits: vec!["浅灰针织外套".into()],
        voice_node_id: Some(voice),
        voice_label: None,
        voice_default_delivery: None,
        voice_tts_preset: None,
        stage_anchor: Some(StageAnchor {
            stage_node_id: stage,
            snapshot_id: None,
            camera_id: Some("cam-1".into()),
            shot_scale: Some("中景".into()),
            framing_note: Some("平视 · 约 35mm".into()),
        }),
    };
    // Reject asset_card on non-asset text node.
    assert!(
        s.update_node_full(text, None, None, None, None, None, None, Some(Some(card.clone())))
            .is_err()
    );
    s.update_node_full(mother, None, None, None, None, None, None, Some(Some(card.clone())))
        .unwrap();
    // Changing role to Plain without clearing asset_card must fail.
    assert!(
        s.update_node_full(mother, None, None, Some(AssetRole::Plain), None, None, None, None)
            .is_err()
    );
    assert!(s.undo());
    assert!(s.node(mother).unwrap().asset_card.is_none());
    assert!(s.redo());
    assert_eq!(s.node(mother).unwrap().asset_card.as_deref(), Some(&card));

    // Same-canvas variant connects mother -> variant and undoes in one step.
    let local_var = s
        .asset_variant_create(VariantCreate {
            base_node_id: mother,
            title: None,
            variant_label: "战损版".into(),
            variable_traits: Some(vec!["袖口撕裂".into()]),
            locked_traits: None,
            voice_node_id: None,
            prompt: None,
            target_canvas_id: None,
            position: None,
        })
        .unwrap();
    assert!(s.board.has_link(mother, local_var));
    // Same-canvas clone_nodes remaps AssetCard mother/voice/stage refs within cloned batch.
    let cloned = s
        .clone_nodes(&[mother, voice, stage, local_var], None, None, false)
        .unwrap();
    let cloned_mother = *cloned
        .node_ids
        .iter()
        .find(|&&id| s.node(id).unwrap().title.starts_with("林岚 · 副本"))
        .unwrap();
    let cloned_voice = *cloned
        .node_ids
        .iter()
        .find(|&&id| s.node(id).unwrap().kind == Kind::Audio)
        .unwrap();
    let cloned_stage = *cloned
        .node_ids
        .iter()
        .find(|&&id| s.node(id).unwrap().kind == Kind::Stage3D)
        .unwrap();
    let cloned_var_id = *cloned
        .node_ids
        .iter()
        .find(|&&id| s.node(id).unwrap().title.contains("战损版"))
        .unwrap();
    let cloned_card = s
        .node(cloned_var_id)
        .unwrap()
        .asset_card
        .as_deref()
        .unwrap();
    assert_eq!(cloned_card.base_node_id, Some(cloned_mother));
    assert_eq!(cloned_card.voice_node_id, Some(cloned_voice));
    assert_eq!(
        cloned_card.stage_anchor.as_ref().unwrap().stage_node_id,
        cloned_stage
    );
    assert!(s.undo()); // undo clone_nodes
    assert!(s.undo()); // undo local_var
    assert!(s.board.get(local_var).is_none());

    // Cross-canvas A7 variant onto Episode 2 leaves Episode 1 mother 100% untouched.
    let ep1 = s.board.active_canvas_id();
    let mother_before = s.node(mother).unwrap().clone();
    let ep2 = s.create_canvas("第二集").unwrap();
    let ep2_var = s
        .asset_variant_create(VariantCreate {
            base_node_id: mother,
            title: Some("林岚 · 红外套".into()),
            variant_label: "红外套 · 第二集".into(),
            variable_traits: Some(vec!["正红防风外套".into()]),
            locked_traits: None,
            voice_node_id: None,
            prompt: Some("林岚换上正红防风外套".into()),
            target_canvas_id: Some(ep2),
            position: Some([120., 80.]),
        })
        .unwrap();
    let var_node = s.node(ep2_var).unwrap().clone();
    let var_card = var_node.asset_card.as_deref().unwrap();
    assert_eq!(var_card.subject_key, "char-linlan");
    assert_eq!(var_card.base_node_id, Some(mother));
    assert_eq!(var_card.variant_label.as_deref(), Some("红外套 · 第二集"));
    assert_eq!(var_card.locked_traits, card.locked_traits);
    assert_eq!(var_card.variable_traits, vec!["正红防风外套".to_owned()]);
    assert_eq!(var_card.voice_node_id, Some(voice));
    assert_eq!(var_card.stage_anchor, card.stage_anchor);

    s.switch_canvas(ep1).unwrap();
    assert_eq!(s.node(mother).unwrap(), &mother_before);
    s.flush().unwrap();
    let root = s.root.clone();
    drop(s);
    let reopened = Session::open(root).unwrap();
    assert_eq!(reopened.board.project_node(ep2_var).unwrap(), &var_node);
}

#[test]
fn continuity_pack_crud_stage3d_extraction_undo_redo_and_health() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let hero = add_image_node(&mut s, "主管", AssetRole::Character, "lead.png", [180, 90, 60, 255]);
    let room = add_image_node(&mut s, "办公室大厅", AssetRole::Scene, "office-hall.png", [60, 120, 140, 255]);
    let prop = add_image_node(&mut s, "蓝色文件夹", AssetRole::Prop, "folder.png", [220, 220, 240, 255]);
    let stage = s.stage_create([600., 0.], Some("办公室 3D"), Some("office")).unwrap();
    let ops: Vec<StageOp> = serde_json::from_value(json!([
        {"op": "update_actor", "id": "actor-1", "character_node": hero, "outfit_label": "深灰西装"},
        {"op": "update_prop", "id": "desk-1", "material_node": prop, "material_label": "磨砂蓝"},
        {"op": "set_environment", "bg_source_node": room}
    ]))
    .unwrap();
    s.stage_apply(stage, &ops, true).unwrap();

    let pack = s
        .continuity_pack_create(ContinuityPackCreate {
            name: "办公室锁定包".into(),
            stage_node_id: Some(stage),
            style_constraints: vec!["冷白窗光与暖木地板对照".into()],
            negative_prompt: Some("extra folders".into()),
            no_onscreen_text: Some(true),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(pack.character_node_ids, vec![hero]);
    assert_eq!(pack.scene_node_id, Some(room));
    assert_eq!(pack.prop_node_ids, vec![prop]);
    let anchor = pack.stage_anchor.as_ref().unwrap();
    assert_eq!(anchor.stage_node_id, stage);
    assert!(anchor.shot_scale.is_some());
    assert!(anchor.framing_note.is_some());

    // Undo / redo create.
    assert!(s.undo());
    assert!(s.continuity_pack_list().is_empty());
    assert!(s.redo());
    assert_eq!(s.continuity_pack_list().len(), 1);
    assert!(s.continuity_pack_health(pack.id).unwrap().healthy);

    // Update & delete never remove nodes/files and are undoable.
    let updated = s
        .continuity_pack_update(ContinuityPackUpdate {
            pack_id: pack.id,
            name: Some("办公室 · 第二场".into()),
            clear_scene: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(updated.scene_node_id, None);
    s.continuity_pack_delete(pack.id).unwrap();
    assert!(s.continuity_pack_list().is_empty());
    assert!(s.board.project_node(hero).is_some());
    assert!(s.undo());
    assert_eq!(s.continuity_pack_list().len(), 1);

    // Put hero on canvas 1, create pack, then delete canvas 1 -> archived_canvas health error.
    let ep2 = s.create_canvas("临时集").unwrap();
    let ep2_char = add_image_node(&mut s, "助理", AssetRole::Character, "assistant.png", [90, 180, 120, 255]);
    let pack2 = s
        .continuity_pack_create(ContinuityPackCreate {
            name: "跨画布健康测试".into(),
            character_node_ids: vec![ep2_char],
            ..Default::default()
        })
        .unwrap();
    s.delete_canvas(ep2, "临时集").unwrap();
    let health = s.continuity_pack_health(pack2.id).unwrap();
    assert!(!health.healthy);
    assert_eq!(health.assets[0].status, "archived_canvas");

    s.services = tela_catalogue("http://127.0.0.1:1", None);
    let shot = s.create(Kind::Video, [0., 0.], "镜头", "助理转身").unwrap();
    let err = s
        .generation_plan(
            shot,
            Kind::Video,
            "助理转身",
            Options {
                continuity_pack_id: Some(pack2.id),
                references: Some(vec![]),
                video_mode: Some(VideoMode::Reference),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(err.contains("所在画布已删除"), "unexpected err: {err}");

    s.restore_canvas(ep2).unwrap();
    assert!(s.continuity_pack_health(pack2.id).unwrap().healthy);
}

#[test]
fn authoritative_picture_numbering_and_anti_text_hygiene() {
    // 1. Authoritative <Picture 1..K> -> <Picture K+1> (first) -> <Picture K+2> (last).
    let compiled = workflow_prompt_with_anchors(
        "让 @图片[10] 在 @图片[20] 手持 @图片[30]，参考 @图片[40]，从 @图片[50] 动作至 @图片[60]，节奏同 @视频[70]，配音 @音频[80]",
        &[10, 20, 30, 40],
        Some(50),
        Some(60),
        &[70],
        &[80],
    )
    .unwrap();
    assert_eq!(
        compiled,
        "让 <Picture 1> 在 <Picture 2> 手持 <Picture 3>，参考 <Picture 4>，从 <Picture 5> 动作至 <Picture 6>，节奏同 <Video 1>，配音 <Audio 1>"
    );

    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let c1 = add_image_node(&mut s, "职员", AssetRole::Character, "staff.png", [200, 60, 80, 255]);
    let f1 = add_image_node(&mut s, "起幅", AssetRole::Plain, "f1.png", [40, 40, 80, 255]);
    let f2 = add_image_node(&mut s, "收幅", AssetRole::Plain, "f2.png", [80, 40, 40, 255]);
    let pack = s
        .continuity_pack_create(ContinuityPackCreate {
            name: "会议室锁定包".into(),
            character_node_ids: vec![c1],
            negative_prompt: Some("double phones".into()),
            no_onscreen_text: Some(true),
            ..Default::default()
        })
        .unwrap();
    let vid = s
        .create(
            Kind::Video,
            [300., 0.],
            "签收",
            "职员回头，画面无字，不要出现文字，她轻声说“请签收”",
        )
        .unwrap();
    s.link(f1, vid, true).unwrap();
    s.link(f2, vid, true).unwrap();

    // Validation: tail without head, overlap with pack, anchors on Image.
    s.services = tela_catalogue("http://127.0.0.1:1", None);
    assert!(
        s.generation_plan(
            vid,
            Kind::Video,
            "动作",
            Options {
                last_frame_id: Some(f2),
                video_mode: Some(VideoMode::Reference),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        s.generation_plan(
            vid,
            Kind::Video,
            "动作",
            Options {
                continuity_pack_id: Some(pack.id),
                first_frame_id: Some(c1),
                video_mode: Some(VideoMode::Reference),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        s.generation_plan(
            c1,
            Kind::Image,
            "重绘",
            Options {
                first_frame_id: Some(f1),
                ..Default::default()
            }
        )
        .is_err()
    );

    // Anti-text hygiene on Tela H3 (CFG inactive -> warning; node.prompt untouched).
    let raw_prompt = s.node(vid).unwrap().prompt.clone();
    let est = s
        .generation_plan(
            vid,
            Kind::Video,
            &raw_prompt,
            Options {
                continuity_pack_id: Some(pack.id),
                first_frame_id: Some(f1),
                last_frame_id: Some(f2),
                video_mode: Some(VideoMode::Reference),
                generate_audio: Some(false),
                negative_prompt: Some("blurred glasses".into()),
                shot_scale: Some("近景".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(s.node(vid).unwrap().prompt, raw_prompt);
    assert!(est.no_onscreen_text);
    assert!(!est.cfg_active);
    assert!(est.negative_prompt_active);
    assert!(!est.wire_prompt.contains("画面无字"));
    assert!(!est.wire_prompt.contains("不要出现文字"));
    assert!(
        est.wire_prompt.contains(
            "Clean live-action cinematic footage, continuous pure photographic frame, silent visual acting."
        )
    );
    assert!(!est.wire_prompt.contains("无额外叠加"));
    assert!(est.wire_prompt.contains("<Picture 1>"));
    assert!(est.wire_prompt.contains("景别：近景"));
    let neg = est.wire_negative_prompt.as_deref().unwrap();
    assert!(neg.contains(ANTI_TEXT_NEGATIVE_BASELINE));
    assert!(neg.contains("double phones"));
    assert!(neg.contains("blurred glasses"));
    assert!(est.warnings.iter().any(|w| w.contains("反话短语")));
    assert!(est.warnings.iter().any(|w| w.contains("引号对白")));
    assert!(est.warnings.iter().any(|w| w.contains("CFG > 1.0")));

    // Enable CFG = 2.0 on Tela H3 -> cfg_active == true, no CFG warning.
    s.services = tela_catalogue("http://127.0.0.1:1", Some(2.0));
    let est_cfg = s
        .generation_plan(
            vid,
            Kind::Video,
            &raw_prompt,
            Options {
                continuity_pack_id: Some(pack.id),
                first_frame_id: Some(f1),
                video_mode: Some(VideoMode::Reference),
                generate_audio: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(est_cfg.cfg_active);
    assert!(!est_cfg.warnings.iter().any(|w| w.contains("CFG > 1.0")));

    // On OpenAI (no negative prompt support): no_onscreen_text degrades cleanly
    // to Defense A + warning, while explicit negative_prompt is honestly rejected.
    s.services = openai_image_catalogue();
    let img_target = s.create(Kind::Image, [600., 0.], "静帧", "窗边画面无字").unwrap();
    let est_oai = s
        .generation_plan(
            img_target,
            Kind::Image,
            "窗边画面无字",
            Options {
                no_onscreen_text: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(est_oai.wire_negative_prompt.is_none());
    assert!(!est_oai.wire_prompt.contains("画面无字"));
    assert!(est_oai.warnings.iter().any(|w| w.contains("不支持负向提示词")));
    assert!(
        s.generation_plan(
            img_target,
            Kind::Image,
            "窗边",
            Options {
                negative_prompt: Some("watermark".into()),
                ..Default::default()
            }
        )
        .is_err()
    );
}
