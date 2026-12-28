//! Real bundled FFmpeg tests for Studio 12.12:
//! - `dialogue_prepare_audio` source trimming, offset alignment & single-step undo
//! - `video_dialogue_mix` 48 kHz exact sample onset (`24,000 ± 48` at 500 ms),
//!   4th-order PSTN phone bandpass attenuation (> 15 dB at 100 Hz & 6000 Hz vs 1 kHz),
//!   and H.264 packet-by-packet SHA-256 lossless stream copy
//! - `video_retake(ReplaceWindowFromPatch)` outside H.264 lossless + outside 48 kHz PCM
//!   consistency + inside window replacement + `KeepOriginal` regression
//! - `video_retake_prepare(lip_sync: true)` aligned WAV creation & atomic undo
use super::*;
use paida_core::{
    audio::DialoguePrepareAudio,
    dialogue::{DialogueDelivery, DialogueLineInput, DialogueTrackUpdate},
    generation::PerformanceMode,
    media,
    render::VideoMode,
    retake_plan::PrepareRetake,
    video::{
        DIALOGUE_MIX_SAMPLE_RATE, DialogueMix, Retake, RetakeAudioMode, RetakeFit,
        probe_retake_source,
    },
};
use serde_json::Value;
use std::{path::Path, process::Command, sync::atomic::AtomicBool};

fn probe_video_packet_hashes(path: &Path) -> (String, Vec<String>) {
    let mut cmd = Command::new(media::binary("ffprobe"));
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_data_hash",
        "sha256",
        "-show_entries",
        "stream=extradata_hash:packet=data_hash",
        "-of",
        "json",
    ])
    .arg(path);
    let doc: Value = serde_json::from_slice(&run_cmd(cmd)).unwrap();
    let extra = doc["streams"][0]["extradata_hash"]
        .as_str()
        .unwrap()
        .to_owned();
    let hashes = doc["packets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["data_hash"].as_str().unwrap().to_owned())
        .collect();
    (extra, hashes)
}

fn probe_audio_packet_hashes(path: &Path) -> Vec<String> {
    let mut cmd = Command::new(media::binary("ffprobe"));
    cmd.args([
        "-v",
        "error",
        "-select_streams",
        "a:0",
        "-show_data_hash",
        "sha256",
        "-show_entries",
        "packet=data_hash",
        "-of",
        "json",
    ])
    .arg(path);
    let doc: Value = serde_json::from_slice(&run_cmd(cmd)).unwrap();
    doc["packets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["data_hash"].as_str().unwrap().to_owned())
        .collect()
}

/// Decodes the audio track of an MP4 or WAV into mono f64 samples at `sr` Hz.
fn decode_mono_f64(path: &Path, sr: u32) -> Vec<f64> {
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:a:0",
            "-ar",
            &sr.to_string(),
            "-ac",
            "1",
            "-c:a",
            "pcm_s16le",
            "-f",
            "s16le",
            "pipe:1",
        ]);
    let raw = run_cmd(cmd);
    raw.chunks_exact(2)
        .map(|c| f64::from(i16::from_le_bytes([c[0], c[1]])) / 32768.0)
        .collect()
}

/// Exact single-frequency DFT magnitude on a slice at sample rate `sr`.
fn dft_magnitude(samples: &[f64], sr: f64, freq_hz: f64) -> f64 {
    let n = samples.len() as f64;
    let w = 2.0 * std::f64::consts::PI * freq_hz / sr;
    let mut re = 0.0;
    let mut im = 0.0;
    for (i, &x) in samples.iter().enumerate() {
        let phase = w * i as f64;
        re += x * phase.cos();
        im -= x * phase.sin();
    }
    (re * re + im * im).sqrt() * 2.0 / n
}

fn rms(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|x| x * x).sum::<f64>() / samples.len() as f64).sqrt()
}

#[test]
fn dialogue_prepare_audio_trims_and_aligns_linked_wav_with_single_undo() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let src_audio = add_audio_node(&mut s, "林岚台词原声", 2000, 1000.0);
    let shot = s.create(Kind::Video, [300., 0.], "办公室台词", "").unwrap();
    s.dialogue_track_update(DialogueTrackUpdate {
        node_id: shot,
        lines: Some(vec![DialogueLineInput {
            line_id: None,
            speaker_node_id: None,
            speaker_label: Some("林岚".into()),
            delivery: DialogueDelivery::SpeakingOnCamera,
            text: "请先确认签收单号。".into(),
            start_ms: 400,
            end_ms: 1200,
            audio_node_id: Some(src_audio),
            source_start_ms: Some(100),
            source_end_ms: Some(900),
            gain_deci_db: 0,
            muted: false,
        }]),
        ..Default::default()
    })
    .unwrap();

    let count_before = s.board.nodes.len();
    let task = s
        .dialogue_prepare_audio(DialoguePrepareAudio {
            node_id: shot,
            line_ids: None,
            target_duration_ms: 1600,
            apply_phone_filter: true,
            title: Some("林岚对白对齐".into()),
        })
        .unwrap();
    let done = poll_task(&mut s, task);
    let aligned_id = done.node_id.unwrap();
    assert_eq!(s.board.nodes.len(), count_before + 1);
    assert!(s.linked_audio(shot).contains(&aligned_id));

    let asset = s.node(aligned_id).unwrap().audio.as_ref().unwrap();
    assert_eq!(asset.sample_rate, Some(44_100));
    assert!((asset.duration_ms as i64 - 1600).abs() <= 5);
    let samples = decode_mono_f64(&s.root.join(&asset.file), 44_100);
    // [0..350ms] must be silent, [450..1150ms] must carry 1 kHz tone, [1250..1550ms] silent.
    let pre = rms(&samples[..15_000]);
    let active = rms(&samples[20_000..50_000]);
    let post = rms(&samples[56_000..samples.len().min(68_000)]);
    assert!(pre < 1e-4, "pre-onset should be silent, got rms={pre}");
    assert!(active > 0.20, "active window should be audible, got rms={active}");
    assert!(post < 1e-4, "post-line tail should be silent, got rms={post}");

    // Single undo removes both node and incoming wire.
    assert!(s.undo());
    assert_eq!(s.board.nodes.len(), count_before);
    assert!(!s.linked_audio(shot).contains(&aligned_id));
    assert!(s.redo());
    assert!(s.linked_audio(shot).contains(&aligned_id));
}

#[test]
fn video_dialogue_mix_exact_48khz_onset_and_lossless_h264_packets() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let mp4 = synth_mp4(&tmp.0, "silent_base.mp4", 24, 48, "0x335577", None);
    let (shot, orig_take) = upload_video_node(&mut s, "办公室静音画面", mp4);
    let line_audio = add_audio_node(&mut s, "林岚发声", 600, 1000.0);
    s.dialogue_track_update(DialogueTrackUpdate {
        node_id: shot,
        lines: Some(vec![DialogueLineInput {
            line_id: None,
            speaker_node_id: None,
            speaker_label: Some("林岚".into()),
            delivery: DialogueDelivery::SpeakingOnCamera,
            text: "签收单放桌上。".into(),
            start_ms: 500,
            end_ms: 1100,
            audio_node_id: Some(line_audio),
            source_start_ms: None,
            source_end_ms: None,
            gain_deci_db: 0,
            muted: false,
        }]),
        ..Default::default()
    })
    .unwrap();

    let task = s
        .video_dialogue_mix(DialogueMix {
            node_id: shot,
            take_id: orig_take,
            line_ids: None,
            include_original_audio: false,
            original_gain_deci_db: 0,
            ambience_node_id: None,
            ambience_gain_deci_db: None,
            phone_filter_enabled: true,
        })
        .unwrap();
    let done = poll_task(&mut s, task);
    let mix_take = done.take_id.unwrap();

    // Non-destructive: main take unchanged, new candidate carries valid DialogueMixRecord.
    let node = s.node(shot).unwrap();
    assert_eq!(node.roll.main().unwrap().id, orig_take);
    let orig_clip = node.roll.clip(orig_take).unwrap();
    let mix_clip = node.roll.clip(mix_take).unwrap();
    assert!(mix_clip.is_local_dialogue_mix());
    let rec = mix_clip.dialogue_mix.as_deref().unwrap();
    assert!(rec.copied_video, "eligible CFR H.264 clip must stream-copy video");
    assert_eq!(rec.sample_rate, DIALOGUE_MIX_SAMPLE_RATE);
    assert_eq!(rec.frames, 48);
    assert_eq!(rec.fps, 24);
    assert_eq!(rec.lines.len(), 1);
    assert_eq!(rec.lines[0].start_sample, 24_000);
    assert!(!rec.lines[0].phone_filtered);

    // Proof 1: 100% lossless H.264 extradata + all 48 packets SHA-256 identical.
    let orig_pkts = probe_video_packet_hashes(&s.root.join(&orig_clip.file));
    let mix_pkts = probe_video_packet_hashes(&s.root.join(&mix_clip.file));
    assert_eq!(orig_pkts.0, mix_pkts.0, "H.264 extradata_hash mismatch");
    assert_eq!(orig_pkts.1.len(), 48);
    assert_eq!(orig_pkts.1, mix_pkts.1, "H.264 packet hashes must match 100%");

    // Proof 2: Exact 48 kHz sample onset within 24,000 ± 48 samples (<= 1.0 ms).
    let pcm = decode_mono_f64(&s.root.join(&mix_clip.file), 48_000);
    assert!(pcm.len() >= 94_000, "decoded 48 kHz length too short: {}", pcm.len());
    let pre_peak = pcm[..23_000]
        .iter()
        .map(|x| x.abs())
        .fold(0.0f64, f64::max);
    assert!(pre_peak < 0.01, "audio leaked before 500ms onset: peak={pre_peak}");
    let onset = pcm
        .iter()
        .position(|x| x.abs() >= 0.03)
        .expect("no onset detected");
    let delta = (onset as i64 - 24_000).abs();
    assert!(
        delta <= 48,
        "48 kHz onset at sample {onset}, expected 24000 ± 48 (delta={delta})"
    );
    let active_mag = dft_magnitude(&pcm[25_000..50_000], 48_000.0, 1000.0);
    assert!(active_mag > 0.2, "1000 Hz tone missing in active window: {active_mag}");

    // Single undo removes mixed candidate.
    assert!(s.undo());
    assert!(s.node(shot).unwrap().roll.clip(mix_take).is_none());
    assert!(s.redo());
    assert!(s.node(shot).unwrap().roll.clip(mix_take).is_some());
}

#[test]
fn video_dialogue_mix_phone_line_bandpass_attenuates_100hz_and_6000hz_over_15db() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let mp4 = synth_mp4(&tmp.0, "phone_scene.mp4", 24, 48, "0x224433", None);
    let (shot, orig_take) = upload_video_node(&mut s, "电话特写", mp4);

    // Equal-amplitude composite sine: 100 Hz (sub-band) + 1000 Hz (passband) + 6000 Hz (super-band).
    let composite = synth_wav_44k(1500, &[(100.0, 0.25), (1000.0, 0.25), (6000.0, 0.25)]);
    let phone_audio = add_audio_bytes(&mut s, "三频测试音", &composite);

    s.dialogue_track_update(DialogueTrackUpdate {
        node_id: shot,
        lines: Some(vec![DialogueLineInput {
            line_id: None,
            speaker_node_id: None,
            speaker_label: Some("许川".into()),
            delivery: DialogueDelivery::PhoneLine,
            text: "先别把签收单交出去。".into(),
            start_ms: 200,
            end_ms: 1500,
            audio_node_id: Some(phone_audio),
            source_start_ms: None,
            source_end_ms: None,
            gain_deci_db: 0,
            muted: false,
        }]),
        ..Default::default()
    })
    .unwrap();

    // Filtered mix (phone_filter_enabled: true).
    let t_filtered = s
        .video_dialogue_mix(DialogueMix {
            node_id: shot,
            take_id: orig_take,
            line_ids: None,
            include_original_audio: false,
            original_gain_deci_db: 0,
            ambience_node_id: None,
            ambience_gain_deci_db: None,
            phone_filter_enabled: true,
        })
        .unwrap();
    let filtered_take = poll_task(&mut s, t_filtered).take_id.unwrap();
    let filtered_clip = s.node(shot).unwrap().roll.clip(filtered_take).unwrap();
    assert!(filtered_clip.dialogue_mix.as_deref().unwrap().lines[0].phone_filtered);

    let pcm = decode_mono_f64(&s.root.join(&filtered_clip.file), 48_000);
    let steady = &pcm[18_000..60_000]; // 375ms..1250ms inside [200ms, 1500ms)
    let mag_100 = dft_magnitude(steady, 48_000.0, 100.0).max(1e-9);
    let mag_1000 = dft_magnitude(steady, 48_000.0, 1000.0).max(1e-9);
    let mag_6000 = dft_magnitude(steady, 48_000.0, 6000.0).max(1e-9);
    let att_100_db = 20.0 * (mag_1000 / mag_100).log10();
    let att_6000_db = 20.0 * (mag_1000 / mag_6000).log10();
    assert!(
        att_100_db > 15.0,
        "100 Hz phone highpass attenuation must exceed 15 dB, got {att_100_db:.2} dB"
    );
    assert!(
        att_6000_db > 15.0,
        "6000 Hz phone lowpass attenuation must exceed 15 dB, got {att_6000_db:.2} dB"
    );

    // Control mix (phone_filter_enabled: false) keeps 100 Hz and 6000 Hz near 1000 Hz.
    let t_raw = s
        .video_dialogue_mix(DialogueMix {
            node_id: shot,
            take_id: orig_take,
            line_ids: None,
            include_original_audio: false,
            original_gain_deci_db: 0,
            ambience_node_id: None,
            ambience_gain_deci_db: None,
            phone_filter_enabled: false,
        })
        .unwrap();
    let raw_take = poll_task(&mut s, t_raw).take_id.unwrap();
    let raw_clip = s.node(shot).unwrap().roll.clip(raw_take).unwrap();
    assert!(!raw_clip.dialogue_mix.as_deref().unwrap().lines[0].phone_filtered);
    let raw_pcm = decode_mono_f64(&s.root.join(&raw_clip.file), 48_000);
    let raw_steady = &raw_pcm[18_000..60_000];
    let r_100 = dft_magnitude(raw_steady, 48_000.0, 100.0).max(1e-9);
    let r_1000 = dft_magnitude(raw_steady, 48_000.0, 1000.0).max(1e-9);
    let r_6000 = dft_magnitude(raw_steady, 48_000.0, 6000.0).max(1e-9);
    assert!((20.0 * (r_1000 / r_100).log10()).abs() < 3.0);
    assert!((20.0 * (r_1000 / r_6000).log10()).abs() < 3.0);
}

#[test]
fn video_retake_replace_window_from_patch_preserves_outside_h264_and_outside_pcm() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    // 72 frames @ 24 fps = 3.000s, I-frames at 0, 24, 48. Original audio = 300 Hz.
    let base_mp4 = synth_mp4(&tmp.0, "retake_base.mp4", 24, 72, "0x334466", Some(300.0));
    // 48 frames @ 24 fps = 2.000s. Patch audio = 1200 Hz.
    let patch_mp4 = synth_mp4(&tmp.0, "retake_patch.mp4", 24, 48, "0x885533", Some(1200.0));
    // Silent patch to verify error rejection under ReplaceWindowFromPatch.
    let silent_patch_mp4 = synth_mp4(&tmp.0, "retake_silent.mp4", 24, 48, "0x558833", None);

    let (base_node, base_take) = upload_video_node(&mut s, "原片三秒", base_mp4);
    let (patch_node, patch_take) = upload_video_node(&mut s, "口型补拍", patch_mp4);
    let (silent_node, silent_take) = upload_video_node(&mut s, "无声补拍", silent_patch_mp4);

    // 1. ReplaceWindowFromPatch splices frames [24..48) = [1.0s..2.0s) = samples [48_000..96_000).
    let task = s
        .video_retake(Retake {
            node_id: base_node,
            take_id: base_take,
            patch_node_id: patch_node,
            patch_take_id: patch_take,
            start: 24,
            end: 48,
            patch_start: 0,
            patch_end: 24,
            fps: 24,
            fit: RetakeFit::Exact,
            audio_mode: RetakeAudioMode::ReplaceWindowFromPatch,
            source: None,
            patch: None,
        })
        .unwrap();
    let replaced_take = poll_task(&mut s, task).take_id.unwrap();
    let base_clip = s.node(base_node).unwrap().roll.clip(base_take).unwrap().clone();
    let out_clip = s
        .node(base_node)
        .unwrap()
        .roll
        .clip(replaced_take)
        .unwrap()
        .clone();
    assert!(out_clip.is_local_retake());
    let rec = out_clip.retake.as_deref().unwrap();
    assert_eq!(rec.audio_mode, RetakeAudioMode::ReplaceWindowFromPatch);
    assert!(rec.copied_surroundings, "outside H.264 packets must stream-copy");
    assert!(!rec.kept_audio);
    let base_src = probe_retake_source(&s.root, &base_clip, &AtomicBool::new(false)).unwrap();
    assert!(rec.matches(&base_src));

    // Proof A: H.264 packets outside [24..48) are 100% SHA-256 identical.
    let base_pkts = probe_video_packet_hashes(&s.root.join(&base_clip.file));
    let out_pkts = probe_video_packet_hashes(&s.root.join(&out_clip.file));
    assert_eq!(base_pkts.0, out_pkts.0);
    assert_eq!(out_pkts.1.len(), 72);
    assert_eq!(base_pkts.1[..24], out_pkts.1[..24]);
    assert_eq!(base_pkts.1[48..], out_pkts.1[48..]);

    // Proof B: Outside [48_000..96_000) matches original 300 Hz PCM; inside matches patch 1200 Hz!
    let base_pcm = decode_mono_f64(&s.root.join(&base_clip.file), 48_000);
    let out_pcm = decode_mono_f64(&s.root.join(&out_clip.file), 48_000);
    assert!(out_pcm.len() >= 142_000);
    for (label, range) in [("before-window", 2_000..44_000), ("after-window", 100_000..140_000)] {
        let diff_rms = rms(
            &base_pcm[range.clone()]
                .iter()
                .zip(&out_pcm[range.clone()])
                .map(|(a, b)| a - b)
                .collect::<Vec<_>>(),
        );
        let orig_rms = rms(&base_pcm[range.clone()]);
        let snr_db = 20.0 * (orig_rms / diff_rms.max(1e-9)).log10();
        assert!(
            snr_db > 30.0,
            "{label} PCM must match original (SNR > 30 dB after AAC), got {snr_db:.2} dB"
        );
        let m300 = dft_magnitude(&out_pcm[range.clone()], 48_000.0, 300.0);
        let m1200 = dft_magnitude(&out_pcm[range], 48_000.0, 1200.0);
        assert!(m300 > m1200 * 20.0, "{label} should remain 300 Hz original");
    }
    let mid = &out_pcm[52_000..92_000];
    let mid_1200 = dft_magnitude(mid, 48_000.0, 1200.0);
    let mid_300 = dft_magnitude(mid, 48_000.0, 300.0);
    assert!(
        mid_1200 > mid_300 * 20.0,
        "inside window must carry 1200 Hz patch audio (1200={mid_1200:.4}, 300={mid_300:.4})"
    );

    // 2. KeepOriginal regression: AAC packets remain 100% bit-identical.
    let task_keep = s
        .video_retake(Retake {
            node_id: base_node,
            take_id: base_take,
            patch_node_id: patch_node,
            patch_take_id: patch_take,
            start: 24,
            end: 48,
            patch_start: 0,
            patch_end: 24,
            fps: 24,
            fit: RetakeFit::Exact,
            audio_mode: RetakeAudioMode::KeepOriginal,
            source: None,
            patch: None,
        })
        .unwrap();
    let keep_take = poll_task(&mut s, task_keep).take_id.unwrap();
    let keep_clip = s.node(base_node).unwrap().roll.clip(keep_take).unwrap();
    assert!(keep_clip.retake.as_deref().unwrap().kept_audio);
    assert_eq!(
        probe_audio_packet_hashes(&s.root.join(&base_clip.file)),
        probe_audio_packet_hashes(&s.root.join(&keep_clip.file))
    );

    // 3. ReplaceWindowFromPatch rejects silent patch clip cleanly.
    let task_bad = s
        .video_retake(Retake {
            node_id: base_node,
            take_id: base_take,
            patch_node_id: silent_node,
            patch_take_id: silent_take,
            start: 24,
            end: 48,
            patch_start: 0,
            patch_end: 24,
            fps: 24,
            fit: RetakeFit::Exact,
            audio_mode: RetakeAudioMode::ReplaceWindowFromPatch,
            source: None,
            patch: None,
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        s.collect_media();
        if let Some(r) = s.jobs.receipt(task_bad)
            && !matches!(r.status, "running" | "stopping" | "pending")
        {
            assert_eq!(r.status, "failed");
            assert!(r.message.contains("音轨"), "unexpected error: {}", r.message);
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn video_retake_prepare_lip_sync_creates_linked_aligned_wav_and_undoes_atomically() {
    let tmp = Temp::new();
    let mut s = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let mp4 = synth_mp4(&tmp.0, "master_lip.mp4", 24, 72, "0x446688", Some(300.0));
    let (shot, take_id) = upload_video_node(&mut s, "原片口型错位", mp4);
    let voice = add_audio_node(&mut s, "林岚重配台词", 2000, 880.0);
    let res = s
        .dialogue_track_update(DialogueTrackUpdate {
            node_id: shot,
            lines: Some(vec![DialogueLineInput {
                line_id: None,
                speaker_node_id: None,
                speaker_label: Some("林岚".into()),
                delivery: DialogueDelivery::SpeakingOnCamera,
                text: "签收单已经在桌上。".into(),
                start_ms: 800,
                end_ms: 2200,
                audio_node_id: Some(voice),
                source_start_ms: None,
                source_end_ms: None,
                gain_deci_db: 0,
                muted: false,
            }]),
            ..Default::default()
        })
        .unwrap();
    let line_id = res.dialogue.unwrap().lines[0].line_id;

    // Validation matrix: contradictory lip_sync / performance_mode / lip_sync_audio_node_id must be rejected.
    let base_req = PrepareRetake {
        node_id: shot,
        take_id,
        start: 24,
        end: 48,
        fps: 24,
        first_frame: 23,
        last_frame: Some(48),
        reference: false,
        anchored_reference: false,
        inherit_continuity: true,
        continuity_pack_id: None,
        anchor_strength: None,
        no_onscreen_text: None,
        dialogue_line_id: Some(line_id),
        lip_sync: false,
        lip_sync_audio_node_id: None,
        performance_mode: None,
        prompt: "林岚清晰说出签收单已经在桌上".into(),
        source: None,
    };
    for bad in [
        PrepareRetake {
            lip_sync: false,
            performance_mode: Some(PerformanceMode::LipSync),
            ..base_req.clone()
        },
        PrepareRetake {
            lip_sync: false,
            performance_mode: Some(PerformanceMode::VoiceGuide),
            ..base_req.clone()
        },
        PrepareRetake {
            lip_sync: false,
            lip_sync_audio_node_id: Some(voice),
            ..base_req.clone()
        },
        PrepareRetake {
            lip_sync: true,
            performance_mode: Some(PerformanceMode::Auto),
            ..base_req.clone()
        },
        PrepareRetake {
            lip_sync: true,
            performance_mode: Some(PerformanceMode::SilentListen),
            ..base_req.clone()
        },
    ] {
        assert!(
            s.video_retake_prepare(bad).is_err(),
            "contradictory PrepareRetake must be rejected"
        );
    }

    let nodes_before = s.board.nodes.len();
    let task = s
        .video_retake_prepare(PrepareRetake {
            lip_sync: true,
            ..base_req
        })
        .unwrap();
    let retake_video_id = poll_task(&mut s, task).node_id.unwrap();
    // Created: 2 anchor images + 1 aligned audio node + 1 retake video node = +4 nodes.
    assert_eq!(s.board.nodes.len(), nodes_before + 4);
    let retake_node = s.node(retake_video_id).unwrap();
    let shot_cfg = retake_node.shot.as_deref().unwrap();
    assert_eq!(shot_cfg.video_mode, VideoMode::Reference);
    assert_eq!(shot_cfg.generate_audio, Some(true));
    assert_eq!(shot_cfg.performance_mode, Some(PerformanceMode::LipSync));
    assert_eq!(shot_cfg.no_onscreen_text, Some(true));
    assert_eq!(shot_cfg.audio_reference_ids.len(), 1);
    let aligned_audio_id = shot_cfg.audio_reference_ids[0];
    assert!(s.linked_audio(retake_video_id).contains(&aligned_audio_id));
    let audio_asset = s.node(aligned_audio_id).unwrap().audio.as_ref().unwrap();
    assert!((audio_asset.duration_ms as i64 - 1000).abs() <= 10);
    assert_eq!(
        retake_node.retake_plan.as_deref().unwrap().dialogue_line_id,
        Some(line_id)
    );

    // Single atomic undo removes anchors + aligned WAV node + retake video node!
    assert!(s.undo());
    assert_eq!(s.board.nodes.len(), nodes_before);
    assert!(s.board.get(retake_video_id).is_none());
    assert!(s.board.get(aligned_audio_id).is_none());
}
