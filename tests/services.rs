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
        "cfg-save",
        "cfg-test",
        "cfg-secret",
        "cap-5",
        "cfg-default",
    ] {
        visible(&rt, k, size);
    }
    click(&mut rt, "driver-1");
    click(&mut rt, "cfg-tab-1");
    visible(&rt, "cfg-fetch-models", size);
    click(&mut rt, "cfg-tab-2");
    visible(&rt, "cfg-post", size);
    visible(&rt, "load-mapping", size);
    click(&mut rt, "cfg-tab-0");
    click(&mut rt, "driver-2");
    click(&mut rt, "cfg-tab-2");
    visible(&rt, "cfg-output", size);
    visible(&rt, "load-mapping", size);
    click(&mut rt, "cfg-tab-0");
    click(&mut rt, "driver-3");
    click(&mut rt, "cfg-tab-2");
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
