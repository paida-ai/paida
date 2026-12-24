//! Dedicated regression tests verifying clean separation between
//! 「文本模型」 (1:1 ZCode) and 「媒体模型」 in Settings.
use super::super::{Field, Form, SettingsSection, Studio};
use crate::studio::view;
use paida_generation::{
    Capability, Catalogue, Driver, ModelEntry, ModelModality, Profile, ProviderKind, Settings,
};
use rune::{Env, Runtime, TextEdit};
use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, MutexGuard, OnceLock},
    thread,
    time::{Duration, Instant},
};

fn env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

struct ConfigEnvGuard {
    _guard: MutexGuard<'static, ()>,
    prev: Option<String>,
    dir: PathBuf,
}

impl ConfigEnvGuard {
    fn new(tag: &str) -> Self {
        let guard = env_lock().lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "paida-split-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let prev = std::env::var("PAIDA_GENERATION_CONFIG").ok();
        unsafe {
            std::env::set_var("PAIDA_GENERATION_CONFIG", dir.join("generation.json"));
        }
        Self {
            _guard: guard,
            prev,
            dir,
        }
    }
}

impl Drop for ConfigEnvGuard {
    fn drop(&mut self) {
        unsafe {
            match self.prev.take() {
                Some(v) => std::env::set_var("PAIDA_GENERATION_CONFIG", v),
                None => std::env::remove_var("PAIDA_GENERATION_CONFIG"),
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn split_view(s: &Studio, cx: &mut rune::Cx<Studio>) -> rune::El {
    let base = view(s, cx);
    let [_, _, w, h] = cx.visible_viewport();
    rune::el().size(w, h).child(base).child(
        rune::el()
            .key("split-test-tick")
            .size(6., 6.)
            .absolute(0., 0.)
            .hit()
            .on_press(|s: &mut Studio, tx: &mut rune::Tx| {
                s.services_tick(tx);
            }),
    )
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing key {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

fn wait_for_idle(rt: &mut Runtime<Studio>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        click(rt, "split-test-tick");
        if rt.state.gen_ui.saving.is_none() {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out waiting for background save");
}

fn split_catalogue() -> Catalogue {
    let mut text = Profile::new(Driver::Openai, "text-1".into());
    text.kind = Some(ProviderKind::Text);
    text.name = "DeepSeek 对话".into();
    text.base_url = "https://api.deepseek.com/v1".into();
    text.capabilities = vec![Capability::Chat];
    text.models = vec![ModelEntry::new("deepseek-chat".into(), ModelModality::Text)];

    let mut media_oa = Profile::new(Driver::Openai, "media-1".into());
    media_oa.kind = Some(ProviderKind::Media);
    media_oa.name = "OpenAI 生图".into();
    media_oa.base_url = "https://api.openai.com/v1".into();
    media_oa.capabilities = vec![Capability::Image];
    media_oa.models = vec![ModelEntry::new("gpt-image-1".into(), ModelModality::Image)];

    let mut media_tela = Profile::new(Driver::Tela, "media-tela".into());
    media_tela.kind = Some(ProviderKind::Media);
    media_tela.name = "Tela 媒体".into();
    media_tela.base_url = "http://127.0.0.1:8765".into();
    media_tela.capabilities = vec![Capability::Image, Capability::Video];

    Catalogue::new(Settings {
        version: 1,
        services: vec![text, media_oa, media_tela],
        defaults: Default::default(),
    })
    .unwrap()
}

#[test]
fn sidebar_splits_text_and_media_models_with_strict_domain_isolation() {
    let guard = ConfigEnvGuard::new("isolation");
    let mut studio = Studio::home(guard.dir.clone());
    studio.session.services = split_catalogue();
    studio.open_settings(SettingsSection::TextModels);
    let mut rt = Runtime::new(studio, split_view, (1280., 800.), Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }

    // 1. Left sidebar renders both Text and Media entries and drops legacy settings-providers.
    assert!(rt.find("settings-text-models").is_some());
    assert!(rt.find("settings-media-models").is_some());
    assert!(rt.find("settings-providers").is_none());

    // 2. Text Models isolates text providers, 3 chat API formats, ZCode modal, and header-only advanced.
    assert!(rt.find("service-entry-0").is_some());
    assert!(rt.find("service-entry-1").is_none(), "media providers must not appear in Text Models");
    click(&mut rt, "cfg-driver-select");
    assert!(rt.find("driver-0").is_some());
    assert!(rt.find("driver-1").is_some());
    assert!(rt.find("driver-2").is_some());
    assert!(rt.find("driver-3").is_none(), "Text Models has only 3 chat API formats");
    click(&mut rt, "cfg-driver-select");

    click(&mut rt, "cfg-add-model-open");
    assert!(rt.find("cfg-model-dialog").is_some());
    assert!(rt.find("cfg-model-mod-0").is_none(), "Text model modal omits 4-way modality bar");
    assert!(rt.find("cfg-model-ctx").is_some());
    assert!(rt.find("cfg-model-max-out").is_some());
    assert!(rt.find("cfg-model-vision").is_some());
    assert!(rt.find("cfg-model-tools").is_some());
    click(&mut rt, "cfg-model-cancel");

    click(&mut rt, "cfg-advanced-toggle");
    assert!(rt.find("cfg-auth-header").is_some());
    for absent in ["cfg-origins", "cfg-width", "cfg-options", "cfg-cap-grid"] {
        assert!(rt.find(absent).is_none(), "Text advanced must omit {absent}");
    }

    // 3. Switch to Media Models: 2 media providers, 5 media drivers, 3-tab model modal, conditional fallback.
    click(&mut rt, "settings-media-models");
    assert_eq!(rt.state.shell.settings_section, SettingsSection::MediaModels);
    assert!(rt.find("service-entry-0").is_some());
    assert!(rt.find("service-entry-1").is_some());
    assert!(rt.find("service-entry-2").is_none(), "text provider must not appear in Media Models");

    click(&mut rt, "cfg-driver-select");
    for i in 0..5 {
        assert!(rt.find(&format!("driver-{i}")).is_some(), "missing media driver-{i}");
    }
    assert!(rt.find("driver-5").is_none(), "Media Models has only 5 media drivers");
    click(&mut rt, "cfg-driver-select");

    click(&mut rt, "cfg-add-model-open");
    for i in 0..3 {
        assert!(rt.find(&format!("cfg-model-mod-{i}")).is_some(), "missing media modality {i}");
    }
    assert!(rt.find("cfg-model-mod-3").is_none(), "Media modal has only 3 modalities (no Text)");
    click(&mut rt, "cfg-model-cancel");

    // OpenAI media provider WITH models hides fallback dimensions & capabilities grid.
    click(&mut rt, "cfg-advanced-toggle");
    assert!(rt.find("cfg-origins").is_some());
    assert!(rt.find("cfg-options").is_some());
    assert!(rt.find("cfg-proto-defaults").is_none());
    assert!(rt.find("cfg-cap-grid").is_none());

    // Switching to model-less Tela provider reveals fallback dimensions & 11-item media capabilities.
    click(&mut rt, "service-entry-1");
    click(&mut rt, "cfg-advanced-toggle");
    assert!(rt.find("cfg-width").is_some());
    assert!(rt.find("cfg-cap-grid").is_some());
    assert!(rt.find("cap-10").is_some());
    assert!(rt.find("cap-11").is_none());
}

#[test]
fn section_switch_flushes_dirty_edit_and_blank_draft_auto_derives_name() {
    let guard = ConfigEnvGuard::new("flush-and-autoname");

    // 1. Dirty edit in TextModels flushes automatically when switching to MediaModels.
    let mut studio = Studio::home(guard.dir.clone());
    studio.session.services = split_catalogue();
    studio.open_settings(SettingsSection::TextModels);
    let mut rt = Runtime::new(studio, split_view, (1280., 800.), Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    rt.state.gen_ui.editor.as_mut().unwrap().fields[Field::Name as usize] =
        TextEdit::new("切换前自动保存的对话服务");
    click(&mut rt, "settings-media-models");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(rt.state.shell.settings_section, SettingsSection::MediaModels);
    assert_eq!(
        rt.state
            .session
            .services
            .profiles()
            .iter()
            .find(|p| p.id == "text-1")
            .unwrap()
            .name,
        "切换前自动保存的对话服务"
    );

    // 2. Blank custom text draft derives a clean provider name from Base URL when Name is left empty.
    let mut blank = Form::blank_for(ProviderKind::Text);
    blank.fields[Field::Address as usize] = TextEdit::new("https://open.bigmodel.cn/api/paas/v4");
    let built = blank.build().expect("blank draft with URL should auto-name and validate");
    assert_eq!(built.name, "open.bigmodel.cn");
    assert_eq!(built.kind, Some(ProviderKind::Text));
    assert_eq!(built.capabilities, vec![Capability::Chat]);
}

#[test]
fn deep_links_route_director_to_text_and_creation_to_media() {
    let guard = ConfigEnvGuard::new("deeplinks");
    let mut studio = Studio::home(guard.dir.clone());
    studio.session.services = Catalogue::default();
    let mut rt = Runtime::new(studio, split_view, (1280., 800.), Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }

    // Home "生成服务" button routes to MediaModels.
    click(&mut rt, "service-settings");
    assert_eq!(rt.state.shell.settings_section, SettingsSection::MediaModels);
    click(&mut rt, "settings-back");

    // Standalone image creation settings button routes to MediaModels.
    click(&mut rt, "nav-create-image");
    click(&mut rt, "create-settings-btn");
    assert_eq!(rt.state.shell.settings_section, SettingsSection::MediaModels);
    click(&mut rt, "settings-back");

    // Director open_settings routes to TextModels.
    rt.state.open_settings(SettingsSection::TextModels);
    rt.invalidate();
    rt.frame(0.02);
    assert_eq!(rt.state.shell.settings_section, SettingsSection::TextModels);
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().domain,
        ProviderKind::Text
    );
}
