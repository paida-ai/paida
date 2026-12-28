//! Studio 12.12 desktop UI integration tests (ADR 0016 / A5):
//! 1. Activated «台词调整» modal: on-camera cast, A5 mismatch warning & 1-click fix,
//!    speaker reassignment with voice inheritance, line audition, save + single-step undo.
//! 2. Asset library «声线» tab (including 288px narrow drawer) + AssetCard voice deepening.
//! 3. Shot parameters «对白与口型表演» CreationSpec + audio-count gating & transparent wire preview.
//! 4. `audio_player` desktop bridge range + telephony filter auditioning.
//! 5. Tela `Tab::Refs` dialogue auto-mapping note & light/dark dual-theme narrow-window checks.
use super::*;
use paida_core::{
    audio::{AudioAsset, AudioCapability, DEFAULT_PEAK_BINS},
    continuity::AssetCard,
    dialogue::{DialogueDelivery, DialogueLineInput, DialogueTrackUpdate},
    render::VideoMode,
};
use paida_generation::{
    Catalogue, Driver, LipSyncWindow, ModelEntry, ModelModality, PerformanceMode, Profile, Settings,
};
use paida_service::{AudioPlayer, AudioPlayerAction};
use std::io::Write;

const TINY_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 8, 215, 99, 248, 207, 192, 0, 0, 3, 1, 1,
    0, 24, 221, 141, 176, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn make_pcm_wav(sample_rate: u32, frames: usize) -> Vec<u8> {
    let data_bytes = (frames * 2) as u32;
    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..frames {
        let s = ((i as f32 * 0.08).sin() * 14_000.) as i16;
        buf.extend_from_slice(&s.to_le_bytes());
    }
    buf
}

fn attach_png(ui: &mut Ui, id: Id, name: &str) {
    let rel = PathBuf::from("media").join(name);
    let abs = ui.state.session.root.join(&rel);
    fs::create_dir_all(abs.parent().unwrap()).unwrap();
    fs::write(&abs, TINY_PNG).unwrap();
    let mut node = ui.state.board.get(id).unwrap().clone();
    node.image = Some(rel);
    ui.state.session.board.put(node);
    ui.state.after_edit();
    frame(ui);
}

fn add_audio(ui: &mut Ui, title: &str, file_name: &str, duration_ms: u64) -> Id {
    let rel = PathBuf::from(paida_core::project::MEDIA).join(file_name);
    let abs = ui.state.session.root.join(&rel);
    fs::create_dir_all(abs.parent().unwrap()).unwrap();
    let frames = (44_100 * duration_ms / 1000) as usize;
    fs::File::create(&abs)
        .unwrap()
        .write_all(&make_pcm_wav(44_100, frames))
        .unwrap();
    let mut asset = AudioAsset::new(
        paida_core::project::uid(),
        rel,
        duration_ms,
        vec![128; DEFAULT_PEAK_BINS],
    );
    asset.sample_rate = Some(44_100);
    asset.channels = Some(1);
    asset.capability = Some(AudioCapability::Speech);
    let id = ui
        .state
        .session
        .create(Kind::Audio, [90., 460.], title, "")
        .unwrap();
    ui.state.session.board.nodes.get_mut(&id).unwrap().audio = Some(asset);
    ui.state.after_edit();
    frame(ui);
    id
}

fn tela_h3_provider(ui: &mut Ui, cfg: Option<f32>) {
    let mut p = Profile::new(Driver::Tela, "tela-local".into());
    p.name = "Tela H3 本地".into();
    p.base_url = "http://127.0.0.1:18080".into();
    let mut entry = ModelEntry::new("h3".into(), ModelModality::Video);
    entry.label = "Singularity H3".into();
    entry.enable_tela_h3();
    if let Some(t) = entry.tela.as_mut() {
        t.cfg = cfg;
        t.default_negative_prompt = "watermark, subtitles".into();
    }
    p.models.push(entry);
    p.sync_capabilities_from_models();
    let defaults = p.capabilities.iter().map(|&c| (c, p.id.clone())).collect();
    ui.state.session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults,
    })
    .unwrap();
    frame(ui);
}

fn replace_text(ui: &mut Ui, key: &str, value: &str) {
    click(ui, key);
    ui.key(KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods {
            cmd: cfg!(target_os = "macos"),
            ctrl: !cfg!(target_os = "macos"),
            ..Default::default()
        },
    });
    ui.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::default(),
    });
    if !value.is_empty() {
        ui.ime(Ime::Commit(value.into()));
    }
    frame(ui);
}

fn reveal_click(ui: &mut Ui, scroll_key: &str, key: &str) {
    for _ in 0..24 {
        let [sx, sy, sw, sh] = rect(ui, scroll_key);
        if let Some((r, _)) = ui.presented(key)
            && r[1] >= sy - 0.5
            && r[1] + r[3] <= sy + sh + 0.5
        {
            click(ui, key);
            return;
        }
        ui.wheel(sx + sw * 0.5, sy + sh * 0.5, -100.);
        frame(ui);
    }
    click(ui, key);
}

fn all_text(ui: &Ui) -> String {
    ui.elements()
        .iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text.as_deref())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn dialogue_modal_a5_mismatch_fix_audition_save_and_single_step_undo() {
    for (size, dark) in [((1370., 932.), true), ((840., 560.), false)] {
        let (_tmp, mut ui, video_id) = fixture(Kind::Video, None, size, dark, 480., 260.);
        ui.state.audio.engine.set_silent_output(true);
        let linlan_wav = add_audio(&mut ui, "林岚声线", "linlan-voice.wav", 2000);
        let xuchuan_wav = add_audio(&mut ui, "许川电话声线", "xuchuan-voice.wav", 2000);

        let linlan = ui
            .state
            .session
            .create_with_role(
                Kind::Image,
                [120., 140.],
                "林岚",
                "",
                Some(AssetRole::Character),
            )
            .unwrap();
        attach_png(&mut ui, linlan, "linlan.png");
        let xuchuan = ui
            .state
            .session
            .create_with_role(
                Kind::Image,
                [120., 360.],
                "许川",
                "",
                Some(AssetRole::Character),
            )
            .unwrap();

        let card_l = AssetCard {
            subject_key: "char-linlan".into(),
            voice_node_id: Some(linlan_wav),
            voice_label: Some("温软略低生活嗓".into()),
            voice_default_delivery: Some(DialogueDelivery::SpeakingOnCamera),
            ..Default::default()
        };
        let card_x = AssetCard {
            subject_key: "char-xuchuan".into(),
            voice_node_id: Some(xuchuan_wav),
            voice_label: Some("沉稳电话男声".into()),
            voice_default_delivery: Some(DialogueDelivery::PhoneLine),
            ..Default::default()
        };
        ui.state
            .session
            .update_node_full(linlan, None, None, None, None, None, None, Some(Some(card_l)))
            .unwrap();
        ui.state
            .session
            .update_node_full(
                xuchuan,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(Some(card_x)),
            )
            .unwrap();

        // Seed a mismatched track: on-camera is 林岚, line #0 wrongly assigned to 许川 as SpeakingOnCamera.
        ui.state
            .session
            .dialogue_track_update(DialogueTrackUpdate {
                node_id: video_id,
                on_camera_node_ids: Some(vec![linlan]),
                lines: Some(vec![
                    DialogueLineInput {
                        line_id: None,
                        speaker_node_id: Some(xuchuan),
                        speaker_label: Some("许川".into()),
                        delivery: DialogueDelivery::SpeakingOnCamera,
                        text: "我在办公室接电话".into(),
                        start_ms: 0,
                        end_ms: 1400,
                        audio_node_id: Some(xuchuan_wav),
                        source_start_ms: Some(100),
                        source_end_ms: Some(1200),
                        gain_deci_db: 0,
                        muted: false,
                    },
                    DialogueLineInput {
                        line_id: None,
                        speaker_node_id: Some(xuchuan),
                        speaker_label: Some("许川".into()),
                        delivery: DialogueDelivery::PhoneLine,
                        text: "雨夜站台风大早点回".into(),
                        start_ms: 1500,
                        end_ms: 2800,
                        audio_node_id: Some(xuchuan_wav),
                        source_start_ms: Some(0),
                        source_end_ms: Some(1000),
                        gain_deci_db: 0,
                        muted: false,
                    },
                ]),
                ..Default::default()
            })
            .unwrap();

        ui.state.session.selected = vec![video_id];
        ui.state.after_edit();
        frame(&mut ui);

        // Open activated «台词调整» modal from toolbar.
        click(&mut ui, "shot-lines");
        inside(&ui, "dialogue-editor", size);
        assert!(ui.find("dialogue-line-warn-0").is_some());
        assert!(ui.find("dialogue-line-fix-speaker-0").is_some());

        // 1-click A5 mismatch fix: reassign line 0 to on-camera 林岚 & inherit 林岚's voice.
        reveal_click(&mut ui, "dialogue-editor-scroll", "dialogue-line-fix-speaker-0");
        assert!(ui.find("dialogue-line-warn-0").is_none());

        // Audition phone line #1 with real range + telephony filter in silent mode.
        reveal_click(&mut ui, "dialogue-editor-scroll", "dialogue-line-play-1");
        assert!(ui.state.audio.engine.is_any_playing());
        assert_eq!(
            ui.state.audio.engine.active_range(),
            Some((Some(0), Some(1000), true))
        );

        // Save track -> closes modal and updates project in one undoable step.
        click(&mut ui, "dialogue-save");
        assert!(ui.find("dialogue-editor").is_none());
        let saved = ui
            .state
            .board
            .get(video_id)
            .unwrap()
            .dialogue
            .as_deref()
            .unwrap();
        assert_eq!(saved.lines[0].speaker_node_id, Some(linlan));
        assert_eq!(saved.lines[0].audio_node_id, Some(linlan_wav));
        assert_eq!(saved.lines[0].source_start_ms, None);
        assert_eq!(saved.lines[1].delivery, DialogueDelivery::PhoneLine);

        // Single-step undo restores previous speaker assignment.
        ui.state.undo();
        frame(&mut ui);
        let undone = ui
            .state
            .board
            .get(video_id)
            .unwrap()
            .dialogue
            .as_deref()
            .unwrap();
        assert_eq!(undone.lines[0].speaker_node_id, Some(xuchuan));
    }
}

#[test]
fn voice_cast_drawer_tab_and_asset_card_voice_fields_fit_narrow_drawer() {
    for (size, dark) in [((1370., 932.), false), ((840., 560.), true)] {
        let (_tmp, mut ui, char_id) =
            fixture(Kind::Image, Some(AssetRole::Character), size, dark, 420., 220.);
        ui.state.audio.engine.set_silent_output(true);
        attach_png(&mut ui, char_id, "linlan-ep1.png");
        let wav_id = add_audio(&mut ui, "林岚参考音", "linlan-ref.wav", 1800);

        // Create an off-screen/voice-only character card (no image attached).
        let caller_id = ui
            .state
            .session
            .create_with_role(
                Kind::Image,
                [120., 420.],
                "许川",
                "",
                Some(AssetRole::Character),
            )
            .unwrap();
        ui.state
            .session
            .update_node_full(
                caller_id,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(Some(AssetCard {
                    subject_key: "char-xuchuan".into(),
                    voice_node_id: Some(wav_id),
                    voice_label: Some("电话低沉声".into()),
                    voice_default_delivery: Some(DialogueDelivery::PhoneLine),
                    voice_tts_preset: Some("沉稳男声".into()),
                    ..Default::default()
                })),
            )
            .unwrap();

        ui.state.session.selected = vec![char_id];
        ui.state.after_edit();
        frame(&mut ui);

        // Open AssetCard editor and fill all 12.12 voice fields + audition.
        click(&mut ui, "shot-design");
        click(&mut ui, "shot-asset-card");
        inside(&ui, "asset-card-editor", size);
        reveal_click(&mut ui, "asset-card-scroll", &format!("asset-card-voice-{wav_id}"));
        reveal_click(&mut ui, "asset-card-scroll", "asset-card-voice-play");
        assert!(ui.state.audio.engine.is_any_playing());
        reveal_click(&mut ui, "asset-card-scroll", "asset-card-voice-play");
        assert!(!ui.state.audio.engine.is_any_playing());

        reveal_click(&mut ui, "asset-card-scroll", "asset-card-voice-label");
        replace_text(&mut ui, "asset-card-voice-label", "温软略低生活嗓");
        reveal_click(&mut ui, "asset-card-scroll", "asset-card-delivery-on_camera");
        reveal_click(&mut ui, "asset-card-scroll", "asset-card-voice-preset");
        replace_text(&mut ui, "asset-card-voice-preset", "暖声女中音");
        click(&mut ui, "asset-card-save");
        assert!(ui.find("asset-card-editor").is_none());

        let card = ui.state.board.get(char_id).unwrap().asset_card.as_deref().unwrap();
        assert_eq!(card.voice_node_id, Some(wav_id));
        assert_eq!(card.voice_label.as_deref(), Some("温软略低生活嗓"));
        assert_eq!(
            card.voice_default_delivery,
            Some(DialogueDelivery::SpeakingOnCamera)
        );
        assert_eq!(card.voice_tts_preset.as_deref(), Some("暖声女中音"));

        // Open Asset Library drawer and verify all 4 tabs do not overlap even at 288px width.
        click(&mut ui, "production-library");
        for i in 0..4 {
            inside(&ui, &format!("production-tab-{i}"), size);
        }
        for i in 0..3 {
            apart(
                &ui,
                &format!("production-tab-{i}"),
                &format!("production-tab-{}", i + 1),
            );
        }

        // Switch to «声线» tab and audition from project-wide Voice Cast table.
        click(&mut ui, "production-tab-3");
        inside(&ui, "production-voices-panel", size);
        assert!(ui.presented(&format!("voice-cast-row-{char_id}")).is_some());
        assert!(ui.presented(&format!("voice-cast-row-{caller_id}")).is_some());
        click(&mut ui, &format!("voice-cast-play-{caller_id}"));
        assert!(ui.state.audio.engine.is_any_playing());
        assert_eq!(
            ui.state.audio.engine.active_range(),
            Some((None, None, true))
        );
        click(&mut ui, "voice-cast-stop-all");
        assert!(!ui.state.audio.engine.is_any_playing());
    }
}

#[test]
fn shot_parameters_dialogue_gating_transparent_preview_and_audio_bridge() {
    let size = (1370., 932.);
    let (_tmp, mut ui, video_id) = fixture(Kind::Video, None, size, true, 480., 260.);
    ui.poll = Some(crate::studio::poll);
    ui.state.audio.engine.set_silent_output(true);
    tela_h3_provider(&mut ui, None);

    let pic_id = ui
        .state
        .session
        .create_with_role(
            Kind::Image,
            [120., 140.],
            "林岚办公室",
            "",
            Some(AssetRole::Character),
        )
        .unwrap();
    attach_png(&mut ui, pic_id, "office.png");
    let wav_id = add_audio(&mut ui, "林岚对白", "line1.wav", 2400);
    ui.state.session.link(pic_id, video_id, true).unwrap();
    ui.state.session.link(wav_id, video_id, true).unwrap();
    ui.state.session.selected = vec![video_id];
    ui.state.after_edit();
    ui.state.draft.prefs_mut(video_id).video_mode = VideoMode::Reference;
    ui.state.draft.prefs_mut(video_id).image_reference_ids = Some(vec![pic_id]);
    ui.state.draft.input = TextEdit::new("林岚在办公室接听电话，神色专注");
    ui.state.sync_text();
    frame(&mut ui);

    // 0 audios selected -> LipSync disabled, SilentListen enabled.
    click(&mut ui, "node-params-trigger");
    reveal_click(&mut ui, "shot-parameters-list", "shot-perf-lip_sync");
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().performance_mode,
        None
    );
    reveal_click(&mut ui, "shot-parameters-list", "shot-perf-silent_listen");
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().performance_mode,
        Some(PerformanceMode::SilentListen)
    );
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().generate_audio,
        Some(false)
    );
    close(&mut ui);

    // Transparent preview in «生成参数与费用» displays SilentListen Tela protocol + anti-mouth negative prompt.
    ui.state.open_generation_options(video_id);
    frame(&mut ui);
    click(&mut ui, "review-preview");
    let silent_preview = all_text(&ui);
    assert!(
        silent_preview.contains("闭嘴聆听 (Tela audio=none"),
        "{silent_preview}"
    );
    assert!(
        silent_preview.contains("talking, speaking, open mouth"),
        "{silent_preview}"
    );
    click(&mut ui, "review-preview-back");
    click(&mut ui, "back-canvas");

    // Bind 1 audio -> LipSync & local LipSyncWindow become enabled.
    ui.state.draft.prefs_mut(video_id).audio_reference_ids = vec![wav_id];
    ui.state.sync_text();
    frame(&mut ui);
    click(&mut ui, "node-params-trigger");
    reveal_click(&mut ui, "shot-parameters-list", "shot-perf-lip_sync");
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().performance_mode,
        Some(PerformanceMode::LipSync)
    );
    // With 1 audio bound, SilentListen is disabled and clicking it does not override LipSync.
    reveal_click(&mut ui, "shot-parameters-list", "shot-perf-silent_listen");
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().performance_mode,
        Some(PerformanceMode::LipSync)
    );
    reveal_click(&mut ui, "shot-parameters-list", "shot-lip-window-local");
    reveal_click(&mut ui, "shot-parameters-list", "shot-lip-window-start");
    replace_text(&mut ui, "shot-lip-window-start", "400");
    reveal_click(&mut ui, "shot-parameters-list", "shot-lip-window-end");
    replace_text(&mut ui, "shot-lip-window-end", "1800");
    reveal_click(&mut ui, "shot-parameters-list", "shot-lip-window-apply");
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().lip_sync_window,
        Some(LipSyncWindow {
            start_ms: 400,
            end_ms: 1800
        })
    );
    close(&mut ui);

    // Wait for local audio probe inside «生成参数与费用» and verify transparent forced window mapping.
    ui.state.open_generation_options(video_id);
    let start = std::time::Instant::now();
    while ui
        .state
        .gen_ui
        .review
        .as_ref()
        .is_some_and(|r| r.waiting())
    {
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(15));
        ui.invalidate();
        ui.frame(1. + start.elapsed().as_secs_f64());
    }
    frame(&mut ui);
    click(&mut ui, "review-preview");
    let lip_preview = all_text(&ui);
    assert!(
        lip_preview.contains("Tela audio=forced:400ms-1800ms"),
        "{lip_preview}"
    );
    click(&mut ui, "review-preview-back");
    click(&mut ui, "back-canvas");

    // Verify `audio_player` desktop bridge supports range slicing + phone_filter.
    let status = ui
        .state
        .external_audio_player(AudioPlayer {
            action: AudioPlayerAction::Play,
            node_id: Some(wav_id),
            asset_id: None,
            seconds: None,
            start_ms: Some(300),
            end_ms: Some(1200),
            phone_filter: true,
        })
        .unwrap();
    assert_eq!(status["mode"], "Playing");
    assert_eq!(status["start_ms"], 300);
    assert_eq!(status["end_ms"], 1200);
    assert_eq!(status["phone_filter"], true);
    let stopped = ui
        .state
        .external_audio_player(AudioPlayer {
            action: AudioPlayerAction::Stop,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(stopped["mode"], "Idle");
}

#[test]
fn tela_settings_refs_tab_displays_dialogue_auto_mapping_note() {
    let size = (1370., 932.);
    let (_tmp, mut ui, _id) = fixture(Kind::Video, None, size, false, 480., 260.);
    tela_h3_provider(&mut ui, Some(2.0));
    ui.state
        .open_media_model_settings(Some("tela-local".into()), Some("h3".into()));
    frame(&mut ui);
    click(&mut ui, "cfg-tela-tab-refs");
    assert!(ui.presented("cfg-tela-dialogue-note").is_some());
    assert!(all_text(&ui).contains("口型同步"));
}
