//! Rune routes the same commands as the service. This suite uses no device
//! credentials and never makes a network request or writes a service profile.
use paida::studio::{Studio, view};
use paida_generation::{Catalogue, Settings};
use rune::{Env, Runtime};

fn window(size: (f32, f32), configured: bool) -> Runtime<Studio> {
    let mut studio = Studio::demo();
    studio.session.services = if configured {
        let config: Settings = serde_json::from_str(include_str!(
            "../examples/generation/generation.example.json"
        ))
        .unwrap();
        Catalogue::new(config).unwrap()
    } else {
        Catalogue::default()
    };
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..3 {
        rt.frame(0.);
    }
    rt
}
fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}
fn visible(rt: &Runtime<Studio>, key: &str, size: (f32, f32)) {
    let [x, y, w, h] = rt
        .presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0;
    assert!(
        x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
        "{key} {x} {y} {w} {h}"
    );
}

#[test]
fn compact_settings_exposes_all_four_protocols_without_adding_a_task() {
    let size = (840., 560.);
    let mut rt = window(size, false);
    click(&mut rt, "service-settings");
    for k in [
        "cfg-close",
        "cfg-address",
        "cfg-driver-select",
        "cfg-save",
        "cfg-test",
        "cfg-secret",
        "cap-5",
        "cfg-more",
    ] {
        visible(&rt, k, size);
    }
    click(&mut rt, "cfg-more");
    visible(&rt, "cfg-default", size);
    click(&mut rt, "cfg-default");

    // Collapse inline name/caps section so protocol mapping sits comfortably above the fold.
    click(&mut rt, "cfg-meta-close");

    // Driver 1: Custom HTTP
    click(&mut rt, "cfg-driver-select");
    visible(&rt, "driver-1", size);
    click(&mut rt, "driver-1");
    visible(&rt, "cfg-post", size);
    visible(&rt, "load-mapping", size);
    // Scroll down to verify model catalog fetch button is reachable too.
    rt.wheel(560., 360., -360.);
    rt.frame(0.02);
    visible(&rt, "cfg-fetch-models", size);
    rt.wheel(560., 360., 360.);
    rt.frame(0.02);

    // Driver 2: ComfyUI
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-2");
    visible(&rt, "load-mapping", size);
    rt.wheel(560., 360., -180.);
    rt.frame(0.02);
    visible(&rt, "cfg-output", size);
    rt.wheel(560., 360., 180.);
    rt.frame(0.02);

    // Driver 3: Tela (advanced routes/origins toggled from overflow menu)
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-3");
    click(&mut rt, "cfg-more");
    click(&mut rt, "cfg-advanced-open");
    rt.wheel(560., 360., -240.);
    rt.frame(0.02);
    visible(&rt, "cfg-origins", size);

    click(&mut rt, "cfg-close");
    assert!(rt.find("generate").is_some());
    assert_eq!(rt.state.jobs.receipts().count(), 0);
    assert!(rt.state.services.profiles().is_empty());
}

#[test]
fn first_run_opens_settings_and_returns_to_the_pending_review() {
    let mut rt = window((840., 560.), false);
    click(&mut rt, "generate");
    assert!(rt.find("confirm-generation").is_none());
    click(&mut rt, "setup-provider");
    click(&mut rt, "cfg-close");
    assert!(rt.find("review-generation").is_some());
    click(&mut rt, "review-close");
    assert!(rt.find("generate").is_some());
    assert!(!rt.state.busy());
}

#[test]
fn switching_service_and_deselecting_references_never_generates_on_click() {
    let size = (1360., 850.);
    let mut rt = window(size, true);
    let starting = rt.state.revision;
    click(&mut rt, "generate");
    for k in [
        "review-prompt",
        "ref-1",
        "ref-2",
        "next-provider",
        "confirm-disabled",
    ] {
        visible(&rt, k, size);
    }
    click(&mut rt, "next-provider");
    click(&mut rt, "ref-2");
    visible(&rt, "confirm-generation", size);
    click(&mut rt, "ref-1");
    click(&mut rt, "review-prompt");
    rt.ime(rune::Ime::Commit("再试一次".into()));
    rt.frame(0.);
    click(&mut rt, "back-canvas");
    assert_eq!(rt.state.revision, starting);
    assert_eq!(rt.state.jobs.receipts().count(), 0);
    assert!(!rt.state.board.get(3).unwrap().prompt.contains("再试一次"));
}

#[test]
fn existing_image_can_be_used_as_reference_or_left_out() {
    let mut rt = window((1360., 850.), true);
    click(&mut rt, "node-body-1");
    click(&mut rt, "image-generate");
    click(&mut rt, "ref-1");
    assert!(rt.find("confirm-generation").is_some());
    click(&mut rt, "review-close");
    click(&mut rt, "add-image");
    click(&mut rt, "generate");
    assert!(rt.find("confirm-generation").is_some());
    assert_eq!(rt.state.jobs.receipts().count(), 0);
}

fn press_esc(rt: &mut Runtime<Studio>) {
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(0.02);
}

#[test]
fn full_window_settings_switch_day_night_models_and_escape_order() {
    let lib = std::env::temp_dir().join(format!(
        "paida-settings-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&lib).unwrap();
    let mut studio = Studio::home(lib.clone());
    let config: Settings = serde_json::from_str(include_str!(
        "../examples/generation/generation.example.json"
    ))
    .unwrap();
    studio.session.services = Catalogue::new(config).unwrap();
    let size = (1280., 800.);
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }

    click(&mut rt, "preferences");
    visible(&rt, "settings-view", size);
    assert!(rt.find("settings-dialog").is_none());
    visible(&rt, "settings-back", size);
    visible(&rt, "settings-search", size);

    // Day/Night switching on full-window Appearance page.
    visible(&rt, "appearance-system", size);
    click(&mut rt, "appearance-day");
    click(&mut rt, "appearance-night");

    // Visit single-user sections (no account/remote/plugin bloat).
    click(&mut rt, "settings-sec-preferences");
    visible(&rt, "restore-tabs", size);
    visible(&rt, "reduce-motion", size);
    click(&mut rt, "settings-sec-mcp");
    visible(&rt, "settings-mcp-toggle", size);
    click(&mut rt, "settings-sec-about");

    // Model Settings full-window 2-column layout.
    click(&mut rt, "settings-providers");
    visible(&rt, "providers-settings-pane", size);
    visible(&rt, "provider-search", size);
    visible(&rt, "provider-editor-card", size);
    visible(&rt, "cfg-address", size);
    visible(&rt, "cfg-driver-select", size);
    visible(&rt, "cfg-fetch-models", size);
    visible(&rt, "cfg-add-model-open", size);

    // Password reveal toggle works in Password auth mode.
    click(&mut rt, "auth-0");
    visible(&rt, "cfg-secret-toggle", size);
    click(&mut rt, "cfg-secret-toggle");
    click(&mut rt, "cfg-secret-toggle");

    // Preset picker lists all 11 presets AND blank custom provider.
    click(&mut rt, "cfg-preset-open");
    for preset in paida_generation::PROVIDER_PRESETS {
        visible(&rt, &format!("cfg-add-preset-{}", preset.id), size);
    }
    visible(&rt, "cfg-add-blank", size);
    // Escape closes preset menu first, keeping settings-view open.
    press_esc(&mut rt);
    assert!(rt.find("preset-picker").is_none());
    assert!(rt.find("settings-view").is_some());

    // Add a model, open inline drawer, toggle default, remove it.
    click(&mut rt, "cfg-add-model-open");
    click(&mut rt, "cfg-add-model");
    rt.ime(rune::Ime::Commit("demo-video-v1".into()));
    rt.frame(0.02);
    click(&mut rt, "cfg-add-model-btn");
    visible(&rt, "model-row-0", size);
    click(&mut rt, "model-edit-0");
    visible(&rt, "model-drawer-0", size);
    visible(&rt, "model-mod-1", size);
    visible(&rt, "model-audio-3", size);
    click(&mut rt, "model-default-0");
    // Escape closes model drawer before closing Settings.
    press_esc(&mut rt);
    assert!(rt.find("model-drawer-0").is_none());
    assert!(rt.find("settings-view").is_some());
    click(&mut rt, "model-remove-0");
    assert!(rt.find("model-row-0").is_none());

    // Escape from clean state exits full-window Settings back to workspace.
    press_esc(&mut rt);
    assert!(rt.find("settings-view").is_none());
    assert_eq!(rt.state.jobs.receipts().count(), 0);
    let _ = std::fs::remove_dir_all(lib);
}
