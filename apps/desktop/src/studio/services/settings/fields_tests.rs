//! Focused tests for Task 5: refined input primitives, editable Base URL & API Format,
//! single API Key input with eye/clear/legacy note, driver-required protocol cards,
//! bottom collapsible "高级设置", and inline validation errors.
use super::super::{Field, SettingsSection, Studio};
use super::state_tests::env_lock;
use crate::studio::view;
use paida_generation::{
    Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, Profile, Settings,
};
use paida_ui::tokens::Appearance;
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime, TextEdit};
use std::{
    fs,
    path::PathBuf,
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
            "paida-settings-fields-{tag}-{}-{nanos}",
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
            .key("fields-test-tick")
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
    studio.open_settings(SettingsSection::Providers);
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

fn assert_fully_visible(rt: &Runtime<Studio>, key: &str, size: (f32, f32)) {
    let [x, y, w, h] = rect_of(rt, key);
    assert!(
        x >= 0. && y >= 0. && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
        "{key} clipped at {size:?}: [{x}, {y}, {w}, {h}]"
    );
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
        click(rt, "fields-test-tick");
        if rt.state.gen_ui.saving.is_none() {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out waiting for background save");
}

fn preset_cat(cred: Option<Credential>) -> Catalogue {
    let mut p = Profile::new(Driver::Openai, "openai-preset-1".into());
    p.name = "OpenAI 官方".into();
    p.preset_id = Some("openai-chat".into());
    p.base_url = "https://api.example.com/v1".into();
    p.credential = cred;
    p.capabilities = vec![Capability::Chat];
    p.models = vec![ModelEntry::new("gpt-synth".into(), ModelModality::Text)];
    Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults: Default::default(),
    })
    .unwrap()
}

#[test]
fn openai_default_view_is_minimal_and_has_no_auth_tabs_or_driver_card() {
    let guard = ConfigEnvGuard::new("minimal");
    for (size, dark) in [((840., 560.), false), ((1370., 932.), true)] {
        let mut rt = boot(guard.dir.clone(), preset_cat(None), size, false, dark);
        for key in [
            "cfg-address",
            "cfg-driver-select",
            "cfg-secret-wrap",
            "cfg-secret",
            "cfg-secret-toggle",
            "cfg-slot-models",
        ] {
            assert_fully_visible(&rt, key, size);
        }
        assert!(rt.find("auth-0").is_none());
        assert!(rt.find("cfg-auth-modes").is_none());
        assert!(rt.find("cfg-driver-section").is_none());
        assert!(rt.find("cfg-meta-section").is_none());
        assert!(rt.find("cfg-advanced-section").is_none());
        assert!(rt.find("cfg-secret-clear").is_none());

        assert!((rect_of(&rt, "cfg-driver-select")[3] - 32.).abs() < 0.5);
        assert!((rect_of(&rt, "cfg-secret-wrap")[3] - 34.).abs() < 0.5);

        scroll_card_to(&mut rt, "cfg-advanced-toggle");
        assert_fully_visible(&rt, "cfg-advanced-toggle", size);

        // Overflow menu no longer carries the temporary cfg-advanced-open bridge.
        click(&mut rt, "cfg-more");
        assert_fully_visible(&rt, "cfg-overflow-menu", size);
        assert!(rt.find("cfg-advanced-open").is_none());
        assert!(rt.find("cfg-rename").is_some());
        assert!(rt.find("cfg-default").is_some());
        assert!(rt.find("cfg-test-menu").is_some());
        assert!(rt.find("cfg-delete").is_some());
    }
}

#[test]
fn single_api_key_eye_toggle_clear_autosave_and_legacy_env_note() {
    let guard = ConfigEnvGuard::new("apikey");
    // 1. Legacy env credential displays note, typing hides note and sets save password.
    let mut rt = boot(
        guard.dir.clone(),
        preset_cat(Some(Credential::Env("PAIDA_LEGACY_TEST_VAR".into()))),
        (1110., 680.),
        false,
        false,
    );
    assert_fully_visible(&rt, "cfg-secret-legacy-note", (1110., 680.));
    assert_fully_visible(&rt, "cfg-secret-clear", (1110., 680.));
    assert!(!rt.state.gen_ui.editor.as_ref().unwrap().password.is_revealed());
    click(&mut rt, "cfg-secret-toggle");
    assert!(rt.state.gen_ui.editor.as_ref().unwrap().password.is_revealed());
    click(&mut rt, "cfg-secret-toggle");
    assert!(!rt.state.gen_ui.editor.as_ref().unwrap().password.is_revealed());

    click(&mut rt, "cfg-secret");
    rt.key(KeyEvent {
        key: Key::Text("sk-synth-1".into()),
        mods: Mods::default(),
    });
    rt.frame(0.02);
    assert!(rt.find("cfg-secret-legacy-note").is_none());
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .resolve_save_password()
            .is_some()
    );

    // 2. Clicking "清除" on a saved credential clears it and triggers autosave.
    let mut rt2 = boot(
        guard.dir.clone(),
        preset_cat(Some(Credential::Env("PAIDA_LEGACY_CLEAR_VAR".into()))),
        (1110., 680.),
        false,
        true,
    );
    assert_fully_visible(&rt2, "cfg-secret-clear", (1110., 680.));
    click(&mut rt2, "cfg-secret-clear");
    wait_for_idle(&mut rt2, Duration::from_secs(3));
    assert!(rt2.state.session.services.profiles()[0].credential.is_none());
    assert!(rt2.find("cfg-secret-clear").is_none());
}

#[test]
fn preset_base_url_and_driver_editable_while_managed_locks_fields() {
    let guard = ConfigEnvGuard::new("managed");
    // Editable preset opens crisp 28px driver menu rows.
    let mut rt = boot(guard.dir.clone(), preset_cat(None), (1110., 680.), false, false);
    click(&mut rt, "cfg-address");
    rt.ime(Ime::Commit("/extra".into()));
    rt.frame(0.02);
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .value(Field::Address)
            .ends_with("/extra")
    );
    click(&mut rt, "cfg-driver-select");
    assert_fully_visible(&rt, "driver-menu", (1110., 680.));
    assert!((rect_of(&rt, "driver-0")[3] - 28.).abs() < 0.5);

    // Managed mode locks Base URL, API Format, and API Key.
    let mut rt_m = boot(guard.dir.clone(), preset_cat(None), (1110., 680.), true, true);
    assert_fully_visible(&rt_m, "cfg-address", (1110., 680.));
    assert_fully_visible(&rt_m, "cfg-driver-select", (1110., 680.));
    assert_fully_visible(&rt_m, "cfg-secret", (1110., 680.));
    click(&mut rt_m, "cfg-driver-select");
    assert!(rt_m.find("driver-menu").is_none());
    assert!(rt_m.find("cfg-secret-toggle").is_none());
}

#[test]
fn driver_switch_renders_driver_card_directly_below_api_key() {
    let guard = ConfigEnvGuard::new("driver-switch");
    let mut rt = boot(guard.dir.clone(), preset_cat(None), (1110., 680.), false, false);
    assert!(rt.find("cfg-driver-section").is_none());

    // Custom HTTP (driver-3)
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-3");
    assert_fully_visible(&rt, "cfg-driver-section", (1110., 680.));
    let key_bottom = rect_of(&rt, "cfg-key-block")[1] + rect_of(&rt, "cfg-key-block")[3];
    let card_top = rect_of(&rt, "cfg-driver-section")[1];
    assert!(card_top >= key_bottom - 0.5);
    for k in ["cfg-post", "cfg-poll", "cfg-body", "cfg-result-url", "cfg-result-b64"] {
        scroll_card_to(&mut rt, k);
        assert_fully_visible(&rt, k, (1110., 680.));
    }

    // ComfyUI (driver-4)
    scroll_card_to(&mut rt, "cfg-driver-select");
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-4");
    assert!(rt.find("cfg-driver-section").is_some());
    for k in ["load-mapping", "cfg-prompt", "cfg-seed", "cfg-image", "cfg-mask", "cfg-output"] {
        scroll_card_to(&mut rt, k);
        assert_fully_visible(&rt, k, (1110., 680.));
    }

    // Plugin (driver-6)
    scroll_card_to(&mut rt, "cfg-driver-select");
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-6");
    assert!(rt.find("cfg-driver-section").is_some());
    scroll_card_to(&mut rt, "cfg-plugin-import");
    assert_fully_visible(&rt, "cfg-plugin-import", (1110., 680.));

    // Back to Tela (driver-5) removes cfg-driver-section
    scroll_card_to(&mut rt, "cfg-driver-select");
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-5");
    assert!(rt.find("cfg-driver-section").is_none());
}

#[test]
fn advanced_collapse_toggles_fields_caps_and_header_chips_with_autosave() {
    let guard = ConfigEnvGuard::new("advanced");
    let mut rt = boot(guard.dir.clone(), preset_cat(None), (1110., 680.), false, true);
    assert!(rt.find("cfg-advanced-section").is_none());

    scroll_card_to(&mut rt, "cfg-advanced-toggle");
    click(&mut rt, "cfg-advanced-toggle");
    assert!(rt.find("cfg-advanced-section").is_some());
    for k in [
        "header-0",
        "header-1",
        "header-2",
        "cfg-auth-header",
        "cfg-origins",
        "cfg-width",
        "cfg-height",
        "cfg-seconds",
        "cfg-limit",
        "cfg-options",
        "cap-0",
        "cfg-footer-note",
    ] {
        scroll_card_to(&mut rt, k);
        assert_fully_visible(&rt, k, (1110., 680.));
    }

    // Header preset chip sets auth header and autosaves.
    scroll_card_to(&mut rt, "header-1");
    click(&mut rt, "header-1");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(
        rt.state.session.services.profiles()[0].auth_header,
        "X-API-Key"
    );

    // Capability chips are disabled when models list is non-empty (no save-and-revert loop).
    scroll_card_to(&mut rt, "cap-5");
    let before_caps = rt.state.gen_ui.editor.as_ref().unwrap().profile.capabilities.clone();
    click(&mut rt, "cap-5");
    assert!(rt.state.gen_ui.saving.is_none());
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().profile.capabilities,
        before_caps
    );

    // Capability checkbox toggles and autosaves (same-modality capability on model-less profile).
    let mut cap_p = Profile::new(Driver::Openai, "cap-only-1".into());
    cap_p.name = "默认能力服务".into();
    cap_p.base_url = "https://cap.example.com/v1".into();
    cap_p.capabilities = vec![Capability::Image];
    let cap_cat = Catalogue::new(Settings {
        version: 1,
        services: vec![cap_p],
        defaults: Default::default(),
    })
    .unwrap();
    let mut rt_cap = boot(guard.dir.clone(), cap_cat, (1110., 680.), false, false);
    scroll_card_to(&mut rt_cap, "cfg-advanced-toggle");
    click(&mut rt_cap, "cfg-advanced-toggle");
    scroll_card_to(&mut rt_cap, "cap-5");
    let had_cap5 = rt_cap.state.session.services.profiles()[0]
        .capabilities
        .contains(&Capability::ALL[5]);
    click(&mut rt_cap, "cap-5");
    wait_for_idle(&mut rt_cap, Duration::from_secs(3));
    let has_cap5 = rt_cap.state.session.services.profiles()[0]
        .capabilities
        .contains(&Capability::ALL[5]);
    assert_ne!(had_cap5, has_cap5);

    // Collapse hides cfg-advanced-section again.
    scroll_card_to(&mut rt, "cfg-advanced-toggle");
    click(&mut rt, "cfg-advanced-toggle");
    assert!(rt.find("cfg-advanced-section").is_none());
}

#[test]
fn inline_field_errors_render_for_address_and_api_key() {
    let guard = ConfigEnvGuard::new("errors");
    let mut rt = boot(
        guard.dir.clone(),
        preset_cat(Some(Credential::Env("PAIDA_ERR_TEST_VAR".into()))),
        (1110., 680.),
        false,
        false,
    );
    let ed = rt.state.gen_ui.editor.as_mut().unwrap();
    ed.fields[Field::Address as usize] = TextEdit::new("https://api.example.com/v1");
    ed.field_errors
        .insert(Field::Address, "更改服务地址后请重新填写或清除 API Key".into());
    ed.field_errors.insert(Field::Key, "密钥格式无效".into());
    rt.invalidate();
    rt.frame(0.05);

    assert_fully_visible(&rt, "cfg-address-error", (1110., 680.));
    assert!(rt.find("cfg-endpoint-banner").is_none());
    assert_fully_visible(&rt, "cfg-secret-error", (1110., 680.));
    assert!(rt.find("cfg-secret-legacy-note").is_none());

    // Registry issue banner is surfaced at top even while 高级设置 is collapsed.
    let mut issue_cat = preset_cat(None);
    issue_cat.issue = Some("配置文件格式有误，已进入只读模式".into());
    let rt_issue = boot(guard.dir.clone(), issue_cat, (1110., 680.), false, false);
    assert!(!rt_issue.state.gen_ui.editor.as_ref().unwrap().show_advanced);
    assert_fully_visible(&rt_issue, "cfg-issue-banner", (1110., 680.));
    assert!(rt_issue.find("cfg-managed-banner").is_none());
}

#[test]
fn driver_switch_preserves_state_autosaves_encoding_and_skips_incomplete_comfyui_toast() {
    use super::toast::ToastKind;
    use paida_generation::Encoding;

    let guard = ConfigEnvGuard::new("switch-persist");
    let mut rt = boot(
        guard.dir.clone(),
        preset_cat(Some(Credential::Env("PAIDA_LEGACY_SWITCH_VAR".into()))),
        (1110., 680.),
        false,
        false,
    );
    assert_eq!(rt.state.session.services.profiles()[0].driver, Driver::Openai);
    assert!(rt.state.session.services.profiles()[0].enabled);

    // 0. OpenAI Chat -> OpenAI Responses -> Anthropic Messages syncs protocol, header, and autosaves.
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-1");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(
        rt.state.session.services.profiles()[0].chat_protocol,
        Some(paida_generation::chat::ChatProtocol::Responses)
    );
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-2");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    let saved_ant = &rt.state.session.services.profiles()[0];
    assert_eq!(
        saved_ant.chat_protocol,
        Some(paida_generation::chat::ChatProtocol::AnthropicMessages)
    );
    assert!(saved_ant.auth_header.eq_ignore_ascii_case("x-api-key"));
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-0");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(
        rt.state.session.services.profiles()[0]
            .auth_header
            .eq_ignore_ascii_case("authorization")
    );

    // 1. Openai -> Tela (driver-5) preserves credential/models/enabled and autosaves.
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-5");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    let saved_tela = &rt.state.session.services.profiles()[0];
    assert_eq!(saved_tela.driver, Driver::Tela);
    assert!(saved_tela.enabled);
    assert_eq!(saved_tela.models.len(), 1);
    assert_eq!(saved_tela.models[0].id, "gpt-synth");
    assert!(matches!(
        saved_tela.credential.as_ref(),
        Some(Credential::Env(v)) if v == "PAIDA_LEGACY_SWITCH_VAR"
    ));

    // 2. Tela -> Custom (driver-3) initializes valid HttpMapping, preserves state, and autosaves.
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-3");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    let saved_custom = &rt.state.session.services.profiles()[0];
    assert_eq!(saved_custom.driver, Driver::Custom);
    assert!(saved_custom.enabled);
    assert_eq!(saved_custom.models.len(), 1);
    assert!(matches!(
        saved_custom.credential.as_ref(),
        Some(Credential::Env(v)) if v == "PAIDA_LEGACY_SWITCH_VAR"
    ));
    assert!(matches!(
        saved_custom.http.as_ref().unwrap().encoding,
        Encoding::Json
    ));

    // 3. Toggling Custom HTTP encoding ("表单") marks dirty and persists Multipart to disk.
    scroll_card_to(&mut rt, "format-1");
    click(&mut rt, "format-1");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(matches!(
        rt.state.session.services.profiles()[0]
            .http
            .as_ref()
            .unwrap()
            .encoding,
        Encoding::Multipart
    ));
    let disk_json = fs::read_to_string(guard.dir.join("generation.json")).unwrap();
    assert!(
        disk_json.contains("multipart"),
        "expected persisted multipart encoding in generation.json, got: {disk_json}"
    );

    // 4. Switching to Comfyui (driver-4) without workflow skips premature autosave and emits no Error toast.
    scroll_card_to(&mut rt, "cfg-driver-select");
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-4");
    assert!(rt.state.gen_ui.saving.is_none());
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().profile.driver,
        Driver::Comfyui
    );
    assert!(
        !rt.state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| t.kind == ToastKind::Error),
        "unexpected error toast on incomplete ComfyUI switch: {:?}",
        rt.state.gen_ui.toasts.items()
    );
    assert_eq!(
        rt.state.session.services.profiles()[0].driver,
        Driver::Custom
    );
}
