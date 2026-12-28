use super::super::tests::bounds;
use super::*;
use crate::studio::view as desktop;
use paida_core::project::{MEDIA, uid};
use rune::{Env, Runtime};
use std::{fs, path::Path};

const SIZE: (f32, f32) = (840., 560.);

fn target(take: u64) -> Target {
    Target { node: 3, take }
}

fn take(id: u64, base: u64, start: u32, end: u32) -> Clip {
    let path = Path::new(MEDIA).join(format!("retake-{id}.mp4"));
    let mut clip = Clip::new(id, path, [512, 288], 2.);
    clip.prompt = Some("局部重拍 · 不应公开提示词".to_owned());
    clip.retake = Some(
        serde_json::from_value(serde_json::json!({
            "source_take_id":base, "patch_node_id":99, "patch_take_id":100,
            "start":start, "end":end, "fps":24, "source_frames":48,
            "patch_start":0, "patch_end":end.saturating_sub(start), "patch_fps":24,
            "patch_frames":48, "fit":"exact", "kept_audio":true, "copied_surroundings":true,
            "source_sha256":"a".repeat(64), "patch_sha256":"b".repeat(64),
        }))
        .unwrap(),
    );
    clip
}

fn add(s: &mut Studio, clip: Clip) {
    assert!(s.board.receive(3, clip));
}

struct Project(PathBuf);
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Only the ordinary editor is exercised here. Playback fixtures use the
// same 2 s sample movie with different saved edit records. They are never
// used to present a rendered or an externally generated result.
fn example(test: impl FnOnce(Runtime<Studio>)) {
    let root = Project(std::env::temp_dir().join(format!("paida-review-{}", uid())));
    let mut s = Studio::open_sample(root.0.clone()).unwrap();
    fs::create_dir_all(s.root.join(MEDIA)).unwrap();
    for clip in [take(3, 1, 2, 9), take(4, 1, 2, 9)] {
        fs::copy(s.root.join("samples/window.mp4"), s.root.join(&clip.file)).unwrap();
        add(&mut s, clip);
    }
    s.start_comparison(3, 1);
    let mut rt = Runtime::new(s, desktop, SIZE, Env::new(false, 1.));
    rt.frame(0.02);
    test(rt);
}

fn shown(s: &Studio) -> Pair {
    let Some(Panel::Playback(pair)) = current(s) else {
        panic!("expected a related pair")
    };
    pair
}

#[test]
fn handles_are_clamped_to_the_movie_and_cuts_use_exclusive_ends() {
    let gym = Cut {
        start: 361,
        end: 409,
        frames: 624,
        fps: 24,
    };
    assert_eq!((gym.lead(), gym.tail()), (325, 445));
    assert!(gym.includes(325. / 24.));
    assert!(!gym.includes(445. / 24.));
    assert!(gym.caption().contains("15.042–17.042"));
    assert!(gym.caption().contains("13.542–18.542"));
    let father = Cut {
        start: 562,
        end: 619,
        frames: 648,
        fps: 24,
    };
    assert_eq!((father.lead(), father.tail()), (526, 648));
    let full = Cut {
        start: 0,
        end: 648,
        ..father
    };
    assert_eq!((full.lead(), full.tail()), (0, 648));
    assert!(full.frame_seek(0) >= 0. && full.frame_seek(0) < 1. / 24.);
    assert!(full.frame_seek(648) < 27.);
    assert!(full.frame_seek(648) >= 647. / 24.);
}

#[test]
fn linked_footage_availability_does_not_depend_on_the_patch_node() {
    let mut s = Studio::demo();
    let other = take(3, 1, 2, 9);
    let meta = clip_meta(&s, &other);
    assert!(meta.starts_with("局部重拍"));
    assert!(meta.contains("原声保留"));
    assert!(!meta.contains("不应公开") && !meta.contains("retake-"));
    add(&mut s, other);
    assert!(s.board.get(99).is_none());
    assert!(set_pair(&mut s, target(1), target(3)));
    let pair = shown(&s);
    assert_eq!(pair.name(pair.left), "原片");
    assert_eq!(pair.name(pair.right), "补拍");
    assert_eq!(reviewed_retake(&s, target(1)), Some(target(3)));
    assert_eq!(reviewed_retake(&s, target(3)), None);
    assert_eq!(pair.target(&s, transport::Command::In), target(3));
    assert!(set_pair(&mut s, target(3), target(1)));
    let reversed = shown(&s);
    assert_eq!(reversed.name(reversed.left), "补拍");
    assert_eq!(reversed.name(reversed.right), "原片");
    assert_eq!(reviewed_retake(&s, target(1)), Some(target(3)));
    assert_eq!(reversed.target(&s, transport::Command::Out), target(3));
    s.compare_grid = true;
    assert_eq!(reviewed_retake(&s, target(1)), None);
}

#[test]
fn a_shared_audio_tail_cannot_extend_the_visual_review() {
    let mut s = Studio::demo();
    add(
        &mut s,
        Clip::new(40, "samples/window.mp4".into(), [512, 288], 2.125),
    );
    let mut replacement = take(41, 40, 35, 48);
    replacement.duration = 2.125;
    add(&mut s, replacement);
    assert!(set_pair(&mut s, target(40), target(41)));
    let cut = shown(&s).cut;
    assert_eq!(cut.time(cut.tail()), 2.);
    let mut silent = take(42, 40, 35, 48);
    silent.duration = 2.125;
    silent.retake.as_mut().unwrap().kept_audio = false;
    add(&mut s, silent);
    assert!(set_pair(&mut s, target(40), target(42)));
    assert!(current(&s).is_none());
}

#[test]
fn malformed_records_and_unrelated_clips_do_not_offer_misleading_ranges() {
    let mut s = Studio::demo();
    let mut broken = take(3, 1, 0, 9);
    broken.retake.as_mut().unwrap().fps = 0;
    add(&mut s, broken);
    add(&mut s, take(4, 72, 3, 9));
    add(&mut s, take(5, 1, 40, 50));
    let mut changed = take(6, 1, 3, 9);
    changed.duration = 1.;
    add(&mut s, changed);
    for t in 2..=6 {
        assert!(set_pair(&mut s, target(1), target(t)));
        assert!(current(&s).is_none());
    }
}

#[test]
fn linked_patch_returns_to_its_source_while_other_actions_are_independent() {
    let mut s = Studio::demo();
    let node = s
        .board
        .add(crate::canvas::Kind::Video, [0., 0.], "补拍镜头");
    let patch = Clip::new(42, "samples/turn.mp4".into(), [512, 288], 2.);
    assert!(s.board.receive(node, patch));
    s.board.nodes.get_mut(&node).unwrap().retake_plan = Some(
        serde_json::from_value(serde_json::json!({
            "node_id":3, "take_id":1, "start":8, "end":24, "fps":24,
            "first_frame":7, "last_frame":24, "digest":"a".repeat(64)
        }))
        .unwrap(),
    );
    s.start_comparison(node, 0);
    let mut rt = Runtime::new(s, desktop, SIZE, Env::new(true, 1.));
    rt.frame(0.02);
    let action = "补回原片 · V1";
    assert!(rt.find_by_role("button", action).unwrap().focusable);
    let source = rt
        .state
        .board
        .get(3)
        .unwrap()
        .roll
        .clip(1)
        .unwrap()
        .file
        .clone();
    rt.state.missing.insert(source);
    refresh(&mut rt);
    let disabled = rt.find_by_role("button", action).unwrap();
    assert!(disabled.disabled && !disabled.focusable);
    assert!(
        rt.find_by_role("button", "本地重剪 · V1")
            .unwrap()
            .focusable
    );
}

#[test]
fn same_frame_range_alone_never_establishes_common_lineage() {
    let mut s = Studio::demo();
    add(&mut s, take(3, 1, 4, 9));
    add(&mut s, take(4, 2, 4, 9));
    add(&mut s, take(5, 1, 4, 10));
    add(&mut s, take(6, 1, 4, 9));
    for id in [4, 5] {
        assert!(set_pair(&mut s, target(3), target(id)));
        assert!(matches!(
            current(&s),
            Some(Panel::Restore([Some(_), Some(_)]))
        ));
    }
    assert!(set_pair(&mut s, target(3), target(6)));
    let pair = shown(&s);
    assert_eq!(pair.source, target(1));
    assert_eq!(pair.name(pair.left), "左侧");
    assert_eq!(pair.name(pair.right), "右侧");
    assert_eq!(reviewed_retake(&s, target(1)), None);
    assert_eq!(reviewed_retake(&s, target(3)), None);
    assert!(set_pair(&mut s, target(4), target(6)));
    transport::apply(&mut s, pair, transport::Command::Play(target(6)));
    assert!(s.deck.active().is_none());
}

#[test]
fn all_local_review_actions_fit_both_themes_and_small_windows() {
    for size in [SIZE, (1370., 932.), (1440., 560.)] {
        for dark in [false, true] {
            let mut s = Studio::demo();
            add(&mut s, take(3, 1, 2, 9));
            assert!(set_pair(&mut s, target(1), target(3)));
            let mut rt = Runtime::new(s, desktop, size, Env::new(dark, 1.));
            rt.frame(0.02);
            bounds(
                &rt,
                size,
                &[
                    "recut-3-1",
                    "retake-3-1",
                    "compare-title-3-1",
                    "recut-3-3",
                    "retake-3-3",
                    "compare-title-3-3",
                    "compare-reference-3-3",
                    "movie-3-1",
                    "movie-3-3",
                    "choose-3-3",
                    "compare-context-left",
                    "compare-context-range",
                    "compare-context-right",
                    "compare-context-in",
                    "compare-context-out",
                    "compare-match-time",
                    "compare-match-status",
                    "compare-strip-3",
                ],
            );
            for title in ["连播原片", "入点", "出点", "连播补拍", "局部重拍 · V3"]
            {
                let action = rt.find_by_role("button", title).unwrap();
                assert!(action.focusable && !action.disabled);
            }
        }
    }
}

#[test]
fn separate_parent_comparison_and_pin_do_not_change_selection() {
    example(|mut rt| {
        let rev = rt.state.revision;
        rt.click("compare-reference-3-3");
        rt.click("compare-strip-4");
        let pair = shown(&rt.state);
        assert_eq!((pair.left, pair.right), (target(3), target(4)));
        rt.click("compare-strip-2");
        assert!(rt.find("compare-context-left").is_none());
        assert!(rt.find("compare-source-3-3").is_some());
        rt.click("compare-source-3-3");
        let restored = shown(&rt.state);
        assert_eq!((restored.left, restored.right), (target(1), target(3)));
        assert_eq!(rt.state.revision, rev);
        assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
    });
}

#[test]
fn review_uses_a_single_deck_and_manual_seek_discards_the_stop_point() {
    example(|mut rt| {
        let rev = rt.state.revision;
        rt.click("compare-context-in");
        assert_eq!(rt.state.deck.active(), Some(target(3)));
        assert_eq!(rt.state.deck.mode(), Mode::Paused);
        assert!(rt.state.compare_context.is_some());
        rt.click("compare-context-left");
        assert_eq!(rt.state.deck.active(), Some(target(1)));
        assert_eq!(rt.state.deck.mode(), Mode::Playing);
        assert!(rt.state.player_for(target(3)).is_none());
        rt.click("compare-context-out");
        assert_eq!(rt.state.deck.mode(), Mode::Paused);
        assert_eq!(rt.state.deck.active(), Some(target(1)));
        assert!(handoff(&rt.state, target(1), target(3), 0.5).is_some());
        assert!(handoff(&rt.state, target(1), target(3), 1.96).is_none());
        assert!(handoff(&rt.state, target(1), target(2), 0.5).is_none());
        rt.click("compare-context-right");
        assert_eq!(rt.state.deck.active(), Some(target(3)));
        assert_eq!(rt.state.deck.mode(), Mode::Playing);
        assert!(rt.state.player_for(target(1)).is_none());
        rt.state.seek_media(target(3), 1.2, false);
        assert!(rt.state.compare_context.is_none());
        assert_eq!(rt.state.revision, rev);
    });
}

#[test]
fn explicit_adoption_is_undoable_and_comparison_can_be_reopened() {
    example(|mut rt| {
        rt.click("compare-context-left");
        rt.click("compare-mode-grid");
        assert!(rt.state.compare_context.is_none());
        assert!(rt.state.deck.active().is_none());
        rt.click("compare-mode-ab");
        rt.click("choose-3-3");
        assert!(rt.state.compare.is_none());
        assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 3);
        rt.state.undo();
        assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
        assert_eq!(rt.state.jobs.message, "已撤销选片，主视频为 V1");
        rt.state.redo();
        assert_eq!(rt.state.jobs.message, "已重做选片，主视频为 V3");
        rt.state.flush().unwrap();
        let root = rt.state.root.clone();
        drop(rt);
        let mut reopened = Studio::open_sample(root).unwrap();
        let roll = &reopened.board.get(3).unwrap().roll;
        assert_eq!(roll.main().unwrap().id, 3);
        assert_eq!(roll.len(), 4);
        reopened.start_comparison(3, 0);
        assert_eq!(shown(&reopened).source, target(1));
    });
}

fn refresh(rt: &mut Runtime<Studio>) {
    rt.frame(0.);
    rt.invalidate();
    rt.frame(0.);
}

fn picture(s: &Studio) -> u32 {
    (s.shown_time().expect("a decoded picture") * 24. + 1e-5).floor() as u32
}

fn play_to_stop(rt: &mut Runtime<Studio>) {
    for _ in 0..72 {
        rt.frame(1. / 24.);
        let mut stopped = false;
        rt.update(|s, tx| stopped = tick(s, tx));
        if stopped {
            refresh(rt);
            assert!(rt.state.compare_context.is_none());
            assert_eq!(rt.state.deck.mode(), Mode::Paused);
            return;
        }
    }
    panic!("review did not stop in the bounded sample movie");
}

#[test]
fn both_sides_show_and_seek_the_same_frame_even_for_a_clipped_pts() {
    example(|rt| {
        let (base, altered) = (target(1), target(3));
        let pts = 4.5 / 24.;
        for (from, to) in [(base, altered), (altered, base)] {
            let (shown, seek) = picture_times(&rt.state, from, to, pts);
            assert_eq!(shown, 4. / 24.);
            assert!(seek > shown && seek < 5. / 24.);
        }
        assert_eq!(picture_times(&rt.state, base, target(4), pts), (pts, pts));
    });
}

#[test]
fn cue_switch_and_stop_use_the_decoded_picture_clock() {
    example(|mut rt| {
        rt.click("compare-context-in");
        refresh(&mut rt);
        assert_eq!(picture(&rt.state), 2);
        let version = rt.state.revision;
        rt.click("compare-match-time");
        refresh(&mut rt);
        assert_eq!(rt.state.deck.active(), Some(target(1)));
        assert_eq!(rt.state.deck.mode(), Mode::Paused);
        assert_eq!(picture(&rt.state), 2);
        rt.click("compare-context-out");
        refresh(&mut rt);
        assert_eq!(picture(&rt.state), 9);
        rt.click("compare-context-right");
        play_to_stop(&mut rt);
        // Tail = exclusive cut end 9 plus 36 frames of context.
        assert_eq!(picture(&rt.state), 44);
        assert_eq!(rt.state.revision, version);
    });
}

#[test]
fn a_retake_to_the_end_stops_and_switches_on_the_final_picture() {
    example(|mut rt| {
        let clip = take(5, 1, 35, 48);
        let root = &rt.state.root;
        fs::copy(root.join("samples/window.mp4"), root.join(&clip.file)).unwrap();
        add(&mut rt.state, clip);
        assert!(set_pair(&mut rt.state, target(1), target(5)));
        refresh(&mut rt);
        rt.click("compare-context-left");
        play_to_stop(&mut rt);
        assert_eq!(picture(&rt.state), 47);
        rt.click("compare-context-out");
        refresh(&mut rt);
        rt.click("compare-match-time");
        refresh(&mut rt);
        assert_eq!(rt.state.deck.active(), Some(target(5)));
        assert_eq!(picture(&rt.state), 47);
    });
}

#[test]
fn missing_media_cannot_be_implicitly_reviewed_or_adopted() {
    example(|mut rt| {
        let prior = rt.state.revision;
        let file = rt
            .state
            .board
            .get(3)
            .unwrap()
            .roll
            .clip(3)
            .unwrap()
            .file
            .clone();
        fs::remove_file(rt.state.root.join(&file)).unwrap();
        rt.click("compare-context-right");
        assert!(rt.state.deck.active().is_none());
        assert!(rt.state.missing.contains(&file));
        for key in [
            "compare-context-right",
            "compare-context-in",
            "choose-3-3",
            "retake-3-3",
        ] {
            let button = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap();
            assert!(button.disabled && !button.focusable, "{key}");
        }
        assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
        assert_eq!(rt.state.revision, prior);
    });
}
