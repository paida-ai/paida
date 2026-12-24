//! Native Rune geometry & interaction tests for Model Settings across
//! 840x560, 932x620, 1110x680, and 1370x932 in both Day and Night appearances.
//! Uses synthetic in-memory profiles only; zero network calls, zero real secrets.
use super::super::{Form, SettingsSection, Studio};
use crate::studio::view;
use paida_feature_settings::PluginPreview;
use paida_generation::{
    AudioControl, Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality,
    ModelSource, PluginSource, Profile, Settings, TextModel, VideoProfile, chat::ChatProtocol,
};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime, TextEdit};
use std::path::PathBuf;

fn temp_home(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "paida-settings-polish-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn synthetic_mixed_catalogue() -> Catalogue {
    let mut mixed = Profile::new(Driver::Openai, "director-mixed".into());
    mixed.name = "拍嗒·导演助手".into();
    mixed.base_url = "http://127.0.0.1:51819/v1".into();
    mixed.auth_header = "Authorization".into();
    mixed.credential = Some(Credential::Env("PAIDA_SYNTH_TEST_KEY".into()));
    mixed.model = "storyboard-chat".into();

    let mut chat_c = ModelEntry::new("storyboard-chat".into(), ModelModality::Text);
    chat_c.label = "分镜导演超长名称用来检查窄屏截断与提示".into();
    chat_c.text_model = Some(TextModel {
        protocol: ChatProtocol::ChatCompletions,
        supports_vision: true,
        supports_tools: false,
        context_window: Some(128_000),
        max_output_tokens: Some(4096),
    });

    let mut chat_r = ModelEntry::new("script-advisor".into(), ModelModality::Text);
    chat_r.label = "剧本顾问".into();
    chat_r.text_model = Some(TextModel {
        protocol: ChatProtocol::Responses,
        supports_vision: true,
        supports_tools: true,
        context_window: None,
        max_output_tokens: None,
    });

    let mut chat_m = ModelEntry::new("dialogue-polish".into(), ModelModality::Text);
    chat_m.label = "对白润色".into();
    chat_m.text_model = Some(TextModel {
        protocol: ChatProtocol::AnthropicMessages,
        supports_vision: true,
        supports_tools: true,
        context_window: None,
        max_output_tokens: None,
    });

    let mut audio = ModelEntry::new("voice-narrator".into(), ModelModality::Audio);
    audio.label = "对白配音".into();
    audio.capabilities = vec![Capability::Speech];
    audio.voices = vec!["bright".into(), "calm".into(), "warm".into()];

    let mut video = ModelEntry::new("demo-video-model".into(), ModelModality::Video);
    video.label = "样片视频".into();
    video.capabilities = vec![Capability::Video, Capability::ImageToVideo];
    video.audio_control = AudioControl::Toggle;
    video.video_profiles = vec![VideoProfile {
        seconds: 5,
        resolution: "1080p".into(),
        aspect_ratios: vec!["16:9".into(), "9:16".into()],
    }];

    mixed.models = vec![chat_c, chat_r, chat_m, audio, video];
    mixed.sync_capabilities_from_models();

    let mut chat_only = Profile::new(Driver::Openai, "chat-only".into());
    chat_only.name = "纯对话服务".into();
    chat_only.base_url = "https://gateway.example/v1".into();
    chat_only.capabilities = vec![Capability::Chat];
    chat_only.model = "chat-base".into();
    chat_only.models = vec![ModelEntry::new("chat-base".into(), ModelModality::Text)];

    let mut audio_only = Profile::new(Driver::Openai, "audio-only".into());
    audio_only.name = "纯音频服务".into();
    audio_only.base_url = "https://audio.example/v1".into();
    audio_only.capabilities = vec![Capability::Speech];
    audio_only.model = "tts-base".into();
    let mut tts = ModelEntry::new("tts-base".into(), ModelModality::Audio);
    tts.voices = vec!["clear".into()];
    audio_only.models = vec![tts];

    Catalogue::new(Settings {
        version: 1,
        services: vec![mixed, chat_only, audio_only],
        defaults: Default::default(),
    })
    .unwrap()
}

fn boot_settings(size: (f32, f32), managed: bool, dark: bool) -> (Runtime<Studio>, PathBuf) {
    let lib = temp_home(if managed { "managed" } else { "edit" });
    let mut studio = Studio::home(lib.clone());
    studio.session.services = synthetic_mixed_catalogue();
    studio.session.services.managed = managed;
    studio.shell.appearance = if dark {
        paida_ui::tokens::Appearance::Night
    } else {
        paida_ui::tokens::Appearance::Day
    };
    studio.open_settings(SettingsSection::Providers);
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    (rt, lib)
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing key {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

fn assert_fully_visible(rt: &Runtime<Studio>, key: &str, size: (f32, f32)) {
    let [x, y, w, h] = rt
        .presented(key)
        .unwrap_or_else(|| panic!("not presented: {key} at {size:?}"))
        .0;
    assert!(
        x >= 0. && y >= 0. && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
        "{key} clipped at {size:?}: rect=[{x}, {y}, {w}, {h}]"
    );
}

fn scroll_into_card_view(rt: &mut Runtime<Studio>, key: &str) {
    for _ in 0..8 {
        let Some(scroll) = rt.presented("cfg-card-scroll") else {
            return;
        };
        let Some(item) = rt.presented(key) else {
            return;
        };
        let scroll_top = scroll.0[1];
        let scroll_bot = scroll.0[1] + scroll.0[3];
        let item_top = item.0[1];
        let item_bot = item.0[1] + item.0[3];
        if item_top >= scroll_top && item_bot <= scroll_bot {
            return;
        }
        let cx = scroll.0[0] + scroll.0[2] * 0.5;
        let cy = scroll.0[1] + scroll.0[3] * 0.5;
        let dy = if item_bot > scroll_bot { -120. } else { 120. };
        rt.wheel(cx, cy, dy);
        rt.frame(0.05);
    }
}

fn assert_inside_card(rt: &Runtime<Studio>, key: &str) {
    let card = rt
        .presented("provider-editor-card")
        .expect("provider-editor-card missing")
        .0;
    let item = rt
        .presented(key)
        .unwrap_or_else(|| panic!("not presented: {key}"))
        .0;
    assert!(
        item[0] >= card[0] - 0.5
            && item[1] >= card[1] - 0.5
            && item[0] + item[2] <= card[0] + card[2] + 0.5
            && item[1] + item[3] <= card[1] + card[3] + 0.5,
        "{key} escapes card: item={item:?} card={card:?}"
    );
}

fn press_esc(rt: &mut Runtime<Studio>) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.02);
}

#[test]
fn discovery_bar_and_presets_fit_all_target_sizes_day_and_night() {
    for (size, dark) in [
        ((840., 560.), false),
        ((840., 560.), true),
        ((932., 620.), false),
        ((1110., 680.), true),
        ((1370., 932.), false),
    ] {
        let (mut rt, lib) = boot_settings(size, false, dark);

        // Minimal header & single-box model list replace the removed protocol discovery bar
        for key in [
            "cfg-address",
            "cfg-driver-select",
            "cfg-secret",
            "cfg-fetch-models",
            "cfg-add-model-open",
        ] {
            assert_fully_visible(&rt, key, size);
            assert_inside_card(&rt, key);
        }
        // Multi-row table may scroll vertically at 840x560, but must never overflow horizontally.
        let card = rt.presented("provider-editor-card").unwrap().0;
        let tbl = rt.presented("cfg-models-table").unwrap().0;
        assert!(
            tbl[0] >= card[0] - 0.5 && tbl[0] + tbl[2] <= card[0] + card[2] + 0.5,
            "cfg-models-table overflows card horizontally: tbl={tbl:?} card={card:?}"
        );
        scroll_into_card_view(&mut rt, "cfg-model-row-0");
        assert_fully_visible(&rt, "cfg-model-row-0", size);
        assert_inside_card(&rt, "cfg-model-row-0");
        for removed in [
            "cfg-disc-proto-0",
            "cfg-disc-proto-1",
            "cfg-disc-proto-2",
            "cfg-discover-chat",
            "model-default-0",
        ] {
            assert!(rt.find(removed).is_none(), "unexpected removed key {removed}");
        }

        // Open inline template picker: JS plugin import card must be reachable inside split card
        click(&mut rt, "cfg-preset-open");
        assert_fully_visible(&rt, "provider-template-picker", size);
        assert_fully_visible(&rt, "template-back", size);
        assert_fully_visible(&rt, "cfg-add-chat-preset-openai-chat", size);
        // Wheel inside inline template picker scrolls to bottom custom/plugin cards cleanly
        let (px, py) = rt.find("template-picker-scroll").unwrap();
        rt.wheel(px, py, -1200.);
        rt.frame(0.05);
        assert_fully_visible(&rt, "cfg-import-plugin-new", size);
        assert_fully_visible(&rt, "cfg-add-blank", size);
        assert_fully_visible(&rt, "template-back", size);
        press_esc(&mut rt);
        assert!(rt.find("provider-template-picker").is_none());
        assert_fully_visible(&rt, "provider-editor-card", size);

        // Switch across chat-only and audio-only entries cleanly
        click(&mut rt, "service-entry-1");
        assert_fully_visible(&rt, "cfg-models-table", size);
        click(&mut rt, "service-entry-2");
        assert_fully_visible(&rt, "cfg-model-row-0", size);

        let _ = std::fs::remove_dir_all(lib);
    }
}

#[test]
fn model_drawers_open_above_fold_scroll_and_retain_drafts_on_840x560() {
    let size = (840., 560.);
    let (mut rt, lib) = boot_settings(size, false, true);

    // 1. Add drawer opens immediately above the fold with Save/Cancel visible
    click(&mut rt, "cfg-add-model-open");
    for k in [
        "cfg-add-model-bar",
        "cfg-add-model",
        "cfg-add-model-label",
        "cfg-add-model-close",
        "cfg-add-model-btn",
    ] {
        assert_fully_visible(&rt, k, size);
        assert_inside_card(&rt, k);
    }
    // Empty submit shows inline error without losing drawer
    click(&mut rt, "cfg-add-model-btn");
    assert_fully_visible(&rt, "cfg-add-model-error", size);

    // Type draft, close via Escape, reopen -> draft retained
    click(&mut rt, "cfg-add-model");
    rt.ime(Ime::Commit("custom-draft-chat".into()));
    rt.frame(0.02);
    press_esc(&mut rt);
    assert!(rt.find("cfg-add-model-bar").is_none());
    click(&mut rt, "cfg-add-model-open");
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().fields[super::super::Field::NewModel as usize]
            .text,
        "custom-draft-chat"
    );
    click(&mut rt, "cfg-new-mod-2");
    click(&mut rt, "cfg-add-model-btn");
    assert!(rt.find("cfg-add-model-bar").is_none());

    // 2. Edit drawer opens immediately above the fold with Save/Cancel/Default visible
    // Preserve provider draft Base URL across drawer scroll/close/apply
    click(&mut rt, "cfg-address");
    rt.state.gen_ui.editor.as_mut().unwrap().fields[super::super::Field::Address as usize] =
        TextEdit::new("http://127.0.0.1:59999/v1");
    rt.frame(0.02);

    scroll_into_card_view(&mut rt, "model-edit-0");
    click(&mut rt, "model-edit-0");
    for k in [
        "model-drawer-0",
        "model-default-0",
        "cfg-model-close",
        "cfg-model-cancel",
        "cfg-model-apply",
        "model-proto-0",
        "model-proto-1",
        "model-proto-2",
        "model-vision-0",
        "model-tools-0",
    ] {
        assert_fully_visible(&rt, k, size);
        assert_inside_card(&rt, k);
    }

    // Edit label, scroll drawer body, close via Escape -> draft retained & committed model untouched
    let original_label = rt.state.gen_ui.editor.as_ref().unwrap().profile.models[0]
        .label
        .clone();
    click(&mut rt, "model-proto-1");
    click(&mut rt, "model-tools-0");
    let (sx, sy) = rt.find("cfg-model-scroll-0").unwrap();
    rt.wheel(sx, sy, -180.);
    rt.frame(0.02);
    assert_fully_visible(&rt, "cfg-model-apply", size);
    assert_fully_visible(&rt, "cfg-model-cancel", size);
    assert_fully_visible(&rt, "cfg-model-ctx-0", size);
    press_esc(&mut rt);
    assert!(rt.find("model-drawer-0").is_none());
    let ed = rt.state.gen_ui.editor.as_ref().unwrap();
    assert_eq!(ed.profile.models[0].label, original_label);
    assert!(ed.has_model_draft("storyboard-chat"));
    assert_eq!(
        ed.value(super::super::Field::Address),
        "http://127.0.0.1:59999/v1"
    );

    // Reopen restores draft; Cancel discards draft and restores original protocol
    click(&mut rt, "model-edit-0");
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().profile.models[0]
            .text_model
            .as_ref()
            .unwrap()
            .protocol,
        ChatProtocol::Responses
    );
    click(&mut rt, "cfg-model-cancel");
    let ed = rt.state.gen_ui.editor.as_ref().unwrap();
    assert!(!ed.has_model_draft("storyboard-chat"));
    assert_eq!(
        ed.profile.models[0].text_model.as_ref().unwrap().protocol,
        ChatProtocol::ChatCompletions
    );

    // Reopen, toggle Responses + tools, click Apply -> commits into in-memory profile
    click(&mut rt, "model-edit-0");
    click(&mut rt, "model-proto-1");
    click(&mut rt, "model-tools-0");
    click(&mut rt, "cfg-model-apply");
    let ed = rt.state.gen_ui.editor.as_ref().unwrap();
    let tm = ed.profile.models[0].text_model.as_ref().unwrap();
    assert_eq!(tm.protocol, ChatProtocol::Responses);
    assert!(tm.supports_tools);
    assert_eq!(
        ed.value(super::super::Field::Address),
        "http://127.0.0.1:59999/v1"
    );

    let _ = std::fs::remove_dir_all(lib);
}

#[test]
fn managed_mode_renders_read_only_and_allows_inspect_without_mutation() {
    let size = (840., 560.);
    let (mut rt, lib) = boot_settings(size, true, true);

    assert_fully_visible(&rt, "cfg-page-readonly", size);
    assert_fully_visible(&rt, "cfg-card-readonly", size);
    assert_fully_visible(&rt, "cfg-managed-banner", size);
    assert!(rt.find("cfg-save").is_none());
    assert!(rt.find("cfg-preset-open").is_none());
    assert_fully_visible(&rt, "cfg-test", size);

    // Attempting to click disabled controls must not mutate profile
    let before_url = rt
        .state
        .gen_ui
        .editor
        .as_ref()
        .unwrap()
        .profile
        .base_url
        .clone();
    click(&mut rt, "cfg-driver-select");
    assert!(rt.find("driver-menu").is_none());
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().profile.base_url,
        before_url
    );

    // Scroll card so cfg-model-row-0 is inside the viewport at 840x560, then inspect
    scroll_into_card_view(&mut rt, "model-edit-0");
    click(&mut rt, "model-edit-0");
    assert_fully_visible(&rt, "model-drawer-0", size);
    assert_fully_visible(&rt, "cfg-model-readonly", size);
    assert_fully_visible(&rt, "cfg-model-close-btn", size);
    assert!(rt.find("cfg-model-apply").is_none());
    assert!(rt.find("cfg-model-cancel").is_none());
    click(&mut rt, "cfg-model-close-btn");
    assert!(rt.find("model-drawer-0").is_none());

    let _ = std::fs::remove_dir_all(lib);
}

#[test]
fn plugin_preview_shows_permissions_and_requires_confirm_before_apply() {
    let size = (840., 560.);
    let lib = temp_home("plugin-preview");

    let mut imported = Profile::new(Driver::Plugin, "plug-demo".into());
    imported.name = "Synthetic Plugin".into();
    imported.plugin = Some(PluginSource {
        source: "globalThis.paida={apiVersion:1};".into(),
        sha256: "a".repeat(64),
    });
    let mut pm = ModelEntry::new("plug-img-1".into(), ModelModality::Image);
    pm.source = ModelSource::Catalog;
    imported.models = vec![pm];
    imported.sync_capabilities_from_models();
    let preview = PluginPreview {
        profile_id: "plug-demo".into(),
        name: "Synthetic Plugin".into(),
        sha256: "a".repeat(64),
        model_count: 1,
        previous_sha256: None,
        is_reimport: false,
    };

    let mut studio = Studio::home(lib.clone());
    studio.session.services = synthetic_mixed_catalogue();
    studio.shell.appearance = paida_ui::tokens::Appearance::Day;
    studio.open_settings(SettingsSection::Providers);
    studio.gen_ui.editor = Some(Form::from_imported_plugin(imported, preview));
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }

    // Plugin is staged, NOT applied yet; preview + digest + confirm/cancel are immediately visible
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .profile
            .plugin
            .is_none()
    );
    assert_fully_visible(&rt, "cfg-plugin-preview", size);
    assert_fully_visible(&rt, "cfg-plugin-preview-digest", size);
    assert_fully_visible(&rt, "cfg-plugin-apply", size);
    assert_fully_visible(&rt, "cfg-plugin-cancel-preview", size);
    assert!(
        rt.state.gen_ui.editor.as_mut().unwrap().build().is_err(),
        "must reject saving unconfirmed plugin preview"
    );

    // Explicit confirm applies plugin metadata with zero network calls
    click(&mut rt, "cfg-plugin-apply");
    let ed = rt.state.gen_ui.editor.as_ref().unwrap();
    assert!(ed.profile.plugin.is_some());
    assert_eq!(ed.profile.name, "Synthetic Plugin");
    assert_eq!(ed.profile.models.len(), 1);
    assert_eq!(rt.state.jobs.receipts().count(), 0);

    // Re-import preview keeps original id, base_url, auth_header, and credential pointer
    let ed = rt.state.gen_ui.editor.as_mut().unwrap();
    ed.profile.base_url = "https://plugin.example/v1".into();
    ed.fields[super::super::Field::Address as usize] = TextEdit::new("https://plugin.example/v1");
    ed.auth = super::super::Auth::Environment;
    ed.fields[super::super::Field::Key as usize] = TextEdit::new("PAIDA_PLUG_ENV");
    ed.profile.credential = Some(Credential::Env("PAIDA_PLUG_ENV".into()));
    let mut updated = Profile::new(Driver::Plugin, "plug-demo".into());
    updated.name = "Synthetic Plugin v2".into();
    updated.plugin = Some(PluginSource {
        source: "globalThis.paida={apiVersion:1};/*v2*/".into(),
        sha256: "c".repeat(64),
    });
    let reimport_preview = PluginPreview {
        profile_id: "plug-demo".into(),
        name: "Synthetic Plugin v2".into(),
        sha256: "c".repeat(64),
        model_count: 1,
        previous_sha256: Some("a".repeat(64)),
        is_reimport: true,
    };
    ed.stage_plugin_update(updated, reimport_preview);
    assert!(ed.apply_staged_plugin_update());
    assert_eq!(ed.profile.id, "plug-demo");
    assert_eq!(ed.profile.base_url, "https://plugin.example/v1");
    assert!(matches!(
        ed.profile.credential.as_ref(),
        Some(Credential::Env(n)) if n == "PAIDA_PLUG_ENV"
    ));
    assert_eq!(ed.profile.plugin.as_ref().unwrap().sha256, "c".repeat(64));

    // Cancel preview leaves active plugin digest intact (fresh Runtime renders staged re-import)
    let mut studio2 = Studio::home(lib.clone());
    studio2.session.services = synthetic_mixed_catalogue();
    studio2.shell.appearance = paida_ui::tokens::Appearance::Night;
    studio2.open_settings(SettingsSection::Providers);
    let mut active_form = Form::from_chat_preset("custom-chat");
    active_form.profile.id = "plug-demo".into();
    active_form.profile.driver = Driver::Plugin;
    active_form.profile.name = "Synthetic Plugin v2".into();
    active_form.profile.plugin = Some(PluginSource {
        source: "globalThis.paida={apiVersion:1};/*v2*/".into(),
        sha256: "c".repeat(64),
    });
    let mut bad_update = Profile::new(Driver::Plugin, "plug-demo".into());
    bad_update.plugin = Some(PluginSource {
        source: "globalThis.paida={apiVersion:1};/*v3*/".into(),
        sha256: "d".repeat(64),
    });
    let cancel_preview = PluginPreview {
        profile_id: "plug-demo".into(),
        name: "Synthetic Plugin v3".into(),
        sha256: "d".repeat(64),
        model_count: 0,
        previous_sha256: Some("c".repeat(64)),
        is_reimport: true,
    };
    active_form.stage_plugin_update(bad_update, cancel_preview);
    studio2.gen_ui.editor = Some(active_form);
    let mut rt2 = Runtime::new(studio2, view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt2.frame(0.05);
    }
    for k in [
        "cfg-plugin-preview",
        "cfg-plugin-preview-digest",
        "cfg-plugin-reimport-note",
        "cfg-plugin-apply",
        "cfg-plugin-cancel-preview",
    ] {
        assert_fully_visible(&rt2, k, size);
        assert_inside_card(&rt2, k);
    }
    click(&mut rt2, "cfg-plugin-cancel-preview");
    assert_eq!(
        rt2.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .profile
            .plugin
            .as_ref()
            .unwrap()
            .sha256,
        "c".repeat(64)
    );
    assert!(rt2.find("cfg-plugin-preview").is_none());

    let _ = std::fs::remove_dir_all(lib);
}

#[test]
fn video_drawer_and_scroll_isolation_keep_viewport_unchanged() {
    let size = (840., 560.);
    let (mut rt, lib) = boot_settings(size, false, false);
    let orig_vp = (
        rt.state.viewport.origin,
        rt.state.viewport.size,
        rt.state.editor.viewport.get(),
        rt.state.editor.initial_view,
    );
    let orig_rev = rt.state.revision;

    scroll_into_card_view(&mut rt, "model-edit-4");
    click(&mut rt, "model-edit-4");
    for k in [
        "model-drawer-4",
        "model-audio-3",
        "cfg-vp-row-0",
        "cfg-vp-add",
        "cfg-model-cancel",
        "cfg-model-apply",
    ] {
        // Scroll inside drawer if needed for lower video profile fields
        if k == "cfg-vp-add" || k == "cfg-vp-row-0" {
            let (sx, sy) = rt.find("cfg-model-scroll-4").unwrap();
            rt.wheel(sx, sy, -220.);
            rt.frame(0.05);
        }
        assert_fully_visible(&rt, k, size);
        assert_inside_card(&rt, k);
    }

    // Wheel inside drawer must not move background canvas viewport or mutate project revision
    let cur_vp = (
        rt.state.viewport.origin,
        rt.state.viewport.size,
        rt.state.editor.viewport.get(),
        rt.state.editor.initial_view,
    );
    assert_eq!(cur_vp, orig_vp);
    assert_eq!(rt.state.revision, orig_rev);
    press_esc(&mut rt);
    assert!(rt.find("model-drawer-4").is_none());
    assert!(rt.find("settings-view").is_some());
    let after_vp = (
        rt.state.viewport.origin,
        rt.state.viewport.size,
        rt.state.editor.viewport.get(),
        rt.state.editor.initial_view,
    );
    assert_eq!(after_vp, orig_vp);
    assert_eq!(rt.state.revision, orig_rev);

    let _ = std::fs::remove_dir_all(lib);
}

#[test]
fn custom_chat_endpoint_roundtrip_preserves_models_and_credential_pointer() {
    let mut form = Form::from_chat_preset("custom-chat");
    form.fields[super::super::Field::Address as usize] = TextEdit::new("http://127.0.0.1:50001/v1");
    form.auth = super::super::Auth::Environment;
    form.fields[super::super::Field::Key as usize] = TextEdit::new("PAIDA_SYNTH_ENV_PTR");
    form.fields[super::super::Field::NewModel as usize] = TextEdit::new("my-director-v1");
    form.fields[super::super::Field::NewModelLabel as usize] = TextEdit::new("自定义导演");
    form.new_model_modality = ModelModality::Text;
    form.try_add_new_model().unwrap();

    form.open_model_drawer(0);
    form.profile.models[0].text_model.as_mut().unwrap().protocol = ChatProtocol::Responses;
    form.profile.models[0]
        .text_model
        .as_mut()
        .unwrap()
        .supports_vision = true;
    form.profile.models[0]
        .text_model
        .as_mut()
        .unwrap()
        .supports_tools = true;
    form.apply_model_drawer(0).unwrap();

    let built = form.build().expect("valid custom chat profile");
    assert_eq!(built.base_url, "http://127.0.0.1:50001/v1");
    assert!(matches!(
        built.credential.as_ref(),
        Some(Credential::Env(name)) if name == "PAIDA_SYNTH_ENV_PTR"
    ));
    assert_eq!(built.models.len(), 1);
    let tm = built.models[0].text_model.as_ref().unwrap();
    assert_eq!(tm.protocol, ChatProtocol::Responses);
    assert!(tm.supports_vision && tm.supports_tools);

    // Reopen into a fresh Form: models, protocol flags, and env pointer remain intact
    let reopened = Form::from(built.clone(), true, true);
    assert!(reopened.auth == super::super::Auth::Environment);
    assert_eq!(
        reopened.value(super::super::Field::Key),
        "PAIDA_SYNTH_ENV_PTR"
    );
    assert_eq!(reopened.profile.models, built.models);
}
