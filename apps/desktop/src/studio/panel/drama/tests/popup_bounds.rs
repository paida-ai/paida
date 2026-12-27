use super::*;

fn add_video(size: (f32, f32), dark: bool) -> (Temp, Ui) {
    let (_temp, mut ui, _) = fixture(Kind::Text, None, size, dark, 90., 104.);
    provider(&mut ui);
    click(&mut ui, "production-add");
    click(&mut ui, "production-choice-7");
    assert_eq!(
        ui.state
            .board
            .get(ui.state.current().unwrap())
            .unwrap()
            .kind,
        Kind::Video
    );
    (_temp, ui)
}

fn reachable(ui: &Ui, menu: &str, size: (f32, f32)) {
    inside(ui, menu, size);
    apart(ui, menu, "production-dock");
    apart(ui, menu, "view-controls");
    let [_, y, _, h] = rect(ui, menu);
    let dock = rect(ui, "production-dock");
    assert!(y >= 96. && y + h <= dock[1], "{menu} {y}+{h} at {size:?}");
}

#[test]
fn selecting_the_last_video_mode_never_opens_the_dock_help() {
    for height in [
        560., 620., 640., 668., 680., 692., 703., 712., 740., 800., 850., 932.,
    ] {
        let size = (1110., height);
        for dark in [false, true] {
            let (_temp, mut ui) = add_video(size, dark);
            let target = ui.state.current().unwrap();
            click(&mut ui, "node-video-mode-trigger");
            reachable(&ui, "node-video-mode-popover", size);
            apart(&ui, "node-video-mode-popover", "node-video-mode-trigger");
            click(&mut ui, "video-mode-first_last_frame");
            assert_eq!(
                ui.state.draft.prefs_for(target).unwrap().video_mode,
                paida_core::render::VideoMode::FirstLastFrame,
                "{size:?}"
            );
            inside(&ui, "slot-first-frame", size);
            inside(&ui, "slot-last-frame", size);
            click(&mut ui, "node-video-mode-trigger");
            reachable(&ui, "node-video-mode-popover", size);
            click(&mut ui, "video-mode-reference");
            assert_eq!(
                ui.state.draft.prefs_for(target).unwrap().video_mode,
                paida_core::render::VideoMode::Reference,
                "{size:?}"
            );
            assert!(ui.state.gen_ui.review.is_none());
        }
    }
}

#[test]
fn drama_popovers_fit_between_window_commands_and_bottom_tools() {
    for size in [
        (840., 560.),
        (932., 620.),
        (1110., 680.),
        (1360., 850.),
        (1440., 900.),
    ] {
        let (_temp, mut ui) = add_video(size, true);
        for (key, menu) in [
            ("shot-clip", "shot-clip-menu"),
            ("shot-stage", "shot-stage-menu"),
            ("node-style", "node-style-menu"),
            ("node-params-trigger", "node-params-popover"),
            ("node-video-mode-trigger", "node-video-mode-popover"),
        ] {
            click(&mut ui, key);
            reachable(&ui, menu, size);
            close(&mut ui);
        }
    }
}
