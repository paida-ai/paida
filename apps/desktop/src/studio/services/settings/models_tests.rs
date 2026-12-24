//! Unit and geometry tests for Task 6: minimal single-box model list,
//! dashed empty state, understated badges, autosaved toggle/remove,
//! disabled test button when provider is off, and live loopback probe.
use super::super::{SettingsSection, Studio};
use super::editor_models::format_context_window;
use super::state_tests::env_lock;
use super::toast::ToastKind;
use crate::studio::view;
use paida_generation::{
    Capability, Catalogue, Driver, ModelEntry, ModelModality, Profile, Settings, TextModel,
    chat::ChatProtocol,
};
use paida_ui::tokens::Appearance;
use rune::{Env, Runtime};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct ConfigEnvGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev: Option<std::ffi::OsString>,
    dir: PathBuf,
}

impl ConfigEnvGuard {
    fn new(tag: &str) -> Self {
        let lock = env_lock();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "paida-settings-models-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("generation.json");
        let prev = std::env::var_os("PAIDA_GENERATION_CONFIG");
        // Safety: serialized by `state_tests::env_lock()`.
        unsafe {
            std::env::set_var("PAIDA_GENERATION_CONFIG", &path);
        }
        Self {
            _lock: lock,
            prev,
            dir,
        }
    }
}

impl Drop for ConfigEnvGuard {
    fn drop(&mut self) {
        // Safety: serialized by `state_tests::env_lock()`.
        unsafe {
            match self.prev.take() {
                Some(v) => std::env::set_var("PAIDA_GENERATION_CONFIG", v),
                None => std::env::remove_var("PAIDA_GENERATION_CONFIG"),
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn test_view(s: &Studio, cx: &mut rune::Cx<Studio>) -> rune::El {
    let base = view(s, cx);
    let [_, _, w, h] = cx.visible_viewport();
    rune::el().size(w, h).child(base).child(
        rune::el()
            .key("models-test-tick")
            .size(6., 6.)
            .absolute(0., 0.)
            .hit()
            .on_press(|s: &mut Studio, tx: &mut rune::Tx| {
                s.services_tick(tx);
            }),
    )
}

fn boot(
    dir: PathBuf,
    cat: Catalogue,
    size: (f32, f32),
    managed: bool,
    dark: bool,
) -> Runtime<Studio> {
    let mut studio = Studio::home(dir);
    studio.session.services = cat;
    studio.session.services.managed = managed;
    studio.shell.appearance = if dark {
        Appearance::Night
    } else {
        Appearance::Day
    };
    let section = match studio
        .session
        .services
        .profiles()
        .first()
        .map(Profile::effective_kind)
    {
        Some(paida_generation::ProviderKind::Media) => SettingsSection::MediaModels,
        _ => SettingsSection::TextModels,
    };
    studio.open_settings(section);
    let mut rt = Runtime::new(studio, test_view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    rt
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing key {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

fn rect_of(rt: &Runtime<Studio>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("not presented: {key}"))
        .0
}

fn assert_inside(rt: &Runtime<Studio>, child: &str, parent: &str) {
    let c = rect_of(rt, child);
    let p = rect_of(rt, parent);
    assert!(
        c[0] >= p[0] - 0.5
            && c[1] >= p[1] - 0.5
            && c[0] + c[2] <= p[0] + p[2] + 0.5
            && c[1] + c[3] <= p[1] + p[3] + 0.5,
        "{child} ({c:?}) escapes {parent} ({p:?})"
    );
}

fn assert_no_overlap(a: [f32; 4], b: [f32; 4], msg: &str) {
    let ox = a[0] < b[0] + b[2] - 0.5 && a[0] + a[2] > b[0] + 0.5;
    let oy = a[1] < b[1] + b[3] - 0.5 && a[1] + a[3] > b[1] + 0.5;
    assert!(!(ox && oy), "{msg}: {a:?} overlaps {b:?}");
}

fn scroll_card_to(rt: &mut Runtime<Studio>, key: &str) {
    for _ in 0..10 {
        let Some(scroll) = rt.presented("cfg-card-scroll") else {
            return;
        };
        if let Some(item) = rt.presented(key) {
            let st = scroll.0[1];
            let sb = st + scroll.0[3];
            if item.0[1] >= st && item.0[1] + item.0[3] <= sb {
                return;
            }
            let dy = if item.0[1] + item.0[3] > sb { -160. } else { 160. };
            rt.wheel(scroll.0[0] + scroll.0[2] * 0.5, st + scroll.0[3] * 0.5, dy);
            rt.frame(0.04);
        } else {
            rt.wheel(scroll.0[0] + scroll.0[2] * 0.5, scroll.0[1] + scroll.0[3] * 0.5, -200.);
            rt.frame(0.04);
        }
    }
}

fn wait_for_idle(rt: &mut Runtime<Studio>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        click(rt, "models-test-tick");
        if rt.state.gen_ui.saving.is_none() {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out waiting for background task");
}

fn text_cat(base_url: &str, enabled: bool) -> Catalogue {
    let mut p = Profile::new(Driver::Openai, "m-svc".into());
    p.kind = Some(paida_generation::ProviderKind::Text);
    p.name = "模型列表测试".into();
    p.base_url = base_url.to_owned();
    p.enabled = enabled;
    p.model = "vision-chat".into();

    let mut vision = ModelEntry::new("vision-chat".into(), ModelModality::Text);
    vision.label = "视觉导演".into();
    vision.text_model = Some(TextModel {
        protocol: ChatProtocol::ChatCompletions,
        supports_vision: true,
        supports_tools: true,
        context_window: Some(128_000),
        max_output_tokens: Some(4096),
    });

    let mut plain = ModelEntry::new("plain-chat".into(), ModelModality::Text);
    plain.text_model = Some(TextModel {
        protocol: ChatProtocol::Responses,
        supports_vision: false,
        supports_tools: false,
        context_window: None,
        max_output_tokens: None,
    });

    p.models = vec![vision, plain];
    p.sync_capabilities_from_models();
    Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults: Default::default(),
    })
    .unwrap()
}

fn media_cat(base_url: &str, enabled: bool) -> Catalogue {
    let mut p = Profile::new(Driver::Openai, "media-svc".into());
    p.kind = Some(paida_generation::ProviderKind::Media);
    p.name = "媒体模型列表测试".into();
    p.base_url = base_url.to_owned();
    p.enabled = enabled;
    let img = ModelEntry::new("img-gen".into(), ModelModality::Image);
    let vid = ModelEntry::new("vid-gen".into(), ModelModality::Video);
    let mut aud = ModelEntry::new("aud-tts".into(), ModelModality::Audio);
    aud.capabilities = vec![Capability::Speech];
    p.models = vec![img, vid, aud];
    p.sync_capabilities_from_models();
    Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults: Default::default(),
    })
    .unwrap()
}

fn empty_cat() -> Catalogue {
    let mut p = Profile::new(Driver::Openai, "empty-svc".into());
    p.name = "空模型服务".into();
    p.base_url = "https://empty.example/v1".into();
    p.capabilities = vec![Capability::Chat];
    Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults: Default::default(),
    })
    .unwrap()
}

#[test]
fn context_window_formats_compactly() {
    assert_eq!(format_context_window(512), "512");
    assert_eq!(format_context_window(128_000), "128K");
    assert_eq!(format_context_window(1_000_000), "1M");
    assert_eq!(format_context_window(1_500_000), "1.5M");
    assert_eq!(format_context_window(2_000_000), "2M");
}

#[test]
fn empty_state_renders_dashed_box_and_omits_removed_discovery_bar() {
    let guard = ConfigEnvGuard::new("empty");
    for (size, dark) in [((840., 560.), false), ((840., 560.), true), ((1370., 932.), false)] {
        let rt = boot(guard.dir.clone(), empty_cat(), size, false, dark);
        assert!(rt.find("cfg-fetch-models").is_some());
        assert!(rt.find("cfg-add-model-open").is_some());
        for removed in [
            "cfg-discover-chat",
            "cfg-proto-disc-0",
            "cfg-disc-proto-0",
            "cfg-discovery-panel",
            "cfg-catalog-pills",
            "model-default-0",
            "cfg-models-table",
        ] {
            assert!(rt.find(removed).is_none(), "removed key still present: {removed}");
        }
        let empty = rect_of(&rt, "cfg-models-empty");
        assert!((empty[3] - 48.).abs() < 0.5, "empty state height must be 48, got {}", empty[3]);
        assert_inside(&rt, "cfg-models-empty", "provider-editor-card");
        assert_inside(&rt, "cfg-fetch-models", "cfg-models-header");
        assert_inside(&rt, "cfg-add-model-open", "cfg-models-header");
        assert_no_overlap(
            rect_of(&rt, "cfg-fetch-models"),
            rect_of(&rt, "cfg-add-model-open"),
            "header buttons",
        );
    }
}

#[test]
fn single_box_rows_badges_and_trailing_actions_fit_day_and_night() {
    let guard = ConfigEnvGuard::new("layout");
    for (size, dark) in [
        ((840., 560.), false),
        ((840., 560.), true),
        ((1370., 932.), false),
        ((1370., 932.), true),
    ] {
        let mut rt = boot(
            guard.dir.clone(),
            text_cat("http://127.0.0.1:9/v1", true),
            size,
            false,
            dark,
        );
        assert!(rt.find("cfg-models-empty").is_none());
        assert!(rt.find("cfg-discover-chat").is_none());
        assert!(rt.find("cfg-proto-disc-0").is_none());
        assert!(rt.find("model-default-0").is_none());

        assert!(rt.find("model-ctx-0").is_some());
        assert!(rt.find("model-badge-0").is_some());
        assert!(rt.find("model-default-badge-0").is_some());
        // Plain non-vision text model has no modality badge or context badge
        assert!(rt.find("model-badge-1").is_none());
        assert!(rt.find("model-ctx-1").is_none());
        assert!(rt.find("model-default-badge-1").is_none());

        for idx in 0..2 {
            let rk = format!("cfg-model-row-{idx}");
            scroll_card_to(&mut rt, &rk);
            assert_inside(&rt, &rk, "cfg-models-table");
            let test_k = format!("model-test-{idx}");
            let edit_k = format!("model-edit-{idx}");
            let rem_k = format!("model-remove-{idx}");
            let tog_k = format!("model-toggle-{idx}");
            for ak in [&test_k, &edit_k, &rem_k, &tog_k] {
                assert_inside(&rt, ak, &rk);
            }
            assert_no_overlap(rect_of(&rt, &test_k), rect_of(&rt, &edit_k), "test vs edit");
            assert_no_overlap(rect_of(&rt, &edit_k), rect_of(&rt, &rem_k), "edit vs remove");
            assert_no_overlap(rect_of(&rt, &rem_k), rect_of(&rt, &tog_k), "remove vs toggle");
            assert_no_overlap(
                rect_of(&rt, &format!("model-label-{idx}")),
                rect_of(&rt, &test_k),
                "label vs test",
            );
            if idx == 0 {
                assert_inside(&rt, "model-ctx-0", &rk);
                assert_inside(&rt, "model-badge-0", &rk);
                assert_inside(&rt, "model-default-badge-0", &rk);
                assert_no_overlap(
                    rect_of(&rt, "model-default-badge-0"),
                    rect_of(&rt, &test_k),
                    "default badge vs test",
                );
            }
        }
        if size.0 >= 1200. {
            scroll_card_to(&mut rt, "cfg-model-row-0");
            assert!(rt.find("model-id-sub-0").is_some());
            assert_no_overlap(
                rect_of(&rt, "model-id-sub-0"),
                rect_of(&rt, "model-ctx-0"),
                "sub id vs ctx",
            );
        }

        let mut rt_m = boot(
            guard.dir.clone(),
            media_cat("http://127.0.0.1:9/v1", true),
            size,
            false,
            dark,
        );
        for idx in 0..3 {
            let rk = format!("cfg-model-row-{idx}");
            scroll_card_to(&mut rt_m, &rk);
            assert!(rt_m.find(&format!("model-badge-{idx}")).is_some());
            assert_inside(&rt_m, &rk, "cfg-models-table");
        }
    }
}

#[test]
fn toggle_and_remove_persist_via_autosave_and_clear_default() {
    let guard = ConfigEnvGuard::new("persist");
    let mut rt = boot(
        guard.dir.clone(),
        text_cat("http://127.0.0.1:9/v1", true),
        (1110., 680.),
        false,
        false,
    );

    // 1. Toggle model 0 off -> persisted & excluded from effective_models()
    assert!(rt.state.session.services.profiles()[0].models[0].enabled);
    click(&mut rt, "model-toggle-0");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    let saved = &rt.state.session.services.profiles()[0];
    assert!(!saved.models[0].enabled);
    assert!(
        saved
            .effective_models()
            .iter()
            .all(|m| m.id != "vision-chat")
    );

    // 2. Remove non-default model 1 -> persisted & default untouched
    scroll_card_to(&mut rt, "model-remove-1");
    click(&mut rt, "model-remove-1");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    let saved = &rt.state.session.services.profiles()[0];
    assert_eq!(saved.models.len(), 1);
    assert!(saved.models.iter().all(|m| m.id != "plain-chat"));
    assert_eq!(saved.model, "vision-chat");

    // 3. Remove default model 0 -> clears profile.model and persists
    scroll_card_to(&mut rt, "model-remove-0");
    click(&mut rt, "model-remove-0");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    let saved = &rt.state.session.services.profiles()[0];
    assert_eq!(saved.models.len(), 0);
    assert!(saved.model.is_empty(), "removing default model must clear profile.model");
}

#[test]
fn test_button_disabled_when_provider_off_and_probes_when_enabled() {
    let guard = ConfigEnvGuard::new("probe");

    // 1. Provider disabled: clicking model-test-0 must not launch probe or toast
    let mut rt_off = boot(
        guard.dir.clone(),
        text_cat("http://127.0.0.1:9/v1", false),
        (1110., 680.),
        false,
        true,
    );
    click(&mut rt_off, "model-test-0");
    assert!(rt_off.state.gen_ui.saving.is_none());
    assert!(rt_off.state.gen_ui.toasts.items().is_empty());

    // 2. Provider enabled: clicking model-test-0 hits loopback mock -> ConnectivitySuccess toast
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = hits.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 4096];
            let Ok(n) = s.read(&mut buf) else { continue };
            if n == 0 {
                continue;
            }
            let head = String::from_utf8_lossy(&buf[..n]);
            let (status, body) = if head.starts_with("POST /v1/chat/completions") {
                hits_c.fetch_add(1, Ordering::SeqCst);
                (
                    200,
                    r#"{"id":"p1","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}"#,
                )
            } else {
                (404, "{}")
            };
            let resp = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });

    let mut rt_on = boot(
        guard.dir.clone(),
        text_cat(&format!("http://{addr}/v1"), true),
        (1110., 680.),
        false,
        false,
    );
    click(&mut rt_on, "model-test-0");
    wait_for_idle(&mut rt_on, Duration::from_secs(5));
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(
        rt_on
            .state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| matches!(t.kind, ToastKind::ConnectivitySuccess)),
        "expected ConnectivitySuccess toast, got {:?}",
        rt_on.state.gen_ui.toasts.items()
    );
}

#[test]
fn managed_mode_disables_header_remove_and_toggle_controls() {
    let guard = ConfigEnvGuard::new("managed");
    let mut rt = boot(
        guard.dir.clone(),
        text_cat("http://127.0.0.1:9/v1", true),
        (1110., 680.),
        true,
        false,
    );
    assert!(rt.find("cfg-models-readonly").is_some());
    click(&mut rt, "cfg-fetch-models");
    assert!(rt.state.gen_ui.saving.is_none());
    assert!(rt.state.gen_ui.toasts.items().is_empty());
    click(&mut rt, "cfg-add-model-open");
    assert!(rt.find("cfg-model-dialog").is_none());
    click(&mut rt, "model-remove-0");
    assert_eq!(rt.state.gen_ui.editor.as_ref().unwrap().profile.models.len(), 2);
    click(&mut rt, "model-toggle-0");
    assert!(rt.state.gen_ui.editor.as_ref().unwrap().profile.models[0].enabled);
    assert!(rt.state.gen_ui.saving.is_none());
    // Inspect still works in managed mode
    click(&mut rt, "model-edit-0");
    assert!(rt.find("cfg-model-dialog").is_some());

    // Invalid config (`services.issue.is_some()`) disables model-test and rejects test_model()
    let mut issue_cat = text_cat("http://127.0.0.1:9/v1", true);
    issue_cat.issue = Some("配置文件格式有误".into());
    let mut studio = Studio::home(guard.dir.clone());
    studio.session.services = issue_cat;
    studio.open_settings(SettingsSection::TextModels);
    let mut rt_issue = Runtime::new(
        studio,
        |s: &Studio, cx: &mut rune::Cx<Studio>| {
            let base = view(s, cx);
            let [_, _, w, h] = cx.visible_viewport();
            rune::el().size(w, h).child(base).child(
                rune::el()
                    .key("issue-test-probe")
                    .size(6., 6.)
                    .absolute(0., 0.)
                    .hit()
                    .on_press(|s: &mut Studio, tx: &mut rune::Tx| {
                        s.test_model("vision-chat", tx);
                    }),
            )
        },
        (1110., 680.),
        Env::new(true, 1.),
    );
    for _ in 0..4 {
        rt_issue.frame(0.05);
    }
    click(&mut rt_issue, "model-test-0");
    assert!(rt_issue.state.gen_ui.saving.is_none());
    assert!(rt_issue.state.gen_ui.toasts.items().is_empty());
    // Direct call to test_model also refuses and emits an Error toast.
    click(&mut rt_issue, "issue-test-probe");
    assert!(rt_issue.state.gen_ui.saving.is_none());
    assert!(
        rt_issue.state.gen_ui.toasts.items().iter().any(|t| {
            matches!(t.kind, ToastKind::Error)
                && t.message == "服务配置文件无效，请修复后再测试连接"
        }),
        "expected invalid-config error toast, got {:?}",
        rt_issue.state.gen_ui.toasts.items()
    );

    // Long label + all 3 badges stay strictly contained at 840x560 (accounts for both row gaps).
    let mut long_cat = text_cat("http://127.0.0.1:9/v1", true);
    let mut p = long_cat.profiles()[0].clone();
    p.models[0].label = "超长模型显示名称-LongVisionModelName-用于验证窄屏不越界".into();
    long_cat = Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults: Default::default(),
    })
    .unwrap();
    let rt_long = boot(guard.dir.clone(), long_cat, (840., 560.), false, false);
    for k in [
        "model-label-0",
        "model-ctx-0",
        "model-badge-0",
        "model-default-badge-0",
        "model-test-0",
        "model-edit-0",
        "model-remove-0",
        "model-toggle-0",
    ] {
        assert_inside(&rt_long, k, "cfg-model-row-0");
    }
    assert_no_overlap(
        rect_of(&rt_long, "model-default-badge-0"),
        rect_of(&rt_long, "model-test-0"),
        "long row default badge vs test",
    );

    // Calling test_model for a removed model ID emits `"模型已移除"` without starting a probe.
    let mut studio_rm = Studio::home(guard.dir.clone());
    studio_rm.session.services = text_cat("http://127.0.0.1:9/v1", true);
    studio_rm.open_settings(SettingsSection::TextModels);
    let mut rt_rm = Runtime::new(
        studio_rm,
        |s: &Studio, cx: &mut rune::Cx<Studio>| {
            let base = view(s, cx);
            let [_, _, w, h] = cx.visible_viewport();
            rune::el().size(w, h).child(base).child(
                rune::el()
                    .key("rm-test-probe")
                    .size(6., 6.)
                    .absolute(0., 0.)
                    .hit()
                    .on_press(|s: &mut Studio, tx: &mut rune::Tx| {
                        s.test_model("deleted-model-id", tx);
                    }),
            )
        },
        (1110., 680.),
        Env::new(true, 1.),
    );
    for _ in 0..4 {
        rt_rm.frame(0.05);
    }
    click(&mut rt_rm, "rm-test-probe");
    assert!(rt_rm.state.gen_ui.saving.is_none());
    assert!(
        rt_rm
            .state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| matches!(t.kind, ToastKind::Error) && t.message == "模型已移除"),
        "expected removed-model error toast, got {:?}",
        rt_rm.state.gen_ui.toasts.items()
    );
}
