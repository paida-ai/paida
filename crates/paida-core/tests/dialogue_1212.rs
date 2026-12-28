//! Studio 12.12 integration tests: multi-character voice cast profiles,
//! structured per-shot dialogue tracks, ADR 0016 prompt/negative compilation,
//! 12.11 backward compatibility, cross-canvas copy, and real bundled FFmpeg
//! 48 kHz mixing / phone bandpass / lossless packet & retake audio splicing.
#[path = "dialogue_1212/media_ffmpeg.rs"]
mod media_ffmpeg;

use paida_core::{
    Session,
    audio::AudioCapability,
    canvas::{AssetRole, Id, Kind, ProjectKind},
    continuity::{AssetCard, ContinuityPackCreate, VariantCreate},
    dialogue::{DialogueDelivery, DialogueLineInput, DialogueTrackUpdate, SpeakerReassign},
    generation::{
        Catalogue, Driver, LipSyncWindow, ModelEntry, ModelModality, PerformanceMode, Profile,
        ReferenceAudioUse, Settings,
    },
    media,
    project::uid,
    render::{Options, VideoMode},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

pub(crate) struct Temp(pub PathBuf);

impl Temp {
    pub fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("paida-1212-{}", uid()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn poll_task(s: &mut Session, task: Id) -> paida_core::jobs::Receipt {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        s.collect_media();
        if let Some(r) = s.jobs.receipt(task).cloned()
            && !matches!(r.status, "running" | "stopping" | "pending")
        {
            assert_eq!(
                r.status, "completed",
                "task {task} failed with message: {}",
                r.message
            );
            return r;
        }
        assert!(Instant::now() < deadline, "task {task} timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Pure-Rust synthetic 44.1 kHz mono PCM-16 WAV generator (no external fixtures).
pub(crate) fn synth_wav_44k(duration_ms: u32, tones: &[(f64, f64)]) -> Vec<u8> {
    let sr = 44_100u32;
    let frames = ((u64::from(duration_ms) * u64::from(sr)) / 1000) as usize;
    let data_bytes = (frames * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..frames {
        let t = i as f64 / f64::from(sr);
        let mut sum = 0.0f64;
        for &(freq, amp) in tones {
            sum += amp * (2.0 * std::f64::consts::PI * freq * t).sin();
        }
        let sample = (sum * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

pub(crate) fn add_audio_node(s: &mut Session, title: &str, duration_ms: u32, freq: f64) -> Id {
    let wav = synth_wav_44k(duration_ms, &[(freq, 0.5)]);
    add_audio_bytes(s, title, &wav)
}

pub(crate) fn add_audio_bytes(s: &mut Session, title: &str, wav: &[u8]) -> Id {
    let id = s.create(Kind::Audio, [0., 0.], title, "").unwrap();
    let res = s
        .publish_generated_audio_bytes(
            Some(id),
            "wav",
            wav,
            paida_core::audio::AudioMetadata {
                capability: Some(AudioCapability::Speech),
                prompt: Some(title.into()),
                generation: None,
            },
            &[],
            false,
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(res.node_id, id);
    id
}

pub(crate) fn add_image_node(
    s: &mut Session,
    title: &str,
    role: AssetRole,
    file_name: &str,
    rgba: [u8; 4],
) -> Id {
    let rel = PathBuf::from("episodes/ep01/assets").join(file_name);
    let abs = s.root.join(&rel);
    fs::create_dir_all(abs.parent().unwrap()).unwrap();
    let img = image::RgbaImage::from_pixel(64, 64, image::Rgba(rgba));
    img.save(&abs).unwrap();
    let id = s
        .create_with_role(Kind::Image, [0., 0.], title, "", Some(role))
        .unwrap();
    s.board.nodes.get_mut(&id).unwrap().image = Some(rel);
    id
}

pub(crate) fn run_cmd(mut cmd: Command) -> Vec<u8> {
    let out = cmd.output().expect("spawn ffmpeg/ffprobe");
    assert!(
        out.status.success(),
        "command failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

pub(crate) fn synth_mp4(
    dir: &Path,
    name: &str,
    fps: u32,
    frames: u32,
    color: &str,
    audio_freq_hz: Option<f64>,
) -> Vec<u8> {
    let path = dir.join(name);
    let dur = format!("{:.6}", f64::from(frames) / f64::from(fps));
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-y",
        "-f",
        "lavfi",
        "-i",
        &format!("color=c={color}:s=96x64:r={fps}:d={dur}"),
    ]);
    if let Some(freq) = audio_freq_hz {
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency={freq}:sample_rate=48000:duration={dur}"),
        ]);
    }
    cmd.args([
        "-map",
        "0:v:0",
        "-frames:v",
        &frames.to_string(),
        "-c:v",
        "libx264",
        "-preset",
        "medium",
        "-threads",
        "1",
        "-crf",
        "16",
        "-bf",
        "0",
        "-g",
        &fps.to_string(),
        "-keyint_min",
        &fps.to_string(),
        "-sc_threshold",
        "0",
        "-pix_fmt",
        "yuv420p",
        "-colorspace",
        "bt709",
        "-color_range",
        "tv",
        "-vf",
        "setsar=0",
        "-r",
        &fps.to_string(),
        "-fps_mode",
        "cfr",
    ]);
    if audio_freq_hz.is_some() {
        cmd.args([
            "-map",
            "1:a:0",
            "-c:a",
            "aac",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-b:a",
            "192k",
            "-movie_timescale",
            "48000",
        ]);
    } else {
        cmd.arg("-an");
    }
    cmd.args(["-movflags", "+faststart"]).arg(&path);
    run_cmd(cmd);
    fs::read(&path).unwrap()
}

pub(crate) fn upload_video_node(s: &mut Session, title: &str, mp4: Vec<u8>) -> (Id, Id) {
    let id = s.create(Kind::Video, [0., 0.], title, "").unwrap();
    let task = s.upload(Some(id), "mp4", mp4).unwrap();
    let receipt = poll_task(s, task);
    (id, receipt.take_id.unwrap())
}

fn tela_catalogue(cfg: Option<f32>) -> Catalogue {
    let mut entry = ModelEntry::new("h3-v3".into(), ModelModality::Video);
    entry.enable_tela_h3();
    if let Some(val) = cfg {
        entry.tela.as_mut().unwrap().cfg = Some(val);
    }
    let mut profile = Profile::new(Driver::Tela, "tela-local".into());
    profile.name = "Tela Local".into();
    profile.base_url = "http://127.0.0.1:18080".into();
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

#[test]
fn legacy_1211_project_json_loads_cleanly_and_omits_empty_1212_fields() {
    // 1. Flat 12.11 project JSON (no canvases array, no 12.12 fields).
    let flat = serde_json::json!({
        "view": { "offset": [0.0, 0.0], "zoom": 1.0 },
        "next": 10,
        "project_kind": "drama",
        "nodes": {
            "2": {
                "id": 2,
                "kind": "Image",
                "asset_role": "character",
                "pos": [0.0, 0.0],
                "size": [240.0, 320.0],
                "title": "林岚",
                "prompt": "",
                "roll": { "selected": null, "clips": [] },
                "asset_card": {
                    "subject_key": "char-linlan",
                    "locked_traits": ["细圆框金属眼镜"]
                }
            },
            "3": {
                "id": 3,
                "kind": "Video",
                "pos": [300.0, 0.0],
                "size": [420.0, 240.0],
                "title": "办公室接电话",
                "prompt": "林岚坐在办公桌前",
                "roll": { "selected": null, "clips": [] },
                "shot": {
                    "video_mode": "reference",
                    "seconds": 4,
                    "generate_audio": false,
                    "count": 1
                }
            }
        },
        "links": []
    });
    let flat_board =
        paida_core::canvas::Board::from_json(&serde_json::to_vec(&flat).unwrap()).unwrap();
    let card = flat_board.get(2).unwrap().asset_card.as_deref().unwrap();
    assert_eq!(card.subject_key, "char-linlan");
    assert_eq!(card.voice_label, None);
    assert_eq!(card.voice_default_delivery, None);
    assert_eq!(card.voice_tts_preset, None);
    let vid_node = flat_board.get(3).unwrap();
    assert!(vid_node.dialogue.is_none());
    assert_eq!(vid_node.shot.as_deref().unwrap().performance_mode, None);
    assert_eq!(vid_node.shot.as_deref().unwrap().lip_sync_window, None);

    // 2. Multi-canvas v1 and v2 12.11 project JSON round-trip & zero serialization of unset 12.12 fields.
    for format in ["paida.canvases.v1", "paida.canvases.v2"] {
        let doc = serde_json::json!({
            "canvas_format": format,
            "project_kind": "drama",
            "next": 10,
            "active_canvas": 0,
            "canvases": [
                {
                    "id": 0,
                    "name": "主画布",
                    "view": { "offset": [0.0, 0.0], "zoom": 1.0 },
                    "nodes": flat["nodes"],
                    "links": []
                },
                {
                    "id": 1,
                    "name": "第 2 集",
                    "view": { "offset": [0.0, 0.0], "zoom": 1.0 },
                    "nodes": {},
                    "links": []
                }
            ]
        });
        let board =
            paida_core::canvas::Board::from_json(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let raw = serde_json::to_string_pretty(&board).unwrap();
        for forbidden in [
            "\"dialogue\"",
            "\"voice_label\"",
            "\"voice_default_delivery\"",
            "\"voice_tts_preset\"",
            "\"performance_mode\"",
            "\"lip_sync_window\"",
            "\"dialogue_mix\"",
            "\"audio_mode\"",
        ] {
            assert!(
                !raw.contains(forbidden),
                "unset 12.12 field {forbidden} should not serialize in {format}:\n{raw}"
            );
        }
    }
}

#[test]
fn asset_card_voice_fields_validate_inherit_and_list_across_canvases() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let voice_lin = add_audio_node(&mut s, "林岚试音", 1200, 440.0);
    let char_lin = add_image_node(
        &mut s,
        "林岚",
        AssetRole::Character,
        "linlan.png",
        [180, 120, 100, 255],
    );
    let scene_office = add_image_node(
        &mut s,
        "办公室",
        AssetRole::Scene,
        "office.png",
        [90, 110, 140, 255],
    );

    // Non-character card cannot carry any voice profile field.
    let bad_scene = AssetCard {
        subject_key: "scene-office".into(),
        voice_label: Some("错误声线".into()),
        ..Default::default()
    };
    assert!(
        s.update_node_full(
            scene_office,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(Some(bad_scene))
        )
        .is_err()
    );

    let card = AssetCard {
        subject_key: "char-linlan".into(),
        voice_node_id: Some(voice_lin),
        voice_label: Some("克制中音 · 略带疲惫".into()),
        voice_default_delivery: Some(DialogueDelivery::SpeakingOnCamera),
        voice_tts_preset: Some("warm_alto_cn".into()),
        ..Default::default()
    };
    s.update_node_full(
        char_lin,
        None,
        None,
        None,
        None,
        None,
        None,
        Some(Some(card)),
    )
    .unwrap();

    // Variant on a second canvas inherits all 4 voice fields automatically.
    let ep2 = s.create_canvas("第 2 集").unwrap();
    s.switch_canvas(ep2).unwrap();
    let variant_id = s
        .asset_variant_create(VariantCreate {
            base_node_id: char_lin,
            variant_label: "第 2 集 · 雨衣".into(),
            title: Some("林岚 · 雨衣".into()),
            locked_traits: None,
            variable_traits: Some(vec!["深色雨衣".into()]),
            voice_node_id: None,
            prompt: None,
            target_canvas_id: None,
            position: None,
        })
        .unwrap();
    let vcard = s.node(variant_id).unwrap().asset_card.as_deref().unwrap();
    assert_eq!(vcard.voice_node_id, Some(voice_lin));
    assert_eq!(vcard.voice_label.as_deref(), Some("克制中音 · 略带疲惫"));
    assert_eq!(
        vcard.voice_default_delivery,
        Some(DialogueDelivery::SpeakingOnCamera)
    );
    assert_eq!(vcard.voice_tts_preset.as_deref(), Some("warm_alto_cn"));

    // voice_cast_list returns both canvases and leaks zero host paths/secrets.
    let list = s.voice_cast_list();
    assert_eq!(list.total_cast, 2);
    assert_eq!(list.total_audios, 1);
    assert!(list.cast.iter().all(|c| c.voice_health == "live" && c.voice_available));
    let json = serde_json::to_string(&list).unwrap();
    assert!(!json.contains(&tmp.0.to_string_lossy().to_string()));
    assert!(!json.contains("episodes/ep01/assets"));
}

#[test]
fn dialogue_track_update_a5_mismatch_reassign_undo_and_cross_canvas_copy() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let v_lin = add_audio_node(&mut s, "林岚声线", 1200, 440.0);
    let v_xu = add_audio_node(&mut s, "许川声线", 1200, 260.0);
    let c_lin = add_image_node(&mut s, "林岚", AssetRole::Character, "c1.png", [200, 120, 90, 255]);
    let c_xu = add_image_node(&mut s, "许川", AssetRole::Character, "c2.png", [90, 120, 200, 255]);
    for (cid, key, vid, def_deliv) in [
        (c_lin, "char-linlan", v_lin, DialogueDelivery::SpeakingOnCamera),
        (c_xu, "char-xuchuan", v_xu, DialogueDelivery::PhoneLine),
    ] {
        let card = AssetCard {
            subject_key: key.into(),
            voice_node_id: Some(vid),
            voice_default_delivery: Some(def_deliv),
            ..Default::default()
        };
        s.update_node_full(cid, None, None, None, None, None, None, Some(Some(card)))
            .unwrap();
    }

    let shot = s.create(Kind::Video, [300., 0.], "办公室接电话", "镜头").unwrap();
    // Deliberate A5 speaker mismatch: on-camera is 林岚, but SpeakingOnCamera line assigned to 许川.
    let res = s
        .dialogue_track_update(DialogueTrackUpdate {
            node_id: shot,
            on_camera_node_ids: Some(vec![c_lin]),
            lines: Some(vec![DialogueLineInput {
                line_id: None,
                speaker_node_id: Some(c_xu),
                speaker_label: None,
                delivery: DialogueDelivery::SpeakingOnCamera,
                text: "包裹先放前台，别挂电话。".into(),
                start_ms: 400,
                end_ms: 1600,
                audio_node_id: None, // inherits v_xu automatically
                source_start_ms: Some(100),
                source_end_ms: Some(900),
                gain_deci_db: 0,
                muted: false,
            }]),
            ..Default::default()
        })
        .unwrap();
    let track = res.dialogue.as_ref().unwrap();
    assert_eq!(track.lines.len(), 1);
    let line_id = track.lines[0].line_id;
    assert_eq!(track.lines[0].audio_node_id, Some(v_xu));
    assert!(
        res.warnings.iter().any(|w| w.contains("疑似错配")),
        "expected A5 speaker mismatch warning, got {:?}",
        res.warnings
    );

    // Manual speaker reassignment fixes mismatch, inherits 林岚's voice, resets source trim.
    let fixed = s
        .dialogue_track_update(DialogueTrackUpdate {
            node_id: shot,
            reassign_speaker: Some(SpeakerReassign {
                line_id,
                speaker_node_id: Some(c_lin),
                speaker_label: None,
                clear_speaker: false,
                inherit_speaker_voice: true,
            }),
            ..Default::default()
        })
        .unwrap();
    let fixed_line = &fixed.dialogue.as_ref().unwrap().lines[0];
    assert_eq!(fixed_line.speaker_node_id, Some(c_lin));
    assert_eq!(fixed_line.audio_node_id, Some(v_lin));
    assert_eq!(fixed_line.source_start_ms, None);
    assert_eq!(fixed_line.source_end_ms, None);
    assert!(fixed.warnings.is_empty(), "warnings should clear: {:?}", fixed.warnings);

    // Single-step undo reverts reassignment; redo re-applies it.
    assert!(s.undo());
    assert_eq!(
        s.node(shot).unwrap().dialogue.as_deref().unwrap().lines[0].speaker_node_id,
        Some(c_xu)
    );
    assert!(s.redo());
    assert_eq!(
        s.node(shot).unwrap().dialogue.as_deref().unwrap().lines[0].speaker_node_id,
        Some(c_lin)
    );

    // Copy only the shot to Canvas 2: project-wide speaker & voice IDs stay shared (no forced duplication).
    let origin_canvas = s.board.active_canvas_id();
    let ep2 = s.create_canvas("第 2 集").unwrap();
    s.switch_canvas(origin_canvas).unwrap();
    let copy = s.copy_to_canvas(&[shot], ep2, false, None).unwrap();
    let copied_shot = copy.node_map[&shot];
    s.switch_canvas(ep2).unwrap();
    let copied_track = s.node(copied_shot).unwrap().dialogue.as_deref().unwrap();
    assert_eq!(copied_track.on_camera_node_ids, vec![c_lin]);
    assert_eq!(copied_track.lines[0].speaker_node_id, Some(c_lin));
    assert_eq!(copied_track.lines[0].audio_node_id, Some(v_lin));

    // Same-canvas clone with speaker + audio included remaps IDs cleanly.
    s.switch_canvas(origin_canvas).unwrap();
    let cloned = s
        .clone_nodes(&[c_lin, v_lin, shot], Some([80., 80.]), None, false)
        .unwrap();
    let cloned_shot = cloned
        .node_ids
        .iter()
        .copied()
        .find(|&id| s.node(id).unwrap().kind == Kind::Video)
        .unwrap();
    let cloned_char = cloned
        .node_ids
        .iter()
        .copied()
        .find(|&id| s.node(id).unwrap().kind == Kind::Image)
        .unwrap();
    let cloned_audio = cloned
        .node_ids
        .iter()
        .copied()
        .find(|&id| s.node(id).unwrap().kind == Kind::Audio)
        .unwrap();
    let ctrack = s.node(cloned_shot).unwrap().dialogue.as_deref().unwrap();
    assert_eq!(ctrack.on_camera_node_ids, vec![cloned_char]);
    assert_eq!(ctrack.lines[0].speaker_node_id, Some(cloned_char));
    assert_eq!(ctrack.lines[0].audio_node_id, Some(cloned_audio));
}

#[test]
fn adr0016_compile_rules_tela_wire_and_v3_fingerprint() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    s.services = tela_catalogue(None);

    let v_lin = add_audio_node(&mut s, "林岚台词", 1500, 440.0);
    let v_xu = add_audio_node(&mut s, "许川电话", 1500, 260.0);
    let c_lin = add_image_node(&mut s, "林岚", AssetRole::Character, "p_lin.png", [210, 130, 90, 255]);
    let c_xu = add_image_node(&mut s, "许川", AssetRole::Character, "p_xu.png", [90, 140, 210, 255]);
    s.update_node_full(
        c_lin,
        None,
        None,
        None,
        None,
        None,
        None,
        Some(Some(AssetCard {
            subject_key: "char-linlan".into(),
            voice_node_id: Some(v_lin),
            ..Default::default()
        })),
    )
    .unwrap();
    s.update_node_full(
        c_xu,
        None,
        None,
        None,
        None,
        None,
        None,
        Some(Some(AssetCard {
            subject_key: "char-xuchuan".into(),
            voice_node_id: Some(v_xu),
            ..Default::default()
        })),
    )
    .unwrap();

    // Pack containing BOTH characters to test off-screen leakage warning in SilentListen.
    let pack_both = s
        .continuity_pack_create(ContinuityPackCreate {
            name: "双人锁定包".into(),
            character_node_ids: vec![c_lin, c_xu],
            ..Default::default()
        })
        .unwrap();

    let prompt = "林岚手握听筒专注倾听，眼神微紧";
    let shot = s
        .create(Kind::Video, [400., 0.], "办公室接听", prompt)
        .unwrap();
    s.link(v_lin, shot, true).unwrap();

    // Configure dialogue track: on-camera is 林岚, line 1 is 林岚 speaking, line 2 is 许川 on phone.
    let track_res = s
        .dialogue_track_update(DialogueTrackUpdate {
            node_id: shot,
            on_camera_node_ids: Some(vec![c_lin]),
            lines: Some(vec![
                DialogueLineInput {
                    line_id: None,
                    speaker_node_id: Some(c_lin),
                    speaker_label: None,
                    delivery: DialogueDelivery::SpeakingOnCamera,
                    text: "签收单在我桌上。".into(),
                    start_ms: 400,
                    end_ms: 1800,
                    audio_node_id: Some(v_lin),
                    source_start_ms: None,
                    source_end_ms: None,
                    gain_deci_db: 0,
                    muted: false,
                },
                DialogueLineInput {
                    line_id: None,
                    speaker_node_id: Some(c_xu),
                    speaker_label: None,
                    delivery: DialogueDelivery::PhoneLine,
                    text: "千万别把原件交出去。".into(),
                    start_ms: 2000,
                    end_ms: 3600,
                    audio_node_id: Some(v_xu),
                    source_start_ms: None,
                    source_end_ms: None,
                    gain_deci_db: 0,
                    muted: false,
                },
            ]),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(track_res.dialogue.as_ref().unwrap().lines.len(), 2);

    // 1. LipSync mode: NO "silent visual acting", uses CLEAN_SPOKEN_DIRECTIVE & Tela forced!
    let lip_opts = Options {
        service_id: Some("tela-local".into()),
        model: Some("h3-v3".into()),
        video_mode: Some(VideoMode::Reference),
        seconds: Some(4),
        generate_audio: Some(true),
        no_onscreen_text: Some(true),
        continuity_pack_id: Some(pack_both.id),
        audio_reference_ids: vec![v_lin],
        performance_mode: Some(PerformanceMode::LipSync),
        ..Default::default()
    };

    let est_lip = s
        .generation_plan(shot, Kind::Video, prompt, lip_opts.clone())
        .unwrap();
    assert!(!est_lip.wire_prompt.contains("silent visual acting"));
    assert!(est_lip.wire_prompt.contains("natural spoken performance"));
    assert!(est_lip.wire_prompt.contains("<Audio 1>"));
    assert_eq!(est_lip.performance_mode, Some(PerformanceMode::LipSync));
    let wf_lip = est_lip.workflow.as_ref().unwrap();
    assert_eq!(wf_lip.performance_mode, Some(PerformanceMode::LipSync));
    assert_eq!(wf_lip.generate_audio, Some(true));
    assert_eq!(wf_lip.reference_audio_use, Some(ReferenceAudioUse::Soundtrack));

    // 2. LipSync with window -> lip_sync_window preserved on WorkflowPlan & distinct fingerprint!
    let mut lip_win_opts = lip_opts.clone();
    lip_win_opts.lip_sync_window = Some(LipSyncWindow {
        start_ms: 400,
        end_ms: 1800,
    });
    let est_win = s
        .generation_plan(shot, Kind::Video, prompt, lip_win_opts)
        .unwrap();
    let wf_win = est_win.workflow.as_ref().unwrap();
    assert_eq!(wf_win.performance_mode, Some(PerformanceMode::LipSync));
    assert_eq!(wf_win.reference_audio_use, Some(ReferenceAudioUse::Soundtrack));
    assert_eq!(
        wf_win.lip_sync_window,
        Some(LipSyncWindow {
            start_ms: 400,
            end_ms: 1800,
        })
    );
    assert_ne!(est_lip.input_fingerprint, est_win.input_fingerprint);

    // 3. VoiceGuide -> NO "silent visual acting", ReferenceAudioUse::Guide.
    let mut vg_opts = lip_opts.clone();
    vg_opts.performance_mode = Some(PerformanceMode::VoiceGuide);
    let est_vg = s
        .generation_plan(shot, Kind::Video, prompt, vg_opts)
        .unwrap();
    assert!(!est_vg.wire_prompt.contains("silent visual acting"));
    let wf_vg = est_vg.workflow.as_ref().unwrap();
    assert_eq!(wf_vg.performance_mode, Some(PerformanceMode::VoiceGuide));
    assert_eq!(wf_vg.generate_audio, Some(true));
    assert_eq!(wf_vg.reference_audio_use, Some(ReferenceAudioUse::Guide));
    assert_ne!(est_lip.input_fingerprint, est_vg.input_fingerprint);

    // 4. SilentListen rejects audio_reference_ids or generate_audio=true.
    let mut bad_sl = lip_opts.clone();
    bad_sl.performance_mode = Some(PerformanceMode::SilentListen);
    assert!(s.generation_plan(shot, Kind::Video, prompt, bad_sl).is_err());

    let bad_sl2 = Options {
        service_id: Some("tela-local".into()),
        model: Some("h3-v3".into()),
        video_mode: Some(VideoMode::Reference),
        seconds: Some(4),
        continuity_pack_id: Some(pack_both.id),
        audio_reference_ids: vec![],
        generate_audio: Some(true),
        performance_mode: Some(PerformanceMode::SilentListen),
        ..Default::default()
    };
    assert!(s.generation_plan(shot, Kind::Video, prompt, bad_sl2).is_err());

    // 5. Valid SilentListen (CFG off): closed-mouth positive + anti-mouth negative,
    //    NEVER injects off-screen phone line text, warns on off-screen speaker in pack AND CFG off.
    let sl_opts = Options {
        service_id: Some("tela-local".into()),
        model: Some("h3-v3".into()),
        video_mode: Some(VideoMode::Reference),
        seconds: Some(4),
        continuity_pack_id: Some(pack_both.id),
        audio_reference_ids: vec![],
        generate_audio: Some(false),
        no_onscreen_text: Some(true),
        performance_mode: Some(PerformanceMode::SilentListen),
        ..Default::default()
    };

    let est_sl = s
        .generation_plan(shot, Kind::Video, prompt, sl_opts.clone())
        .unwrap();
    assert!(est_sl.wire_prompt.contains("lips naturally closed"));
    assert!(
        !est_sl.wire_prompt.contains("千万别把原件交出去"),
        "off-screen dialogue text must never leak into SilentListen positive prompt"
    );
    assert!(
        est_sl
            .wire_negative_prompt
            .as_deref()
            .is_some_and(|n| n.contains("talking") && n.contains("lip movement"))
    );
    let wf_sl = est_sl.workflow.as_ref().unwrap();
    assert_eq!(wf_sl.performance_mode, Some(PerformanceMode::SilentListen));
    assert_eq!(wf_sl.generate_audio, Some(false));
    assert_eq!(wf_sl.reference_audio_use, None);
    assert!(est_sl.warnings.iter().any(|w| w.contains("CFG")));
    assert!(
        est_sl.warnings.iter().any(|w| w.contains("画外/电话角色")),
        "expected off-screen speaker in pack warning, got {:?}",
        est_sl.warnings
    );

    // Enabling CFG clears the CFG warning while keeping the closed-mouth negative active.
    s.services = tela_catalogue(Some(2.0));
    let est_sl_cfg = s
        .generation_plan(shot, Kind::Video, prompt, sl_opts)
        .unwrap();
    assert!(!est_sl_cfg.warnings.iter().any(|w| w.contains("CFG")));
    assert!(est_sl_cfg.cfg_active);

    // 6. Anchored ReferenceToVideo (<Picture K+1> for first_frame) + off-screen anchor leakage +
    //    SilentListen with generate_audio=None still warns on quoted dialogue.
    let anchor_scene =
        add_image_node(&mut s, "办公室背景", AssetRole::Scene, "bg_anchor.png", [70, 90, 110, 255]);
    let pack_scene = s
        .continuity_pack_create(ContinuityPackCreate {
            name: "纯场景锁定包".into(),
            scene_node_id: Some(anchor_scene),
            ..Default::default()
        })
        .unwrap();
    s.link(c_lin, shot, true).unwrap();
    s.link(c_xu, shot, true).unwrap();

    // (a) On-camera speaker c_lin placed as first_frame -> resolves to <Picture 2> (K=1 pack scene + 1).
    let est_anchor_lip = s
        .generation_plan(
            shot,
            Kind::Video,
            prompt,
            Options {
                service_id: Some("tela-local".into()),
                model: Some("h3-v3".into()),
                video_mode: Some(VideoMode::Reference),
                seconds: Some(4),
                continuity_pack_id: Some(pack_scene.id),
                first_frame_id: Some(c_lin),
                audio_reference_ids: vec![v_lin],
                generate_audio: Some(true),
                performance_mode: Some(PerformanceMode::LipSync),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        est_anchor_lip.wire_prompt.contains("<Picture 2>"),
        "on-camera speaker in first_frame must resolve to <Picture K+1>: {}",
        est_anchor_lip.wire_prompt
    );

    // (b) Off-screen phone speaker c_xu mistakenly placed as last_frame_id -> triggers A5 leakage warning,
    //     and SilentListen with generate_audio=None + quoted dialogue triggers quote warning.
    let est_anchor_sl = s
        .generation_plan(
            shot,
            Kind::Video,
            "林岚握着听筒，对方在电话里说“签收单别交出去”",
            Options {
                service_id: Some("tela-local".into()),
                model: Some("h3-v3".into()),
                video_mode: Some(VideoMode::Reference),
                seconds: Some(4),
                continuity_pack_id: Some(pack_scene.id),
                first_frame_id: Some(c_lin),
                last_frame_id: Some(c_xu),
                audio_reference_ids: vec![],
                generate_audio: None,
                no_onscreen_text: Some(true),
                performance_mode: Some(PerformanceMode::SilentListen),
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        est_anchor_sl.wire_prompt.contains("出镜静听主体：<Picture 2>"),
        "on-camera listener in first_frame must resolve to <Picture 2>: {}",
        est_anchor_sl.wire_prompt
    );
    assert!(
        est_anchor_sl.warnings.iter().any(|w| w.contains("画外/电话角色")),
        "off-screen speaker in last_frame_id must trigger leakage warning: {:?}",
        est_anchor_sl.warnings
    );
    assert!(
        est_anchor_sl.warnings.iter().any(|w| w.contains("引号对白")),
        "SilentListen with generate_audio=None must warn on quoted dialogue: {:?}",
        est_anchor_sl.warnings
    );

    // 7. ADR 0016 §2: Some(PerformanceMode::Auto) must be omitted from serialized JSON across all core structs.
    let auto_shot = paida_core::render::ShotSettings {
        performance_mode: Some(PerformanceMode::Auto),
        ..Default::default()
    };
    let auto_params = paida_core::render::ShotParameters {
        performance_mode: Some(PerformanceMode::Auto),
        ..Default::default()
    };
    let auto_req = paida_core::render::CreationRequest {
        capability: paida_core::generation::Capability::ReferenceToVideo,
        prompt: "办公室镜头".into(),
        model: None,
        aspect_ratio: None,
        resolution: None,
        generate_audio: None,
        size: None,
        seconds: Some(4),
        seed: None,
        negative_prompt: None,
        anchor_strength: None,
        motion_guidance: None,
        performance_mode: Some(PerformanceMode::Auto),
        lip_sync_window: None,
    };
    let auto_trace = paida_core::continuity::ContinuityTrace {
        performance_mode: Some(PerformanceMode::Auto),
        ..Default::default()
    };
    assert!(auto_trace.is_empty());
    for (name, serialized) in [
        ("ShotSettings", serde_json::to_string(&auto_shot).unwrap()),
        ("ShotParameters", serde_json::to_string(&auto_params).unwrap()),
        ("CreationRequest", serde_json::to_string(&auto_req).unwrap()),
        ("ContinuityTrace", serde_json::to_string(&auto_trace).unwrap()),
    ] {
        assert!(
            !serialized.contains("performance_mode"),
            "{name} must omit Some(PerformanceMode::Auto), got {serialized}"
        );
    }
}
