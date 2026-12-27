//! Click the selected card's real toolbar, including rejected and stale copies.
use super::*;

fn project(f: &Fixture, dark: bool, size: (f32, f32), pages: usize) -> (Ui, Id, Id, Id) {
    let mut ui = f.start(dark, size);
    let mut target = 0;
    for i in 0..pages {
        target = ui
            .state
            .session
            .create_canvas(&format!("第 {} 场", i + 2))
            .unwrap();
    }
    ui.state.session.switch_canvas(0).unwrap();
    let x = (size.0 - 470.) / 2.;
    let y = if size.1 < 700. { 164. } else { 270. };
    let upstream = add(&mut ui, Kind::Text, Some(AssetRole::Plain), [-600., 220.]);
    let id = add(&mut ui, Kind::Video, None, [x, y]);
    ui.state.session.link(upstream, id, true).unwrap();
    step(&mut ui);
    click(&mut ui, &format!("handle-{id}"));
    assert_eq!(ui.state.session.selected, vec![id]);
    (ui, upstream, id, target)
}

#[test]
fn sending_from_the_real_toolbar_requires_reviewing_offscreen_inputs_in_both_themes() {
    for (dark, size, pages) in [(true, (1370., 932.), 1), (false, (840., 560.), 5)] {
        let f = Fixture::new();
        let (mut ui, source, id, target) = project(&f, dark, size, pages);
        let revision = ui.state.session.revision;
        let original = ui.state.board.nodes.clone();
        click(&mut ui, "shot-send-copy");
        let [x, y, w, h] = rect(&ui, "send-canvas-picker");
        assert!(x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1);
        let dest = format!("send-canvas-target-{target}");
        if pages > 4 {
            click(&mut ui, "send-canvas-next");
        }
        for button in [
            &dest,
            "send-canvas-upstream",
            "send-canvas-dependencies",
            "send-canvas-apply",
            "send-canvas-cancel",
        ] {
            union_contains(&ui, "send-canvas-picker", button);
        }
        assert!(
            ui.find(&format!("send-canvas-dependency-{source}"))
                .is_some()
        );
        apart(&ui, &dest, "send-canvas-upstream");
        apart(&ui, "send-canvas-upstream", "send-canvas-dependencies");
        apart(&ui, "send-canvas-dependencies", "send-canvas-apply");
        click(&mut ui, &dest);
        click(&mut ui, "send-canvas-apply");
        assert!(
            ui.find("send-canvas-picker").is_some(),
            "unchecked copy was not blocked"
        );
        assert_eq!(ui.state.session.revision, revision);
        click(&mut ui, "send-canvas-upstream");
        click(&mut ui, "send-canvas-apply");
        assert!(ui.find("send-canvas-picker").is_none());
        assert_eq!(ui.state.board.active_canvas_id(), 0);
        assert_eq!(ui.state.session.selected, vec![id]);
        assert_eq!(ui.state.board.nodes, original);
        assert_eq!(ui.state.session.revision, revision + 1);
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
        ui.state.session.switch_canvas(target).unwrap();
        let nodes = &ui.state.board.nodes;
        assert_eq!(nodes.len(), 2);
        let dest = nodes.values().find(|n| n.kind == Kind::Video).unwrap();
        let input = ui.state.board.inputs(dest.id);
        assert_eq!(input.len(), 1);
        assert_ne!(input[0], source);
        assert_eq!(ui.state.session.node(input[0]).unwrap().kind, Kind::Text);
        assert!(ui.state.session.undo());
        assert!(ui.state.board.nodes.is_empty());
        assert!(ui.state.session.redo());
        assert_eq!(ui.state.board.nodes.len(), 2);
    }
}

#[test]
fn a_changed_selection_or_revision_cannot_reuse_a_prior_copy_approval() {
    let f = Fixture::new();
    let (mut ui, source, id, target) = project(&f, false, (840., 560.), 1);
    click(&mut ui, "shot-send-copy");
    click(&mut ui, &format!("send-canvas-target-{target}"));
    click(&mut ui, "send-canvas-upstream");
    ui.state.session.selected = vec![source, id];
    step(&mut ui);
    assert!(ui.find("send-canvas-error").is_some());
    click(&mut ui, "send-canvas-apply");
    assert_eq!(ui.state.board.project_nodes().count(), 2);
    ui.state.session.selected = vec![id];
    ui.state
        .session
        .create(Kind::Text, [0., 0.], "插入", "")
        .unwrap();
    step(&mut ui);
    click(&mut ui, "send-canvas-apply");
    assert!(ui.find("send-canvas-error").is_some());
    assert_eq!(ui.state.board.project_nodes().count(), 3);
    key(&mut ui, Key::Escape);
    assert!(ui.find("send-canvas-picker").is_none());
    assert_eq!(ui.state.board.active_canvas_id(), 0);
    ui.state.session.switch_canvas(target).unwrap();
    assert!(ui.state.board.nodes.is_empty());
}

#[test]
fn explicitly_selected_nodes_copy_without_extra_consent_and_keep_the_original_selection() {
    let f = Fixture::new();
    let (mut ui, source, id, target) = project(&f, true, (1370., 932.), 1);
    let selected = vec![source, id];
    ui.state.session.selected = selected.clone();
    ui.state.after_edit();
    step(&mut ui);
    click(&mut ui, "shot-send-copy");
    assert!(ui.find("send-canvas-upstream").is_none());
    click(&mut ui, &format!("send-canvas-target-{target}"));
    ui.update(|_, tx| tx.focus("send-canvas-apply", true));
    step(&mut ui);
    key(&mut ui, Key::Enter);
    assert!(ui.find("send-canvas-picker").is_none());
    assert_eq!(ui.state.session.selected, selected);
    assert_eq!(ui.state.board.project_nodes().count(), 4);
}

#[test]
fn tab_wraps_inside_the_picker_and_enter_copies_only_the_reviewed_set() {
    let f = Fixture::new();
    let (mut ui, _, _, target) = project(&f, true, (840., 560.), 1);
    click(&mut ui, "shot-send-copy");
    for expected in [
        format!("send-canvas-target-{target}"),
        "send-canvas-upstream".to_owned(),
        "send-canvas-apply".to_owned(),
    ] {
        key(&mut ui, Key::Tab);
        ui.update(|_, tx| assert_eq!(tx.focused(), Some(expected.as_str())));
        key(&mut ui, Key::Enter);
    }
    assert!(ui.find("send-canvas-picker").is_none());
    assert_eq!(ui.state.board.project_nodes().count(), 4);
    assert_eq!(ui.state.board.active_canvas_id(), 0);
}
