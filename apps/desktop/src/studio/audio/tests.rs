//! Integration tests for `Kind::Audio` canvas cards, waveform scrubbing,
//! wheel/click isolation, generation editor schema, menus, filters, and
//! playback stop rules across both themes and `1370x932` / `840x560`.
use super::*;
use paida_core::audio::{AudioAsset, AudioCapability, DEFAULT_PEAK_BINS};
use paida_generation::{
    Capability, Catalogue, Driver, ModelEntry, ModelModality, Profile, Settings,
};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

fn make_pcm_wav(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
    let data_bytes = (frames * usize::from(channels) * 2) as u32;
    let riff_size = 36 + data_bytes;
    let byte_rate = sample_rate * u32::from(channels) * 2;
    let block_align = channels * 2;
    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&riff_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&channels.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&byte_rate.to_le_bytes());
    buf.extend_from_slice(&block_align.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..frames {
        let sample = ((i as f32 * 0.06).sin() * 14_000.) as i16;
        for _ in 0..channels {
            buf.extend_from_slice(&sample.to_le_bytes());
        }
    }
    buf
}

struct Trial {
    ui: Runtime<Studio>,
    root: PathBuf,
}

impl Trial {
    fn new(dark: bool, size: (f32, f32)) -> Self {
        let root =
            std::env::temp_dir().join(format!("paida-audio-ui-{}", paida_core::project::uid()));
        fs::create_dir_all(&root).unwrap();
        let mut ui = Runtime::new(Studio::home(root.clone()), view, size, Env::new(dark, 1.));
        ui.frame(0.);
        Self { ui, root }
    }

    fn settle(&mut self) {
        let start = Instant::now();
        while self.ui.state.project_transition_pending() {
            self.ui.state.poll_project_transition();
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::yield_now();
        }
        self.refresh();
    }

    fn refresh(&mut self) {
        self.ui.invalidate();
        self.ui.frame(0.);
    }

    fn click(&mut self, key: &str) {
        self.refresh();
        let (x, y) = self
            .ui
            .find(key)
            .unwrap_or_else(|| panic!("missing element {key}"));
        self.ui.pointer_move(x, y);
        self.ui.pointer_down(x, y);
        self.ui.pointer_up(x, y);
        self.ui.frame(0.);
        self.settle();
    }

    fn rect(&mut self, key: &str) -> [f32; 4] {
        self.refresh();
        self.ui
            .presented(key)
            .unwrap_or_else(|| panic!("missing presented rect for {key}"))
            .0
    }

    fn publish_sample_audio(&mut self, cap: AudioCapability) -> Id {
        self.ui.state.update_viewport();
        let rel = PathBuf::from(paida_core::project::MEDIA)
            .join(format!("audio-{}.wav", paida_core::project::uid()));
        let full = self.ui.state.session.root.join(&rel);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::File::create(&full)
            .unwrap()
            .write_all(&make_pcm_wav(44_100, 1, 44_100 * 2))
            .unwrap();
        let peaks: Vec<u8> = (0..DEFAULT_PEAK_BINS)
            .map(|i| (((i as f32 * 0.25).sin().abs() * 200.) + 30.) as u8)
            .collect();
        let mut asset = AudioAsset::new(paida_core::project::uid(), rel, 2_000, peaks);
        asset.sample_rate = Some(44_100);
        asset.channels = Some(1);
        asset.capability = Some(cap);
        let res = self
            .ui
            .state
            .session
            .publish_audio_asset(None, asset, &[], false)
            .unwrap();
        self.ui.state.session.selected = vec![res.node_id];
        self.ui.state.after_edit();
        self.refresh();
        res.node_id
    }

    fn dispose(self) {
        drop(self.ui);
        let _ = fs::remove_dir_all(self.root);
    }
}

fn inside(rect: [f32; 4], w: f32, h: f32) -> bool {
    rect[0] >= -0.5
        && rect[1] >= -0.5
        && rect[0] + rect[2] <= w + 0.5
        && rect[1] + rect[3] <= h + 0.5
}

fn sample_catalogue() -> Catalogue {
    let mut speech = ModelEntry::new("tts-studio".into(), ModelModality::Audio);
    speech.label = "人声合成".into();
    speech.capabilities = vec![Capability::Speech];
    speech.voices = vec!["linlan".into(), "chen".into()];

    let mut music = ModelEntry::new("music-studio".into(), ModelModality::Audio);
    music.label = "配乐模型".into();
    music.capabilities = vec![Capability::Music, Capability::SoundEffect];
    // Independent audio models leave video `durations` empty per paida-generation validation.

    let img = ModelEntry::new("img-ignored".into(), ModelModality::Image);

    let mut profile = Profile::new(Driver::Openai, "audio-svc".into());
    profile.name = "音频测试服务".into();
    profile.base_url = "https://example.invalid/v1".into();
    profile.model = "tts-studio".into();
    profile.models = vec![speech, music, img];
    profile.capabilities = vec![
        Capability::Speech,
        Capability::Music,
        Capability::SoundEffect,
        Capability::Image,
    ];
    profile.seconds = Some(8);
    let settings = Settings {
        version: 1,
        defaults: Default::default(),
        services: vec![profile],
    };
    Catalogue::new(settings).unwrap()
}

#[test]
fn audio_card_renders_and_isolates_wheel_and_scrub_in_both_themes_and_sizes() {
    for dark in [true, false] {
        for (w, h) in [(1370., 932.), (840., 560.)] {
            let mut t = Trial::new(dark, (w, h));
            t.click("new-canvas");
            let id = t.publish_sample_audio(AudioCapability::Speech);

            for key in [
                format!("node-body-{id}"),
                format!("audio-wave-{id}"),
                format!("audio-play-{id}"),
                format!("audio-mute-{id}"),
                format!("audio-gen-open-{id}"),
                format!("audio-reveal-{id}"),
                format!("audio-export-{id}"),
            ] {
                let r = t.rect(&key);
                assert!(inside(r, w, h), "{key} clipped at {w}x{h}: {r:?}");
            }

            let before_view = t.ui.state.board.view;
            let before_pos = t.ui.state.node(id).unwrap().pos;
            let wave = t.rect(&format!("audio-wave-{id}"));
            let wx = wave[0] + wave[2] * 0.25;
            let wy = wave[1] + wave[3] * 0.5;

            // Wheel on waveform must never leak to canvas pan/zoom.
            t.ui.wheel(wx, wy, 120.);
            t.refresh();
            assert_eq!(
                t.ui.state.board.view, before_view,
                "wheel leaked at {w}x{h}"
            );

            // Scrubbing waveform must not drag the node or move the viewport.
            t.ui.pointer_move(wx, wy);
            t.ui.pointer_down(wx, wy);
            t.ui.pointer_move(wave[0] + wave[2] * 0.72, wy);
            t.ui.pointer_up(wave[0] + wave[2] * 0.72, wy);
            t.refresh();
            assert_eq!(t.ui.state.node(id).unwrap().pos, before_pos);
            assert_eq!(t.ui.state.board.view, before_view);

            // Mute toggle updates audio engine state without changing canvas.
            let was_muted = t.ui.state.audio.engine.muted();
            t.click(&format!("audio-mute-{id}"));
            assert_eq!(
                t.ui.state.audio.engine.muted(),
                !was_muted,
                "mute button did not toggle at {w}x{h} (dark={dark})"
            );
            assert_eq!(t.ui.state.board.view, before_view);
            t.dispose();
        }
    }
}

#[test]
fn audio_generation_editor_filters_catalog_uses_exact_schema_and_stops_leaks() {
    for dark in [true, false] {
        for (w, h) in [(1370., 932.), (840., 560.)] {
            let mut t = Trial::new(dark, (w, h));
            t.click("new-canvas");
            t.ui.state.session.services = sample_catalogue();
            let id = t.publish_sample_audio(AudioCapability::Speech);

            t.click(&format!("audio-gen-open-{id}"));
            let dialog = t.rect("audio-gen-dialog");
            assert!(
                inside(dialog, w, h),
                "dialog clipped at {w}x{h}: {dialog:?}"
            );
            for key in [
                "audio-gen-close",
                "audio-cap-speech",
                "audio-cap-music",
                "audio-cap-sound_effect",
                "audio-gen-plan",
                "audio-gen-cancel",
                "audio-gen-confirm",
            ] {
                let r = t.rect(key);
                assert!(inside(r, w, h), "{key} clipped at {w}x{h}: {r:?}");
            }

            // Image models must never leak into the audio catalog view.
            let cat = &t.ui.state.audio.catalog;
            assert_eq!(cat.len(), 1);
            assert!(cat[0].models.iter().all(|m| m.id != "img-ignored"));

            // Wheel on dialog and scrim must never pan/zoom the canvas.
            let before_view = t.ui.state.board.view;
            t.ui.wheel(dialog[0] + 40., dialog[1] + 90., -180.);
            t.ui.wheel(8., 50., 180.);
            t.refresh();
            assert_eq!(t.ui.state.board.view, before_view);

            // Switch to Music: voice cleared, stepper sets explicit duration.
            t.click("audio-cap-music");
            t.click("audio-dur-inc");
            {
                let d = t.ui.state.audio.draft.as_ref().unwrap();
                assert_eq!(d.capability, AudioCapabilityKind::Music);
                assert_eq!(d.voice, None);
                assert_eq!(d.seconds, Some(10));
                assert_eq!(d.model_id.as_deref(), Some("music-studio"));
            }

            // Enter prompt and invoke real Operation::parse("audio_plan", ...) preview.
            t.click("audio-gen-prompt");
            t.ui.ime(Ime::Commit("雨夜钢琴独奏".into()));
            t.refresh();
            assert_eq!(
                t.ui.state.audio.draft.as_ref().unwrap().prompt.text,
                "雨夜钢琴独奏",
                "prompt did not receive IME commit at {w}x{h}"
            );

            let req =
                t.ui.state
                    .audio
                    .draft
                    .as_ref()
                    .unwrap()
                    .build_request(true)
                    .unwrap();
            let plan_json = request_json(&req, false);
            assert!(plan_json.get("confirm").is_none());
            for field in [
                "node_id",
                "prompt",
                "service",
                "model",
                "capability",
                "voice",
                "seconds",
                "request_id",
            ] {
                assert!(plan_json.get(field).is_some(), "missing {field}");
            }
            assert_eq!(plan_json["capability"], "music");
            let gen_json = request_json(&req, true);
            assert_eq!(gen_json["confirm"], true);

            // Calling plan_audio routes through Operation::parse and reports real host error.
            t.click("audio-gen-plan");
            let err = t.ui.state.audio.draft.as_ref().unwrap().error.clone();
            assert!(
                err.is_some(),
                "expected real backend error for unregistered op"
            );
            assert!(t.ui.find("audio-gen-error").is_some());

            // Unconfirmed submit is rejected explicitly.
            let unconfirmed = AudioRequest {
                confirm: false,
                ..req.clone()
            };
            assert!(
                t.ui.state
                    .submit_audio(&unconfirmed, t.ui.state.session.revision)
                    .is_err()
            );

            // Escape closes without creating any job.
            t.ui.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            t.refresh();
            assert!(t.ui.state.audio.draft.is_none());
            assert_eq!(t.ui.state.jobs.receipts().count(), 0);
            t.dispose();
        }
    }
}

#[test]
fn menus_and_asset_filter_separate_audio_from_dialogue_notes() {
    let mut t = Trial::new(true, (840., 560.));
    t.click("new-canvas");

    // Typical rail distinguishes real Audio node from Dialogue text note.
    assert!(t.ui.find("add-audio").is_some());
    assert!(t.ui.find("add-sound").is_some());
    t.click("add-audio");
    assert_eq!(t.ui.state.node(1).unwrap().kind, Kind::Audio);

    // Context menu on blank canvas also offers Audio distinctly.
    t.ui.secondary_down(600., 300.);
    t.ui.secondary_up(600., 300.);
    t.refresh();
    t.click("submenu-create");
    assert!(t.ui.find("create-audio").is_some());
    assert!(t.ui.find("create-sound").is_some());
    t.click("create-sound");
    assert_eq!(t.ui.state.node(2).unwrap().kind, Kind::Text);

    // Asset shelf audio filter chip fits inside 840x560 and filters only Kind::Audio.
    t.click("open-assets");
    let panel = t.rect("project-assets");
    for i in 0..5 {
        let chip = t.rect(&format!("asset-filter-{i}"));
        assert!(inside(chip, 840., 560.), "chip {i} clipped: {chip:?}");
        assert!(
            chip[0] >= panel[0] && chip[0] + chip[2] <= panel[0] + panel[2],
            "chip {i} escaped shelf: {chip:?} vs {panel:?}"
        );
    }
    t.click("asset-filter-4");
    t.refresh();
    assert!(t.ui.find("locate-node-1").is_some());
    assert!(t.ui.find("locate-node-2").is_none());

    // Filter popover also exposes filter-audio.
    t.click("library-action-1");
    assert!(t.ui.find("filter-audio").is_some());
    t.click("filters-reset");

    // Drama board node menu exposes Audio distinctly from Dialogue.
    t.click("fixed-home");
    t.click("nav-studio");
    t.ui.wheel_event(rune::WheelEvent::new(0., -170.).at(390., 117.));
    t.refresh();
    for _ in 0..3 {
        t.ui.frame(0.25);
    }
    t.click("latest-drama");
    t.click("stage-1");
    t.click("production-add");
    assert!(t.ui.find("production-menu").is_some());
    assert!(t.ui.find("production-choice-8").is_some());
    assert!(t.ui.find("production-choice-9").is_some());
    t.dispose();
}

#[test]
fn tab_switch_cover_and_home_stop_audio_and_close_editor() {
    let mut t = Trial::new(false, (1370., 932.));
    t.click("new-canvas");
    let id = t.publish_sample_audio(AudioCapability::Music);
    t.click(&format!("audio-gen-open-{id}"));
    assert!(t.ui.state.audio.draft.is_some());

    // Going home closes audio editor and stops audio engine.
    t.click("fixed-home");
    assert!(t.ui.state.audio.draft.is_none());
    assert!(!t.ui.state.audio.engine.is_any_playing());

    // Window occlusion stops playback safely.
    t.ui.state.set_covered(true);
    assert!(!t.ui.state.audio.engine.is_any_playing());
    t.dispose();
}

#[test]
fn plan_summary_formats_quotes_limits_and_unknown_states_naturally() {
    let req = AudioRequest {
        node_id: 7,
        prompt: "雨夜电车铃声".into(),
        service: Some("svc".into()),
        model: Some("sfx-1".into()),
        capability: AudioCapabilityKind::SoundEffect,
        voice: None,
        seconds: Some(10),
        request_id: Some("r1".into()),
        confirm: false,
    };

    let quoted = parse_plan_summary(
        &req,
        json!({
            "service_name": "测试音效服务",
            "model": "sfx-1",
            "sends_media": false,
            "limits": {
                "seconds_allowed": true,
                "durations": [10, 30],
                "min_seconds": 1,
                "max_seconds": 600
            },
            "voices": ["清泉", "霜晨"],
            "estimate": {
                "amount": 0.12,
                "unit": "积分",
                "detail": "按秒估算"
            },
            "charge": "仅发送所选文本提示词与参数，不发送参考文件。"
        }),
    );
    assert_eq!(quoted.cost_label, "预估费用：0.12 积分（按秒估算）");
    let limits = quoted.limits_note.unwrap();
    assert!(limits.contains("可选时长：10、30 秒"));
    assert!(limits.contains("不附带素材文件"));
    assert!(!limits.contains('{') && !limits.contains('}'));
    assert_eq!(quoted.voices_note.as_deref(), Some("可选音色：清泉、霜晨"));

    let unknown = parse_plan_summary(
        &req,
        json!({
            "service_name": "测试音效服务",
            "model": "sfx-1",
            "sends_media": false,
            "limits": { "seconds_allowed": false },
            "estimate": null,
            "charge": "由外部服务计费，拍嗒不自动重试。"
        }),
    );
    assert_eq!(unknown.cost_label, "费用暂未提供报价，以服务实际计费为准");
    assert!(!unknown.cost_label.contains("audio_plan"));
    assert!(!unknown.cost_label.contains("宿主"));
    assert!(
        unknown
            .limits_note
            .as_deref()
            .is_some_and(|l| l.contains("时长由服务自动决定"))
    );
}

#[test]
fn audio_one_click_uses_the_displayed_voice_and_stop_cannot_resubmit() {
    // Avoid device settings, task journals and private receipts in other tests.
    let case = std::thread::current().name().unwrap().to_owned();
    if std::env::var("PAIDA_AUDIO_DIRECT_TEST").as_deref() != Ok(&case) {
        let root =
            std::env::temp_dir().join(format!("paida-audio-direct-{}", paida_core::project::uid()));
        fs::create_dir_all(&root).unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &case, "--nocapture"])
            .env("PAIDA_AUDIO_DIRECT_TEST", &case)
            .env("PAIDA_TASK_JOURNAL_PATH", root.join("tasks.json"))
            .env("PAIDA_RECEIPTS_PATH", root.join("receipts.json"))
            .env("PAIDA_GENERATION_CONFIG", root.join("providers.json"))
            .env("PAIDA_DIALOGUE_DB", root.join("dialogue.sqlite"))
            .env("PAIDA_DESKTOP_STATE", root.join("desktop.json"))
            .env("PAIDA_NO_KEYCHAIN", "1")
            .output()
            .unwrap();
        let _ = fs::remove_dir_all(root);
        let stdout = String::from_utf8_lossy(&result.stdout);
        assert!(
            result.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }

    use std::net::TcpListener;
    for (options, dark) in [(false, true), (true, false)] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut t = Trial::new(dark, (1370., 932.));
        t.click("new-canvas");
        let s = &mut t.ui.state;
        let id = s
            .create(Kind::Audio, [320., 118.], "旁白", "等下一班车")
            .unwrap();
        s.session.selected = vec![id];
        s.after_edit();
        s.sync_text();
        let mut provider = sample_catalogue().profiles()[0].clone();
        provider.base_url = format!("http://{}", listener.local_addr().unwrap());
        let mut other = provider.clone();
        other.id = "other-local".into();
        other.base_url = "http://127.0.0.1:1".into();
        s.session.services = Catalogue::new(Settings {
            version: 1,
            services: vec![other, provider],
            defaults: [(Capability::Speech, "audio-svc".to_owned())]
                .into_iter()
                .collect(),
        })
        .unwrap();
        let prefs = s.draft.prefs_mut(id);
        prefs.audio_voice = Some("chen".into());
        prefs.model_id = Some("missing-voice-model".into());
        s.generate_audio_now(id);
        assert!(!s.audio_blocking() && !s.jobs.waiting(id));
        assert!(s.jobs.message.contains("重新选择"));
        s.draft.prefs_mut(id).model_id = None;
        assert!(matches!(listener.accept(), Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
        t.ui.poll = Some(crate::studio::poll);

        if options {
            // Empty non-drama cards keep their action in the composer. Open
            // the separate parameters editor directly for this second route.
            t.ui.state.open_audio_generation(id);
            t.refresh();
            assert!(t.ui.find("audio-gen-dialog").is_some());
            let draft = t.ui.state.audio.draft.as_ref().unwrap();
            assert_eq!(draft.service_id.as_deref(), Some("audio-svc"));
            assert_eq!(draft.voice.as_deref(), Some("chen"));
            assert!(draft.preview.is_none());
            assert!(
                matches!(listener.accept(), Err(e) if e.kind()==std::io::ErrorKind::WouldBlock)
            );
            t.click("audio-gen-confirm");
        } else {
            t.click("generate");
        }

        assert!(t.ui.find("audio-gen-dialog").is_none());
        let s = &mut t.ui.state;
        let task = s
            .jobs
            .generating_audio(id)
            .unwrap_or_else(|| panic!("{}", s.jobs.message));
        assert!(s.jobs.generating(id).is_none());
        assert!(matches!(
            s.node_audio_view(s.node(id).unwrap()).status,
            AudioStatus::Generating { count: 1, .. }
        ));
        s.generate_audio_now(id);
        assert_eq!(s.jobs.generating_audio(id), Some(task));
        assert_eq!(s.jobs.pending_count(id), 1);
        let mut stream = speech_request(&listener);
        if options {
            let wav = make_pcm_wav(24_000, 1, 12_000);
            write!(stream,
                "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                wav.len()).unwrap();
            stream.write_all(&wav).unwrap();
        } else {
            t.click("generate");
            assert!(matches!(
                t.ui.state.jobs.receipt(task).unwrap().status,
                "stopping" | "cancelled" | "interrupted" | "needs_reconciliation"
            ));
        }
        drop(stream);
        let start = Instant::now();
        while t.ui.state.jobs.waiting(id) {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(12));
            t.ui.frame(start.elapsed().as_secs_f64());
        }
        let s = &mut t.ui.state;
        assert_eq!(s.jobs.generating_audio(id), None);
        assert_eq!(
            s.node(id).unwrap().audio.is_some(),
            options,
            "{}",
            s.jobs.message
        );
        s.stop_audio_generation(id);
        assert!(!s.audio_blocking() && !s.jobs.waiting(id));
        assert!(matches!(listener.accept(), Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
        t.dispose();
    }
}

fn speech_request(listener: &std::net::TcpListener) -> std::net::TcpStream {
    use std::io::{BufRead, BufReader, Read};
    let started = Instant::now();
    let stream = loop {
        assert!(started.elapsed() < Duration::from_secs(10));
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => panic!("{e}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut headers = reader.by_ref().lines();
    assert!(
        headers
            .next()
            .unwrap()
            .unwrap()
            .starts_with("POST /audio/speech ")
    );
    let mut length = None;
    for line in headers {
        let field = line.unwrap();
        if field.is_empty() {
            break;
        }
        if let Some((header, value)) = field.split_once(':') {
            assert!(!header.eq_ignore_ascii_case("authorization"));
            if header.eq_ignore_ascii_case("content-length") {
                length = Some(value.trim().parse::<usize>().unwrap());
            }
        }
    }
    let mut body = vec![0; length.filter(|n| *n < 8192).unwrap()];
    reader.read_exact(&mut body).unwrap();
    let actual: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        actual,
        json!({"input":"等下一班车","voice":"chen","model":"tts-studio"})
    );
    reader.into_inner()
}
