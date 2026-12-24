//! Geometry and interaction tests for Task 7 modal dialogs:
//! 「选择要添加的模型」 (`cfg-catalog-dialog`) and 「添加 / 编辑模型」 (`cfg-model-dialog`)
//! across Day/Night appearances and 840x560 / 1370x932 viewports.
use super::super::{Field, Form, SettingsSection, Studio};
use super::state::CatalogModalState;
use super::state_tests::env_lock;
use super::toast::ToastKind;
use crate::studio::view;
use paida_generation::{
    AudioControl, Capability, CatalogModel, Catalogue, Driver, ModelEntry, ModelModality, Profile,
    Settings, TextModel, VideoProfile, chat::ChatProtocol,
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
    path: PathBuf,
}

impl ConfigEnvGuard {
    fn new(tag: &str) -> Self {
        let lock = env_lock();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "paida-dialogs-{tag}-{}-{}",
            std::process::id(),
            nanos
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
            path,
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
            .key("dialogs-test-tick")
            .size(6., 6.)
            .absolute(0., 0.)
            .hit()
            .on_press(|s: &mut Studio, tx: &mut rune::Tx| {
                s.services_tick(tx);
            }),
    )
}

fn base_cat(managed: bool) -> Catalogue {
    let mut text_p = Profile::new(Driver::Openai, "dlg-svc".into());
    text_p.kind = Some(paida_generation::ProviderKind::Text);
    text_p.name = "弹窗测试文本供应商".into();
    text_p.base_url = "https://gateway.example/v1".into();
    text_p.model = "existing-chat".into();

    let mut chat = ModelEntry::new("existing-chat".into(), ModelModality::Text);
    chat.label = "现有对话".into();
    chat.text_model = Some(TextModel {
        protocol: ChatProtocol::ChatCompletions,
        supports_vision: true,
        supports_tools: false,
        context_window: Some(128_000),
        max_output_tokens: Some(4096),
    });
    text_p.models = vec![chat];
    text_p.sync_capabilities_from_models();

    let mut media_p = Profile::new(Driver::Openai, "dlg-media".into());
    media_p.kind = Some(paida_generation::ProviderKind::Media);
    media_p.name = "弹窗测试媒体供应商".into();
    media_p.base_url = "https://media.example/v1".into();

    let mut img = ModelEntry::new("existing-img".into(), ModelModality::Image);
    img.label = "现有图像".into();

    let mut vid = ModelEntry::new("existing-vid".into(), ModelModality::Video);
    vid.label = "现有视频".into();
    vid.capabilities = vec![Capability::Video, Capability::ImageToVideo];
    vid.audio_control = AudioControl::Toggle;
    vid.video_profiles = vec![VideoProfile {
        seconds: 5,
        resolution: "1080p".into(),
        aspect_ratios: vec!["16:9".into(), "9:16".into()],
    }];

    media_p.models = vec![img, vid];
    media_p.sync_capabilities_from_models();
    let mut cat = Catalogue::new(Settings {
        version: 1,
        services: vec![text_p, media_p],
        defaults: Default::default(),
    })
    .unwrap();
    cat.managed = managed;
    cat
}

fn boot_section(
    dir: PathBuf,
    cat: Catalogue,
    section: SettingsSection,
    size: (f32, f32),
    dark: bool,
) -> Runtime<Studio> {
    let mut studio = Studio::home(dir);
    studio.session.services = cat;
    studio.shell.appearance = if dark {
        Appearance::Night
    } else {
        Appearance::Day
    };
    studio.open_settings(section);
    let mut rt = Runtime::new(studio, test_view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    rt
}

fn boot(dir: PathBuf, cat: Catalogue, size: (f32, f32), dark: bool) -> Runtime<Studio> {
    boot_section(dir, cat, SettingsSection::TextModels, size, dark)
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing key {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

fn press_esc(rt: &mut Runtime<Studio>) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.02);
}

fn rect_of(rt: &Runtime<Studio>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("not presented: {key}"))
        .0
}

fn assert_fully_visible(rt: &Runtime<Studio>, key: &str, size: (f32, f32)) {
    let r = rect_of(rt, key);
    assert!(
        r[0] >= 0. && r[1] >= 0. && r[0] + r[2] <= size.0 + 0.5 && r[1] + r[3] <= size.1 + 0.5,
        "{key} clipped at {size:?}: {r:?}"
    );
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

fn wait_for_idle(rt: &mut Runtime<Studio>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        click(rt, "dialogs-test-tick");
        if rt.state.gen_ui.saving.is_none() {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out waiting for background save");
}

fn sample_catalog_models() -> Vec<CatalogModel> {
    vec![
        CatalogModel {
            id: "existing-chat".into(),
            display_name: Some("现有对话".into()),
            owned_by: None,
            discovered: None,
        },
        CatalogModel {
            id: "alpha-flash".into(),
            display_name: Some("Alpha 快速版".into()),
            owned_by: None,
            discovered: None,
        },
        CatalogModel {
            id: "beta-pro".into(),
            display_name: Some("Beta 专业版".into()),
            owned_by: None,
            discovered: None,
        },
        CatalogModel {
            id: "gamma-lite".into(),
            display_name: Some("Gamma 轻量版".into()),
            owned_by: None,
            discovered: None,
        },
    ]
}

#[test]
fn catalog_dialog_filters_checks_commits_cancels_and_fits_viewports() {
    let guard = ConfigEnvGuard::new("catalog");
    for (size, dark) in [
        ((840., 560.), false),
        ((840., 560.), true),
        ((1370., 932.), false),
        ((1370., 932.), true),
    ] {
        let mut rt = boot(guard.dir.clone(), base_cat(false), size, dark);
        {
            let ed = rt.state.gen_ui.editor.as_mut().unwrap();
            ed.catalog_modal = Some(CatalogModalState::from_catalog(
                &ed.profile.models,
                sample_catalog_models(),
            ));
        }
        rt.invalidate();
        rt.frame(0.02);

        for k in [
            "cfg-catalog-scrim",
            "cfg-catalog-dialog",
            "cfg-catalog-close",
            "cfg-catalog-search",
            "cfg-catalog-scroll",
            "cfg-catalog-row-0",
            "cfg-catalog-added-0",
            "cfg-catalog-count",
            "cfg-catalog-cancel",
            "cfg-catalog-confirm",
        ] {
            assert_fully_visible(&rt, k, size);
            if k != "cfg-catalog-scrim" {
                assert_inside(&rt, k, "cfg-catalog-dialog");
            }
        }
        // Full-window scrim covers the entire Settings window including left sidebar.
        let scrim = rect_of(&rt, "cfg-catalog-scrim");
        assert!(scrim[0].abs() < 0.5 && scrim[1].abs() < 0.5);
        assert!((scrim[2] - size.0).abs() < 0.5 && (scrim[3] - size.1).abs() < 0.5);
        assert_inside(&rt, "cfg-catalog-added-0", "cfg-catalog-row-0");
        assert_no_overlap(
            rect_of(&rt, "cfg-catalog-cancel"),
            rect_of(&rt, "cfg-catalog-confirm"),
            "catalog footer buttons",
        );
        assert_no_overlap(
            rect_of(&rt, "cfg-catalog-count"),
            rect_of(&rt, "cfg-catalog-cancel"),
            "catalog count vs cancel",
        );
        // Toasts stay hidden while dialog is open.
        assert!(rt.find("cfg-toasts").is_none());

        // Already-added row cannot be toggled; confirm stays disabled at 0 selected.
        click(&mut rt, "cfg-catalog-row-0");
        assert_eq!(
            rt.state
                .gen_ui
                .editor
                .as_ref()
                .unwrap()
                .catalog_modal
                .as_ref()
                .unwrap()
                .selected_count(),
            0
        );
        click(&mut rt, "cfg-catalog-confirm");
        assert!(rt.find("cfg-catalog-dialog").is_some());

        // Cancel via Escape closes dialog without closing Settings.
        press_esc(&mut rt);
        assert!(rt.find("cfg-catalog-dialog").is_none());
        assert!(rt.find("settings-view").is_some());
        assert_eq!(
            rt.state.gen_ui.editor.as_ref().unwrap().profile.models.len(),
            1
        );
    }

    // Scrim click over left settings sidebar dismisses modal without switching away.
    let mut rt_scrim = boot(guard.dir.clone(), base_cat(false), (1110., 680.), false);
    {
        let ed = rt_scrim.state.gen_ui.editor.as_mut().unwrap();
        ed.catalog_modal = Some(CatalogModalState::from_catalog(
            &ed.profile.models,
            sample_catalog_models(),
        ));
    }
    rt_scrim.invalidate();
    rt_scrim.frame(0.02);
    let side = rect_of(&rt_scrim, "settings-sidebar");
    let sx = side[0] + 40.;
    let sy = side[1] + 200.;
    rt_scrim.pointer_move(sx, sy);
    rt_scrim.pointer_down(sx, sy);
    rt_scrim.pointer_up(sx, sy);
    rt_scrim.frame(0.02);
    assert!(rt_scrim.find("cfg-catalog-dialog").is_none());
    assert!(rt_scrim.find("settings-view").is_some());
    assert_eq!(
        rt_scrim.state.shell.settings_section,
        SettingsSection::TextModels
    );

    // 12+ selected models keep footer confirm button & count strictly inside dialog bounds.
    let mut rt_many = boot(guard.dir.clone(), base_cat(false), (840., 560.), true);
    let many_models: Vec<CatalogModel> = (0..14)
        .map(|i| CatalogModel {
            id: format!("model-{i:02}"),
            display_name: Some(format!("模型 {i:02}")),
            owned_by: None,
            discovered: None,
        })
        .collect();
    {
        let ed = rt_many.state.gen_ui.editor.as_mut().unwrap();
        let mut cm = CatalogModalState::from_catalog(&ed.profile.models, many_models);
        for i in 0..12 {
            cm.toggle(&format!("model-{i:02}"));
        }
        ed.catalog_modal = Some(cm);
    }
    rt_many.invalidate();
    rt_many.frame(0.02);
    assert_inside(&rt_many, "cfg-catalog-confirm", "cfg-catalog-dialog");
    assert_inside(&rt_many, "cfg-catalog-count", "cfg-catalog-dialog");
    assert_no_overlap(
        rect_of(&rt_many, "cfg-catalog-cancel"),
        rect_of(&rt_many, "cfg-catalog-confirm"),
        "many selected footer buttons",
    );
    assert_no_overlap(
        rect_of(&rt_many, "cfg-catalog-count"),
        rect_of(&rt_many, "cfg-catalog-cancel"),
        "many selected count vs cancel",
    );

    // Full search + select 2 + commit + autosave + toast check.
    let mut rt = boot(guard.dir.clone(), base_cat(false), (1110., 680.), true);
    {
        let ed = rt.state.gen_ui.editor.as_mut().unwrap();
        ed.catalog_modal = Some(CatalogModalState::from_catalog(
            &ed.profile.models,
            sample_catalog_models(),
        ));
    }
    rt.invalidate();
    rt.frame(0.02);

    // Search by display name filters down to 1 result.
    click(&mut rt, "cfg-catalog-search");
    rt.ime(Ime::Commit("快速".into()));
    rt.frame(0.02);
    assert_eq!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .catalog_modal
            .as_ref()
            .unwrap()
            .filtered()
            .len(),
        1
    );
    click(&mut rt, "cfg-catalog-row-0");

    // Clear search and select a second row by ID filter.
    rt.state
        .gen_ui
        .editor
        .as_mut()
        .unwrap()
        .catalog_modal
        .as_mut()
        .unwrap()
        .query = TextEdit::new("beta");
    rt.invalidate();
    rt.frame(0.02);
    assert_eq!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .catalog_modal
            .as_ref()
            .unwrap()
            .filtered()
            .len(),
        1
    );
    click(&mut rt, "cfg-catalog-row-0");

    // Verify zero-match empty state renders cleanly without panic.
    rt.state
        .gen_ui
        .editor
        .as_mut()
        .unwrap()
        .catalog_modal
        .as_mut()
        .unwrap()
        .query = TextEdit::new("zzzz-none");
    rt.invalidate();
    rt.frame(0.02);
    assert!(rt.find("cfg-catalog-row-0").is_none());
    assert_eq!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .catalog_modal
            .as_ref()
            .unwrap()
            .selected_count(),
        2
    );

    // Confirm adds 2 models, closes dialog, autosaves, and emits `"已添加 2 个模型"`.
    click(&mut rt, "cfg-catalog-confirm");
    assert!(rt.find("cfg-catalog-dialog").is_none());
    wait_for_idle(&mut rt, Duration::from_secs(3));
    let saved = &rt.state.session.services.profiles()[0];
    assert_eq!(saved.models.len(), 3);
    assert!(saved.models.iter().any(|m| m.id == "alpha-flash"));
    assert!(saved.models.iter().any(|m| m.id == "beta-pro"));
    assert!(
        rt.state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| t.kind == ToastKind::Success && t.message == "已添加 2 个模型"),
        "expected toast 已添加 2 个模型, got {:?}",
        rt.state.gen_ui.toasts.items()
    );
}

#[test]
fn model_dialog_add_edit_duplicate_cancel_and_no_autosave_until_save() {
    let guard = ConfigEnvGuard::new("model-crud");
    let mut rt = boot(guard.dir.clone(), base_cat(false), (1110., 680.), false);

    // 1. Add mode rejects duplicate ID without closing or writing disk.
    click(&mut rt, "cfg-add-model-open");
    assert_fully_visible(&rt, "cfg-model-dialog", (1110., 680.));
    click(&mut rt, "cfg-model-id");
    rt.ime(Ime::Commit("existing-chat".into()));
    rt.frame(0.02);
    click(&mut rt, "cfg-model-save");
    assert_fully_visible(&rt, "cfg-model-error", (1110., 680.));
    assert!(!guard.path.exists());

    // Cancel discards without persisting.
    click(&mut rt, "cfg-model-cancel");
    assert!(rt.find("cfg-model-dialog").is_none());
    assert!(!guard.path.exists());

    // 2. Edit text model in TextModels: no modality bar or protocol buttons; edit vision/tools & reset_defaults.
    click(&mut rt, "model-edit-0");
    assert!(rt.find("cfg-model-mod-0").is_none());
    assert!(rt.find("cfg-model-proto-0").is_none());
    click(&mut rt, "cfg-model-tools");
    click(&mut rt, "cfg-model-vision");
    click(&mut rt, "cfg-model-ctx");
    rt.ime(Ime::Commit("64000".into()));
    rt.frame(0.02);
    click(&mut rt, "cfg-model-reset");
    {
        let m = rt
            .state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .model_modal
            .as_ref()
            .unwrap();
        assert_eq!(m.protocol, ChatProtocol::ChatCompletions);
        assert!(!m.supports_vision && !m.supports_tools);
        assert!(m.context_window_edit.text.is_empty());
    }
    click(&mut rt, "cfg-model-tools");
    click(&mut rt, "cfg-model-save");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    let tm = rt.state.session.services.profiles()[0].models[0]
        .text_model
        .as_ref()
        .unwrap();
    assert_eq!(tm.protocol, ChatProtocol::ChatCompletions);
    assert!(tm.supports_tools);

    // 3. Switch to MediaModels and add a new Audio model via 3-tab modality selector (mod-2 = Audio).
    click(&mut rt, "settings-media-models");
    click(&mut rt, "cfg-add-model-open");
    assert!(rt.find("cfg-model-mod-3").is_none());
    click(&mut rt, "cfg-model-id");
    rt.ime(Ime::Commit("voice-new".into()));
    rt.frame(0.02);
    click(&mut rt, "cfg-model-label");
    rt.ime(Ime::Commit("新配音".into()));
    rt.frame(0.02);
    click(&mut rt, "cfg-model-mod-2");
    assert!(rt.find("cfg-model-voices").is_some());
    click(&mut rt, "cfg-model-voices");
    rt.ime(Ime::Commit("bright, warm".into()));
    rt.frame(0.02);
    // Focus/blur inside dialog never triggers provider autosave.
    rt.state.gen_ui.editor.as_mut().unwrap().fields[Field::Address as usize].focused = true;
    assert!(!rt.state.gen_ui.editor.as_mut().unwrap().poll_blur());
    assert!(rt.state.gen_ui.saving.is_none());

    click(&mut rt, "cfg-model-save");
    assert!(rt.find("cfg-model-dialog").is_none());
    wait_for_idle(&mut rt, Duration::from_secs(3));
    let saved = rt
        .state
        .session
        .services
        .profiles()
        .iter()
        .find(|p| p.id == "dlg-media")
        .unwrap();
    let added = saved
        .models
        .iter()
        .find(|m| m.id == "voice-new")
        .expect("voice-new saved");
    assert_eq!(added.modality, ModelModality::Audio);
    assert_eq!(added.label, "新配音");
    assert_eq!(added.voices, vec!["bright", "warm"]);
}

#[test]
fn model_dialog_media_advanced_collapse_and_managed_readonly_fit_viewports() {
    let guard = ConfigEnvGuard::new("model-geo");
    for (size, dark) in [
        ((840., 560.), false),
        ((840., 560.), true),
        ((1370., 932.), false),
        ((1370., 932.), true),
    ] {
        // Editable video model in MediaModels: 3-tab modality bar, advanced collapsed by default.
        let mut rt = boot_section(
            guard.dir.clone(),
            base_cat(false),
            SettingsSection::MediaModels,
            size,
            dark,
        );
        click(&mut rt, "model-edit-1");
        assert!(rt.find("cfg-model-mod-3").is_none());
        for k in [
            "cfg-model-dialog",
            "cfg-model-id",
            "cfg-model-label",
            "cfg-model-mod-0",
            "cfg-model-mod-1",
            "cfg-model-mod-2",
            "cfg-model-cap-0",
            "cfg-model-adv-toggle",
            "cfg-model-reset",
            "cfg-model-make-default",
            "cfg-model-cancel",
            "cfg-model-save",
        ] {
            assert_fully_visible(&rt, k, size);
            assert_inside(&rt, k, "cfg-model-dialog");
        }
        assert!(rt.find("cfg-model-adv-body").is_none());
        assert_no_overlap(
            rect_of(&rt, "cfg-model-cancel"),
            rect_of(&rt, "cfg-model-save"),
            "model footer buttons",
        );

        click(&mut rt, "cfg-model-adv-toggle");
        assert!(rt.find("cfg-model-adv-body").is_some());
        let (sx, sy) = rt.find("cfg-model-dialog-scroll").unwrap();
        rt.wheel(sx, sy, -320.);
        rt.frame(0.04);
        assert_fully_visible(&rt, "cfg-vp-row-0", size);
        assert_fully_visible(&rt, "cfg-vp-del-0", size);
        assert_inside(&rt, "cfg-vp-del-0", "cfg-vp-row-0");
        assert_inside(&rt, "cfg-vp-del-0", "cfg-model-dialog-scroll");
        assert_fully_visible(&rt, "cfg-vp-add", size);
        let mscrim = rect_of(&rt, "cfg-model-scrim");
        assert!(mscrim[0].abs() < 0.5 && mscrim[1].abs() < 0.5);
        assert!((mscrim[2] - size.0).abs() < 0.5 && (mscrim[3] - size.1).abs() < 0.5);
        press_esc(&mut rt);
        assert!(rt.find("cfg-model-dialog").is_none());
        assert!(rt.find("settings-view").is_some());

        // Managed read-only mode hides Save/Reset/Default toggle.
        let mut rt_ro = boot(guard.dir.clone(), base_cat(true), size, dark);
        click(&mut rt_ro, "model-edit-0");
        assert_fully_visible(&rt_ro, "cfg-model-dialog", size);
        assert_fully_visible(&rt_ro, "cfg-model-readonly", size);
        assert_fully_visible(&rt_ro, "cfg-model-cancel", size);
        assert!(rt_ro.find("cfg-model-save").is_none());
        assert!(rt_ro.find("cfg-model-reset").is_none());
        assert!(rt_ro.find("cfg-model-make-default").is_none());
        click(&mut rt_ro, "cfg-model-cancel");
        assert!(rt_ro.find("cfg-model-dialog").is_none());
    }
}

#[test]
fn blank_draft_commit_and_queued_resave_preserve_toast_messages() {
    let guard = ConfigEnvGuard::new("draft-toast");

    // 1. Blank draft provider: adding a model shows draft-saved guidance toast instead of silence.
    let mut rt_blank = boot(guard.dir.clone(), base_cat(false), (1110., 680.), false);
    rt_blank.state.gen_ui.editor = Some(Form::blank_for(paida_generation::ProviderKind::Text));
    rt_blank.invalidate();
    rt_blank.frame(0.02);
    click(&mut rt_blank, "cfg-add-model-open");
    click(&mut rt_blank, "cfg-model-id");
    rt_blank.ime(Ime::Commit("draft-chat-1".into()));
    rt_blank.frame(0.02);
    click(&mut rt_blank, "cfg-model-save");
    assert!(rt_blank.find("cfg-model-dialog").is_none());
    assert!(
        rt_blank.state.gen_ui.toasts.items().iter().any(|t| {
            t.kind == ToastKind::Success
                && t.message.contains("已添加模型 draft-chat-1")
                && t.message.contains("自动保存")
        }),
        "expected blank-draft toast, got {:?}",
        rt_blank.state.gen_ui.toasts.items()
    );

    // 2. Queued resave behind an in-flight save preserves the custom success toast message.
    let mut rt = boot(guard.dir.clone(), base_cat(false), (1110., 680.), false);
    let (hold_tx, hold_rx) = std::sync::mpsc::channel();
    rt.state.gen_ui.saving = Some(hold_rx);
    rt.state.gen_ui.saving_meta = Some(super::autosave::SavingMeta::non_save("dlg-svc".into()));
    {
        let ed = rt.state.gen_ui.editor.as_mut().unwrap();
        ed.catalog_modal = Some(CatalogModalState::from_catalog(
            &ed.profile.models,
            sample_catalog_models(),
        ));
        let cm = ed.catalog_modal.as_mut().unwrap();
        cm.toggle("alpha-flash");
        cm.toggle("beta-pro");
    }
    rt.invalidate();
    rt.frame(0.02);
    click(&mut rt, "cfg-catalog-confirm");
    assert!(rt.state.gen_ui.needs_resave);
    assert_eq!(
        rt.state.gen_ui.needs_resave_message.as_deref(),
        Some("已添加 2 个模型")
    );
    let updated = rt.state.session.services.clone();
    let _ = hold_tx.send(super::super::Finish::Change(
        updated,
        Ok(()),
        Some("dlg-svc".into()),
    ));
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(
        rt.state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| t.kind == ToastKind::Success && t.message == "已添加 2 个模型"),
        "expected preserved resave toast, got {:?}",
        rt.state.gen_ui.toasts.items()
    );
}

#[test]
fn async_catalog_reply_respects_active_model_modal_and_template_picker() {
    let guard = ConfigEnvGuard::new("catalog-race");
    let mut rt = boot(guard.dir.clone(), base_cat(false), (1110., 680.), false);

    // 1. Active `model_modal`: opening clears stale blur tracking, and Finish::Catalog
    //    stores catalog_models + shows quiet toast without hijacking `model_modal`.
    {
        let ed = rt.state.gen_ui.editor.as_mut().unwrap();
        ed.last_focused_field = Some(Field::Address);
        ed.password_was_focused = true;
        ed.rename_was_focused = true;
        ed.open_model_modal_new();
        assert!(ed.last_focused_field.is_none());
        assert!(!ed.password_was_focused);
        assert!(!ed.rename_was_focused);
    }
    let (tx1, rx1) = std::sync::mpsc::channel();
    rt.state.gen_ui.saving = Some(rx1);
    rt.state.gen_ui.saving_meta = Some(super::autosave::SavingMeta::non_save("dlg-svc".into()));
    let _ = tx1.send(super::super::Finish::Catalog(Ok(
        paida_generation::CatalogProbe {
            status: 200,
            models: sample_catalog_models(),
            message: "fetched".into(),
            hint: None,
        },
    )));
    wait_for_idle(&mut rt, Duration::from_secs(3));
    {
        let ed = rt.state.gen_ui.editor.as_ref().unwrap();
        assert!(ed.model_modal.is_some());
        assert!(ed.catalog_modal.is_none());
        assert_eq!(ed.catalog_models.len(), 4);
    }
    assert!(
        rt.state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| t.kind == ToastKind::Success && t.message == "目录已拉取（4 个模型）"),
        "expected quiet catalog toast while model_modal open, got {:?}",
        rt.state.gen_ui.toasts.items()
    );

    // 2. Active `picking_template`: Finish::Catalog does not cover inline template picker.
    rt.state.gen_ui.editor.as_mut().unwrap().cancel_model_modal();
    rt.state.gen_ui.picking_template = true;
    rt.state.gen_ui.toasts = super::toast::ToastQueue::default();
    let (tx2, rx2) = std::sync::mpsc::channel();
    rt.state.gen_ui.saving = Some(rx2);
    rt.state.gen_ui.saving_meta = Some(super::autosave::SavingMeta::non_save("dlg-svc".into()));
    let _ = tx2.send(super::super::Finish::Catalog(Ok(
        paida_generation::CatalogProbe {
            status: 200,
            models: sample_catalog_models(),
            message: "fetched".into(),
            hint: None,
        },
    )));
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(rt.state.gen_ui.picking_template);
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .catalog_modal
            .is_none()
    );
    assert!(
        rt.state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| t.kind == ToastKind::Success && t.message == "目录已拉取（4 个模型）"),
        "expected quiet catalog toast while picking_template open, got {:?}",
        rt.state.gen_ui.toasts.items()
    );
}

#[test]
fn chat_catalog_preserves_vision_tools_and_token_limits_on_commit() {
    let guard = ConfigEnvGuard::new("chat-catalog-meta");
    let mut rt = boot(guard.dir.clone(), base_cat(false), (1110., 680.), false);
    let discovered = vec![
        paida_generation::chat::DiscoveredModel {
            id: "vision-tool-flash".into(),
            label: "Vision Tool Flash".into(),
            context_window: Some(128_000),
            max_output_tokens: Some(8_192),
            supports_tools: Some(true),
            supports_vision: Some(true),
            owned_by: Some("combo".into()),
        },
        paida_generation::chat::DiscoveredModel {
            id: "text-only-mini".into(),
            label: "text-only-mini".into(),
            context_window: Some(32_000),
            max_output_tokens: Some(64_000), // exceeds context_window -> safely cleared
            supports_tools: Some(false),
            supports_vision: None,
            owned_by: None,
        },
    ];
    let (tx, rx) = std::sync::mpsc::channel();
    rt.state.gen_ui.saving = Some(rx);
    rt.state.gen_ui.saving_meta = Some(super::autosave::SavingMeta::non_save("dlg-svc".into()));
    let _ = tx.send(super::super::Finish::ChatCatalog(Ok(discovered)));
    wait_for_idle(&mut rt, Duration::from_secs(3));

    {
        let cm = rt
            .state
            .gen_ui
            .editor
            .as_mut()
            .unwrap()
            .catalog_modal
            .as_mut()
            .expect("chat catalog modal should open");
        assert_eq!(cm.entries.len(), 2);
        cm.toggle("vision-tool-flash");
        cm.toggle("text-only-mini");
    }
    rt.invalidate();
    rt.frame(0.02);
    click(&mut rt, "cfg-catalog-confirm");
    wait_for_idle(&mut rt, Duration::from_secs(3));

    let saved = &rt.state.session.services.profiles()[0];
    let vtf = saved
        .models
        .iter()
        .find(|m| m.id == "vision-tool-flash")
        .expect("vision-tool-flash saved");
    let tm = vtf.text_model.as_ref().expect("text_model present");
    assert!(tm.supports_vision);
    assert!(tm.supports_tools);
    assert_eq!(tm.context_window, Some(128_000));
    assert_eq!(tm.max_output_tokens, Some(8_192));

    let tom = saved
        .models
        .iter()
        .find(|m| m.id == "text-only-mini")
        .expect("text-only-mini saved");
    let tm2 = tom.text_model.as_ref().expect("text_model present");
    assert!(!tm2.supports_vision);
    assert!(!tm2.supports_tools);
    assert_eq!(tm2.context_window, Some(32_000));
    assert_eq!(tm2.max_output_tokens, None);
}
