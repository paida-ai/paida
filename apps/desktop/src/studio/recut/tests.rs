use super::*;
use paida_core::{
    audio::AudioAsset,
    project::{MEDIA, uid},
};
use rune::{Env, Mods, Runtime};
use std::{fs, path::Path};

fn validated(t: &Timing) -> Vec<[u32; 4]> {
    let recipe = Recut {
        node_id: 1,
        take_id: 2,
        ambience_node_id: 3,
        fps: t.fps,
        spans: t.spans(),
        source: None,
    };
    assert_eq!(recipe.validate(), Ok(t.frames));
    let ranges: Vec<_> = recipe
        .spans
        .iter()
        .map(|s| [s.source_start, s.source_end, s.output_start, s.output_end])
        .collect();
    assert_eq!(ranges[0][0], 0);
    assert_eq!(ranges.last().unwrap()[1], t.frames - 1);
    ranges
}

#[test]
fn reproduces_the_six_intervals_with_a_single_nod_and_fixed_endpoints() {
    let mut t = Timing::new(124, 24);
    assert_eq!(validated(&t), vec![[0, 62, 0, 62], [63, 123, 63, 123]]);
    t.remove();
    assert_eq!(validated(&t), vec![[0, 123, 0, 123]]);
    for (source, output) in [(9, 15), (57, 62), (65, 73), (76, 90), (84, 100)] {
        assert!(t.can_add(source));
        t.add(source);
        t.set(Field::Output, output);
    }
    t.set(Field::Skip, 26);
    t.set(Field::Bridge, 10);
    assert_eq!(
        validated(&t),
        vec![
            [0, 9, 0, 15],
            [10, 57, 16, 62],
            [58, 65, 63, 73],
            [66, 76, 74, 90],
            [77, 84, 91, 100],
            [111, 123, 111, 123],
        ]
    );
    assert!(!t.can_add(97), "cannot mark a removed frame");
    assert_eq!(t.nearest_frame(91. / 24.), 91);
}

#[test]
fn all_marker_edits_keep_the_core_recipe_valid_even_at_frame_limits() {
    for frames in [2, 3, 4, 5, 6, 9, 16, 48, 67, 124, 900] {
        for fps in [12, 24, 25, 30, 48, 60] {
            let mut t = Timing::new(frames, fps);
            let mut seed = frames * fps;
            for _ in 0..300 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let at = (seed >> 4) % frames;
                let value = if seed & 1024 == 0 { at } else { u32::MAX };
                if !t.marks.is_empty() {
                    t.selected = (seed as usize >> 2) % t.marks.len();
                }
                match seed % 11 {
                    0 => t.remove(),
                    1 => t.set(Field::Skip, value),
                    2 => t.set(Field::Source, value),
                    3 => t.set(Field::Output, value),
                    4 => t.set(Field::Bridge, value),
                    _ => t.add(at),
                }
                validated(&t);
            }
        }
    }
}

#[test]
fn thirty_one_marks_limit_and_drag_undo_are_non_destructive() {
    let mut draft = Draft::new(900, 60);
    for i in 1..=60 {
        draft.timing.add(i * 3);
    }
    assert_eq!(draft.timing.marks.len(), 31);
    assert!(!draft.timing.can_add(700));
    draft.timing.set(Field::Bridge, 899);
    assert_eq!(draft.timing.current().unwrap().bridge, 60);
    assert_eq!(validated(&draft.timing).len(), 32);
    let mut history = history::History::default();
    let previous = draft.clone();
    history.starting_drag(&draft);
    for i in 0..100 {
        draft.timing.set(Field::Bridge, i / 3);
    }
    history.finish_drag(&mut draft, false);
    let changed = draft.clone();
    history.step(&mut draft, false);
    assert_eq!(draft, previous);
    assert!(!history.available(false));
    history.step(&mut draft, true);
    history.starting_drag(&draft);
    draft.timing.remove();
    history.finish_drag(&mut draft, true);
    assert_eq!(draft, changed);
    validated(&draft.timing);
}

fn keys(s: &Studio, cx: &mut Cx<Studio>) -> El {
    crate::studio::view(s, cx).key_layer(crate::studio::on_key)
}

fn window(test: impl FnOnce(&mut Runtime<Studio>, Sound)) {
    let root = std::env::temp_dir().join(format!("paida-local-cut-{}", uid()));
    let mut s = Studio::open_project(root.clone()).unwrap();
    let name = Path::new(MEDIA).join("clip.mp4");
    fs::create_dir_all(root.join(MEDIA)).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/window.mp4"),
        root.join(&name),
    )
    .unwrap();
    let v = s.board.add(Kind::Video, [0., 0.], "调时");
    let take = Clip::new(23, name, [512, 288], 2.);
    assert!(s.board.receive(v, take.clone()));
    let a = s.board.add(Kind::Audio, [0., 0.], "环境声");
    let sound = Sound { node: a, asset: 25 };
    s.board.nodes.get_mut(&a).unwrap().audio = Some(AudioAsset::new(
        sound.asset,
        Path::new(MEDIA).join("test.wav"),
        3_000,
        vec![8; 12],
    ));
    s.start_comparison(v, 0);
    s.open_recut(Target {
        node: v,
        take: take.id,
    });
    let ed = s.recut.as_mut().unwrap();
    let probe = ed.probe.take().unwrap();
    let source = probe
        .result
        .recv_timeout(Duration::from_secs(35))
        .unwrap()
        .unwrap();
    ed.timeline = Some(Timeline::new(source));
    ed.cursor = 24;
    let mut rt = Runtime::new(s, keys, (840., 560.), Env::new(true, 1.));
    rt.frame(0.);
    test(&mut rt, sound);
    drop(rt);
    fs::remove_dir_all(&root).unwrap();
}

fn draft(s: &Studio) -> &Draft {
    &s.recut.as_ref().unwrap().timeline.as_ref().unwrap().draft
}

#[test]
fn window_close_and_quit_protect_the_draft_and_never_stop_work_implicitly() {
    window(|rt, sound| {
        let rev = rt.state.revision;
        rt.update(|s, tx| {
            assert_eq!(s.on_close_request(tx), rune::CloseResponse::Close);
            s.recut_pick_sound(sound);
            let target = s.recut.as_ref().unwrap().target;
            s.deck.enlarge(target);
            assert_eq!(s.on_close_request(tx), rune::CloseResponse::Defer);
            assert!(!s.deck.expanded());
            assert_eq!(s.recut.as_ref().unwrap().exit, Some(exit::Exit::Window));
            assert!(s.close_project().is_err());
        });
        rt.frame(0.02);
        assert!(rt.find_by_role("button", "继续调整").unwrap().focused);
        rt.click("recut-continue");
        assert_eq!(draft(&rt.state).sound, Some(sound));
        rt.update(|s, tx| {
            assert_eq!(s.on_quit_request(tx), rune::QuitResponse::Defer);
            assert_eq!(s.recut.as_ref().unwrap().exit, Some(exit::Exit::App));
        });
        rt.frame(0.02);
        assert!(rt.find_by_role("button", "放弃并退出").is_ok());
        rt.click("recut-continue");
        rt.update(|s, tx| {
            let ed = s.recut.as_mut().unwrap();
            assert!(ed.exit.is_none() && !ed.discard);
            ed.pending = Some(Pending::Render(51));
            assert_eq!(s.on_quit_request(tx), rune::QuitResponse::Defer);
            let ed = s.recut.as_ref().unwrap();
            assert!(!ed.discard && matches!(ed.pending, Some(Pending::Render(51))));
            assert_eq!(s.revision, rev);
        });
    });
}

#[test]
fn muted_canvas_requires_explicit_unmute_and_listening_does_not_choose() {
    window(|rt, sound| {
        rt.update(|s, _| s.audio.engine.toggle_mute());
        rt.frame(0.02);
        assert!(rt.find_by_role("button", "开声试听 · 环境声").is_ok());
        assert!(rt.state.audio.engine.muted());
        rt.click(&format!("recut-preview-{}", sound.node));
        assert!(!rt.state.audio.engine.muted());
        assert!(draft(&rt.state).sound.is_none());
        assert!(rt.state.recut.as_ref().unwrap().error.is_some());
        assert_eq!(rt.state.jobs.receipts().count(), 0);
    });
}

#[test]
fn role_and_keyboard_edits_stay_local_and_escape_can_keep_the_draft() {
    window(|rt, sound| {
        let rev = rt.state.revision;
        let voice = format!("recut-sound-{}", sound.node);
        let input = rt.find_by_role("button", "保存为新候选").unwrap();
        assert!(input.disabled);
        rt.focus_by_role("button", "重剪时点 · 增加一帧");
        rt.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        rt.frame(0.02);
        assert_eq!(draft(&rt.state).timing.current().unwrap().output, 25);
        rt.click(&voice);
        assert_eq!(draft(&rt.state).sound, Some(sound));
        assert!(rt.state.recut.as_ref().unwrap().recipe(&rt.state).is_ok());
        rt.click("recut-undo");
        assert!(draft(&rt.state).sound.is_none());
        rt.click("recut-redo");
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(0.02);
        assert!(rt.state.recut.as_ref().unwrap().discard);
        rt.click("recut-continue");
        rt.click("recut-splice");
        rt.click("recut-skip-next");
        assert_eq!(draft(&rt.state).timing.current().unwrap().skip, 1);
        rt.click("recut-back");
        rt.click("recut-discard");
        assert!(rt.state.recut.is_none());
        assert!(rt.state.compare.is_some());
        assert_eq!(rt.state.revision, rev);
        assert_eq!(rt.state.jobs.receipts().count(), 0);
    });
}

#[test]
fn failed_save_preserves_the_edit_and_stale_or_short_audio_blocks_submission() {
    window(|rt, sound| {
        let s = &mut rt.state;
        s.recut_pick_sound(sound);
        s.recut_nudge(Field::Output, 5);
        let before = draft(s).clone();
        s.save_recut();
        assert!(s.recut.as_ref().unwrap().error.is_some());
        assert_eq!(draft(s), &before);
        let mut replacement = sound::resolve(s, sound).unwrap().clone();
        replacement.duration_ms = 410;
        s.board.nodes.get_mut(&sound.node).unwrap().audio = Some(replacement.clone());
        assert!(
            s.recut
                .as_ref()
                .unwrap()
                .recipe(s)
                .unwrap_err()
                .contains("太短")
        );
        replacement.id += 1;
        replacement.duration_ms = 2_100;
        s.board.nodes.get_mut(&sound.node).unwrap().audio = Some(replacement);
        assert!(
            s.recut
                .as_ref()
                .unwrap()
                .recipe(s)
                .unwrap_err()
                .contains("变更")
        );
        s.save_recut();
        assert_eq!(s.jobs.receipts().count(), 0);
        assert_eq!(draft(s), &before);
    });
}

#[test]
fn slider_commits_one_edit_across_many_moves_then_undo_restores_the_marker() {
    window(|rt, _| {
        let before = draft(&rt.state).clone();
        let [x, y, w, h] = rt.presented("recut-output-slider").unwrap().0;
        let middle = y + h * 0.5;
        rt.pointer_down(x + w * 0.45, middle);
        rt.pointer_move(x + w * 0.60, middle);
        rt.pointer_move(x + w * 0.70, middle);
        rt.pointer_up(x + w * 0.70, middle);
        rt.frame(0.02);
        assert!(draft(&rt.state).timing.current().unwrap().output > 28);
        rt.click("recut-undo");
        assert_eq!(draft(&rt.state), &before);
        assert!(
            !rt.state
                .recut
                .as_ref()
                .unwrap()
                .timeline
                .as_ref()
                .unwrap()
                .history
                .available(false)
        );
    });
}
