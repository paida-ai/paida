use super::{Clip, Studio, clip_meta};
use crate::studio::view;
use rune::{Env, Key, KeyEvent, Runtime};

fn window(size: (f32, f32), dark: bool, grid: bool) -> Runtime<Studio> {
    let mut s = Studio::demo();
    let extra = Clip::new(77, "samples/window.mp4".into(), [512, 288], 2.);
    assert!(s.board.receive(3, extra));
    s.compare = Some((3, 1));
    s.compare_grid = grid;
    let mut rt = Runtime::new(s, view, size, Env::new(dark, 1.));
    rt.frame(0.02);
    rt
}

pub(super) fn bounds(rt: &Runtime<Studio>, size: (f32, f32), keys: &[&str]) {
    for (i, &key) in keys.iter().enumerate() {
        let [x, y, w, h] = rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0;
        assert!(
            x >= -0.1 && y >= -0.1 && x + w <= size.0 + 0.1 && y + h <= size.1 + 0.1,
            "{key} outside {size:?}: {x} {y} {w} {h}"
        );
        for &other in &keys[..i] {
            let [a, b, c, d] = rt.presented(other).unwrap().0;
            assert!(
                x + w <= a || a + c <= x || y + h <= b || b + d <= y,
                "{key} overlaps {other} at {size:?}"
            );
        }
    }
}

#[test]
fn recut_and_choose_have_distinct_targets_on_each_take() {
    for size in [(840., 560.), (1360., 850.), (1440., 560.)] {
        for dark in [false, true] {
            let mut rt = window(size, dark, false);
            bounds(
                &rt,
                size,
                &[
                    "movie-3-1",
                    "movie-3-77",
                    "recut-3-1",
                    "recut-3-77",
                    "retake-3-1",
                    "retake-3-77",
                    "choose-3-77",
                    "compare-match-time",
                    "compare-match-status",
                    "compare-strip-77",
                    "prev-take",
                    "next-take",
                ],
            );
            assert!(rt.find("choose-3-1").is_none());
            assert!(rt.find("recut-3-2").is_none());
            assert!(rt.find_by_role("button", "同刻切换").unwrap().disabled);
            rt.click("compare-mode-grid");
            bounds(
                &rt,
                size,
                &[
                    "movie-3-1",
                    "movie-3-2",
                    "movie-3-77",
                    "recut-3-1",
                    "recut-3-2",
                    "recut-3-77",
                    "retake-3-1",
                    "retake-3-2",
                    "retake-3-77",
                    "choose-3-2",
                    "choose-3-77",
                ],
            );
            for title in ["本地重剪", "局部重拍"] {
                for version in 1..=3 {
                    let name = format!("{title} · V{version}");
                    let button = rt.find_by_role("button", &name).unwrap();
                    assert!(button.focusable && !button.disabled);
                }
            }
            assert!(rt.find("compare-match-time").is_none());
            assert!(rt.find("choose-3-1").is_none());
            assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
        }
    }
}

#[test]
fn navigation_and_keyboard_focus_do_not_adopt_a_candidate() {
    let mut rt = window((840., 560.), false, false);
    let revision = rt.state.revision;
    rt.click("compare-strip-2");
    assert!(rt.find("recut-3-2").is_some());
    assert!(rt.find("recut-3-77").is_none());
    rt.focus_by_role("button", "本地重剪 · V2");
    assert!(rt.find_by_role("button", "本地重剪 · V2").unwrap().focused);
    rt.click("compare-mode-grid");
    rt.focus_by_role("button", "设为主版本 · V3");
    assert_eq!(rt.state.revision, revision);
    assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Default::default(),
    });
    rt.frame(0.02);
    assert!(rt.state.compare.is_none());
    assert!(!rt.state.compare_grid);
    let roll = &rt.state.board.get(3).unwrap().roll;
    assert_eq!(roll.main().unwrap().id, 77);
    assert_eq!(roll.len(), 3);
    rt.state.undo();
    assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
}

#[test]
fn space_targets_a_visible_take_even_when_the_selected_main_is_offscreen() {
    use crate::video::Target;
    let mut rt = window((840., 560.), true, false);
    let s = &mut rt.state;
    s.selected = vec![3];
    let left = Target { node: 3, take: 2 };
    let right = Target { node: 3, take: 77 };
    assert!(super::set_pair(s, left, right));
    let space = KeyEvent {
        key: Key::Text(" ".into()),
        mods: Default::default(),
    };
    assert!(super::playback::player_key(s, &space));
    assert_eq!(s.deck.active(), Some(right));
    s.deck.pause(left);
    assert_eq!(super::play_target(s), Some(left));
    s.deck.stop();
    s.board
        .receive(3, Clip::new(88, "samples/turn.mp4".into(), [512, 288], 2.));
    s.compare = Some((3, 1));
    s.compare_grid = true;
    assert!(super::playback::player_key(s, &space));
    assert_eq!(s.deck.active(), Some(left));
    assert_eq!(s.board.get(3).unwrap().roll.main().unwrap().id, 1);
}

#[test]
fn disappearing_candidate_blocks_adoption_and_recut() {
    let mut rt = window((840., 560.), false, false);
    let revision = rt.state.revision;
    // Point this disposable preview session at a root with no assets.
    rt.state.session.root = rt.state.session.root.join("samples/window.mp4");
    rt.click("choose-3-77");
    assert_eq!(rt.state.revision, revision);
    assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
    assert!(rt.state.compare.is_some());
    for key in ["choose-3-77", "recut-3-77", "retake-3-77"] {
        let button = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap();
        assert!(button.disabled && !button.focusable);
    }
}

#[test]
fn local_recut_shows_its_origin_without_prompt_or_file_details() {
    let s = Studio::demo();
    let rel = std::path::Path::new(paida_core::project::MEDIA).join("recut-42.mp4");
    let mut clip = Clip::new(3, rel, [640, 360], 5.17);
    clip.prompt = Some("本地重剪 · 24 帧/秒 · 环境声节点 17".into());
    let meta = clip_meta(&s, &clip);
    assert!(meta.starts_with("本地重剪 · 640×360"));
    assert!(!meta.contains("recut-42") && !meta.contains("节点"));
    let mut raw = clip.clone();
    raw.prompt = None;
    assert!(clip_meta(&s, &raw).contains("本地导入"));
}

#[test]
fn a_single_main_take_can_be_recut_without_a_comparison_partner() {
    let mut s = Studio::demo();
    let node = s
        .board
        .add(crate::canvas::Kind::Video, [0., 0.], "单版视频");
    assert!(s.board.receive(
        node,
        Clip::new(88, "samples/turn.mp4".into(), [512, 288], 2.)
    ));
    s.compare = Some((node, 0));
    let mut rt = Runtime::new(s, view, (840., 560.), Env::new(true, 1.));
    rt.frame(0.02);
    assert!(rt.find(&format!("recut-{node}-88")).is_some());
    assert!(rt.find(&format!("retake-{node}-88")).is_some());
    assert!(rt.find(&format!("choose-{node}-88")).is_none());
    assert!(rt.find("compare-match-time").is_none());
}

fn take(id: u64) -> super::Target {
    super::Target { node: 3, take: id }
}

#[test]
fn pinning_two_non_main_takes_and_restoring_the_main_is_only_a_view_change() {
    let size = (840., 560.);
    let mut rt = window(size, true, false);
    let revision = rt.state.revision;
    rt.click("compare-reference-3-77");
    assert_eq!(rt.state.compare_reference, Some(take(77)));
    assert_eq!(rt.state.compare, Some((3, 0)));
    assert!(rt.find("choose-3-1").is_none());
    assert!(rt.find("choose-3-77").is_some());
    rt.click("compare-strip-2");
    assert_eq!(rt.state.compare, Some((3, 1)));
    bounds(
        &rt,
        size,
        &[
            "compare-reference-main",
            "compare-reference-3-2",
            "compare-title-3-2",
            "compare-title-3-77",
            "recut-3-2",
            "recut-3-77",
            "retake-3-2",
            "retake-3-77",
            "movie-3-2",
            "movie-3-77",
            "choose-3-2",
            "choose-3-77",
            "compare-match-time",
        ],
    );
    assert!(rt.find("movie-3-1").is_none());
    rt.click("compare-mode-grid");
    rt.click("compare-mode-ab");
    assert_eq!(rt.state.compare_reference, Some(take(77)));
    assert_eq!(rt.state.compare, Some((3, 1)));
    rt.click("compare-reference-main");
    assert_eq!(rt.state.compare_reference, None);
    assert!(rt.find("movie-3-1").is_some());
    assert!(rt.find("movie-3-2").is_some());
    rt.click("compare-reference-3-2");
    rt.click("close-history");
    assert_eq!(rt.state.compare_reference, None);
    assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
    assert_eq!(rt.state.revision, revision);
}

#[test]
fn new_recut_is_paired_with_source_by_take_id_without_adopting_either() {
    let mut rt = window((840., 560.), false, true);
    let revision = rt.state.revision;
    assert!(super::set_pair(&mut rt.state, take(2), take(77)));
    rt.invalidate();
    rt.frame(0.02);
    assert!(rt.find("movie-3-1").is_none());
    assert!(rt.find("choose-3-2").is_some());
    assert!(rt.find("choose-3-77").is_some());
    let other = super::Target { node: 12, take: 77 };
    for (source, candidate) in [
        (take(2), take(2)),
        (take(88), take(77)),
        (take(2), take(88)),
        (take(2), other),
    ] {
        assert!(!super::set_pair(&mut rt.state, source, candidate));
        assert_eq!(rt.state.compare_reference, Some(take(2)));
        assert_eq!(rt.state.compare, Some((3, 1)));
    }
    assert_eq!(rt.state.revision, revision);
    rt.click("choose-3-2");
    assert_eq!(rt.state.compare_reference, None);
    assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 2);
}

#[test]
fn open_editor_from_each_layout_and_leave_the_roll_untouched() {
    for grid in [false, true] {
        for id in [1, 77] {
            let mut rt = window((840., 560.), grid, grid);
            let revision = rt.state.revision;
            rt.click(&format!("recut-3-{id}"));
            assert!(rt.state.recut.is_some());
            assert_eq!(rt.state.revision, revision);
            assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
            assert_eq!(rt.state.board.get(3).unwrap().roll.len(), 3);
        }
    }
}

#[test]
fn two_wide_grid_cards_leave_room_for_the_toolbar_and_tip() {
    let size = (1440., 560.);
    let mut s = Studio::demo();
    s.compare = Some((3, 0));
    s.compare_grid = true;
    let mut rt = Runtime::new(s, view, size, Env::new(false, 1.));
    rt.frame(0.02);
    bounds(
        &rt,
        size,
        &[
            "compare-grid-tip",
            "compare-mode-grid",
            "movie-3-1",
            "movie-3-2",
            "recut-3-1",
            "recut-3-2",
            "choose-3-2",
            "next-take",
        ],
    );
    assert!(rt.presented("compare-grid-tip").unwrap().0[1] > 64.);
}
