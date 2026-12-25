use super::layout::{
    LayoutSpec, MovieLayout, Rect, Tier, TimeMode, format_time, separate, time_block_width, within,
};
use crate::{
    canvas::Viewport,
    studio::{Studio, view},
    video::{Clip, Mode, Target},
};
use rune::{Env, Runtime};

fn offset_rect(origin: [f32; 2], r: Rect) -> Rect {
    [origin[0] + r[0], origin[1] + r[1], r[2], r[3]]
}

fn rect_of(rt: &Runtime<Studio>, key: &str) -> Rect {
    rt.presented(key)
        .unwrap_or_else(|| panic!("missing element {key}"))
        .0
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

fn demo_at_card_width(target_w: f32, selected: bool, dark: bool) -> Runtime<Studio> {
    let mut s = Studio::demo();
    let zoom = target_w / 576.;
    let node = s.board.get(3).unwrap().clone();
    let cx = node.pos[0] + node.size[0] * 0.5;
    let cy = node.pos[1] + node.size[1] * 0.5;
    s.board.view = Viewport {
        zoom,
        offset: [680. - cx * zoom, 390. - cy * zoom],
    };
    s.editor.initial_view = None;
    if !selected {
        s.session.selected.clear();
        s.sync_text();
    }
    let mut rt = Runtime::new(s, view, (1360., 850.), Env::new(dark, 1.));
    rt.frame(0.);
    rt
}

#[test]
fn layout_invariants_hold_across_zoom_tiers_and_aspect_ratios() {
    let sizes = [
        (24., 14.),
        (42., 24.),
        (44., 25.),
        (56., 32.),
        (64., 36.),
        (84., 50.),
        (96., 54.),
        (110., 62.),
        (135., 76.),
        (140., 78.),
        (165., 93.),
        (200., 112.),
        (212., 119.),
        (276., 155.),
        (320., 180.),
        (424., 238.),
        (576., 324.),
        (840., 472.),
        (1360., 850.),
        // Portrait & square cards
        (62., 110.),
        (93., 165.),
        (119., 212.),
        (238., 424.),
        (120., 120.),
        (220., 220.),
    ];
    for (w, h) in sizes {
        for take_count in [1usize, 2, 12] {
            for audition in [false, true] {
                for has_hours in [false, true] {
                    let layout = MovieLayout::compute(
                        w,
                        h,
                        LayoutSpec {
                            large: false,
                            compare: false,
                            take_count,
                            audition,
                            has_hours,
                        },
                    );
                    if let Some(tb) = layout.takes {
                        assert!(
                            within(w, h, tb.rect),
                            "takes out of bounds at {w}x{h}: {:?}",
                            tb.rect
                        );
                    }
                    if let Some(pm) = layout.play_mark {
                        assert!(
                            within(w, h, pm.rect),
                            "play_mark out of bounds at {w}x{h}: {:?}",
                            pm.rect
                        );
                        if let Some(tb) = layout.takes {
                            assert!(
                                separate(pm.rect, tb.rect, 1.),
                                "play_mark overlapped takes at {w}x{h}: {:?} vs {:?}",
                                pm.rect,
                                tb.rect
                            );
                        }
                    }
                    if let Some(aud) = layout.audition {
                        assert!(
                            within(w, h, aud.rect),
                            "audition out of bounds at {w}x{h}: {:?}",
                            aud.rect
                        );
                        if let Some(tb) = layout.takes {
                            assert!(
                                separate(aud.rect, tb.rect, 2.),
                                "audition overlapped takes at {w}x{h}"
                            );
                        }
                        if let Some(ctrl) = layout.controls {
                            assert!(
                                separate(aud.rect, ctrl.bar, 1.),
                                "audition overlapped controls at {w}x{h}"
                            );
                        }
                    }
                    if let Some(ctrl) = layout.controls {
                        assert!(within(w, h, ctrl.bar), "bar out of bounds at {w}x{h}");
                        let origin = [ctrl.bar[0], ctrl.bar[1]];
                        let toggle = offset_rect(origin, ctrl.toggle);
                        let expand = offset_rect(origin, ctrl.expand);
                        let scrub = offset_rect(origin, ctrl.scrub);
                        for r in [toggle, expand, scrub] {
                            assert!(
                                within(w, h, r),
                                "control rect {r:?} out of bounds at {w}x{h}"
                            );
                        }
                        assert!(
                            separate(toggle, expand, 2.),
                            "toggle overlapped expand at {w}x{h}: {toggle:?} vs {expand:?}"
                        );
                        assert!(
                            separate(toggle, scrub, 0.) && separate(expand, scrub, 0.),
                            "buttons overlapped scrub at {w}x{h}"
                        );
                        if let Some(m) = ctrl.mute {
                            let mute = offset_rect(origin, m);
                            assert!(within(w, h, mute), "mute out of bounds at {w}x{h}");
                            assert!(
                                separate(toggle, mute, 2.)
                                    && separate(mute, expand, 2.)
                                    && separate(mute, scrub, 0.),
                                "mute overlapped sibling at {w}x{h}: {toggle:?} {mute:?} {expand:?} {scrub:?}"
                            );
                        }
                        if let Some(tb) = layout.takes {
                            assert!(
                                separate(tb.rect, ctrl.bar, 1.),
                                "takes overlapped controls bar at {w}x{h}: {:?} vs {:?}",
                                tb.rect,
                                ctrl.bar
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn target_zoom_tiers_expose_expected_controls_and_time_readouts() {
    let spec = |take_count| LayoutSpec {
        large: false,
        compare: false,
        take_count,
        audition: false,
        has_hours: false,
    };

    // 10% micro thumbnail: non-clickable body, exposes play mark & candidate indicator.
    let micro = MovieLayout::compute(44., 25., spec(2));
    assert_eq!(micro.tier, Tier::Micro);
    assert!(!micro.clickable_body);
    assert!(micro.controls.is_none());
    assert!(micro.play_mark.is_some());
    assert!(micro.takes.is_some_and(|b| !b.clickable));

    // 26% mini (110x62): clickable candidate badge + icon controls + interactive progress.
    let mini = MovieLayout::compute(110., 62., spec(2));
    assert_eq!(mini.tier, Tier::Mini);
    assert!(mini.clickable_body);
    assert!(mini.takes.is_some_and(|b| b.clickable));
    assert!(mini.play_mark.is_some());
    let mc = mini.controls.expect("mini controls");
    assert_eq!(mc.time_mode, TimeMode::None);
    assert!(mc.mute.is_some());
    assert!(mc.scrub_interactive);

    // 39% compact (165x93): toggle + elapsed time, mute, expand, scrub.
    let compact = MovieLayout::compute(165., 93., spec(2));
    assert_eq!(compact.tier, Tier::Compact);
    let cc = compact.controls.expect("compact controls");
    assert_eq!(cc.time_mode, TimeMode::ElapsedOnly);
    assert!(cc.mute.is_some());

    // 50% medium (212x119): toggle + elapsed/total time, mute, expand, scrub.
    let medium = MovieLayout::compute(212., 119., spec(2));
    assert_eq!(medium.tier, Tier::Medium);
    let medc = medium.controls.expect("medium controls");
    assert_eq!(medc.time_mode, TimeMode::ElapsedTotal);
    assert!(medc.mute.is_some());

    // 100% standard (424x238): exact panel::edge_tools candidate badge slot + full transport.
    let std_card = MovieLayout::compute(424., 238., spec(2));
    assert_eq!(std_card.tier, Tier::Standard);
    let tb = std_card.takes.expect("standard takes");
    assert_eq!(
        tb.rect,
        [
            424. - paida_ui::tokens::metrics::VIDEO_TAKES_INSET
                - paida_ui::tokens::metrics::VIDEO_TAKES_WIDTH,
            paida_ui::tokens::metrics::VIDEO_TAKES_INSET,
            paida_ui::tokens::metrics::VIDEO_TAKES_WIDTH,
            paida_ui::tokens::metrics::VIDEO_TAKES_HEIGHT,
        ]
    );
    let sc = std_card.controls.expect("standard controls");
    assert_eq!(sc.time_mode, TimeMode::ElapsedTotal);
}

#[test]
fn tabular_time_formatting_has_constant_width_and_handles_edge_values() {
    assert_eq!(format_time(-3., false), "00:00");
    assert_eq!(format_time(f64::NAN, false), "00:00");
    assert_eq!(format_time(1.9, false), "00:01");
    assert_eq!(format_time(65.2, false), "01:05");
    assert_eq!(format_time(3661., true), "01:01:01");
    assert_eq!(format_time(5., true), "00:00:05");

    let w_short = time_block_width(TimeMode::ElapsedTotal, false, 7.5, 4., 10.);
    let w_long = time_block_width(TimeMode::ElapsedTotal, true, 7.5, 4., 10.);
    assert_eq!(w_short, 78.);
    // Each timestamp contains six digits and two colons.
    assert_eq!(w_long, 2. * (6. * 7.5 + 2. * 4.) + 10.);
}

#[test]
fn idle_unselected_cards_show_play_mark_and_candidate_badge_without_controls() {
    for dark in [false, true] {
        for width in [110., 165., 212., 424.] {
            let rt = demo_at_card_width(width, false, dark);
            let card = rect_of(&rt, "movie-3-1");
            let mark = rect_of(&rt, "play-mark-3");
            let takes = rect_of(&rt, "open-history-3");
            assert!(contains(card, mark), "width={width}: {mark:?} in {card:?}");
            assert!(
                contains(card, takes),
                "width={width}: {takes:?} in {card:?}"
            );
            assert!(
                separate(mark, takes, 1.),
                "width={width}: play mark overlapped takes"
            );
            assert!(
                rt.find("controls-3").is_none(),
                "width={width}: idle unselected card should not show bottom controls"
            );
        }
    }
}

#[test]
fn selected_and_hovered_cards_expose_non_overlapping_controls_from_26_to_100_percent() {
    for dark in [false, true] {
        for width in [110., 165., 212., 424.] {
            let mut rt = demo_at_card_width(width, true, dark);
            let card = rect_of(&rt, "movie-3-1");
            let takes = rect_of(&rt, "open-history-3");
            let controls = rect_of(&rt, "controls-3");
            let toggle = rect_of(&rt, "toggle-3");
            let mute = rect_of(&rt, "mute-3");
            let expand = rect_of(&rt, "expand-3");
            let scrub = rect_of(&rt, "scrub-3");

            assert!(rt.find("play-mark-3").is_none());
            for r in [takes, controls, toggle, mute, expand, scrub] {
                assert!(contains(card, r), "width={width}: {r:?} outside {card:?}");
            }
            assert!(separate(takes, controls, 1.));
            assert!(separate(toggle, mute, 1.));
            assert!(separate(mute, expand, 1.));
            assert!(separate(toggle, scrub, 0.));
            assert!(separate(mute, scrub, 0.));
            assert!(separate(expand, scrub, 0.));

            // Clicking open-history-3 at every zoom tier opens compare view.
            let (hx, hy) = rt.find("open-history-3").unwrap();
            rt.pointer_move(hx, hy);
            rt.pointer_down(hx, hy);
            rt.pointer_up(hx, hy);
            rt.frame(0.);
            assert_eq!(rt.state.compare, Some((3, 0)));
            assert!(rt.find("play-3-2").is_some());
        }
    }
}

#[test]
fn micro_thumbnail_omits_clickable_chrome_and_keeps_title_and_drag_operations() {
    let mut rt = demo_at_card_width(44., false, true);
    let card = rect_of(&rt, "movie-3-1");
    let mark = rect_of(&rt, "play-mark-3");
    let indicator = rect_of(&rt, "takes-indicator-3");
    assert!(contains(card, mark));
    assert!(contains(card, indicator));
    assert!(separate(mark, indicator, 1.));
    assert!(rt.find("open-history-3").is_none());
    assert!(rt.find("controls-3").is_none());
    assert!(rt.find("handle-3").is_some());

    // Clicking a micro card selects/drags without triggering playback.
    let (x, y) = rt.find("play-3").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_eq!(rt.state.deck.mode(), Mode::Idle);
    assert_eq!(rt.state.session.selected, vec![3]);
}

#[test]
fn missing_video_shows_bounded_feedback_across_micro_small_and_standard_sizes() {
    for width in [48., 110., 165., 212., 424.] {
        let mut s = Studio::demo();
        s.board.receive(
            3,
            Clip::new(17, "samples/missing.mp4".into(), [512, 288], 2.),
        );
        s.choose(3, 17);
        let zoom = width / 576.;
        let node = s.board.get(3).unwrap().clone();
        let cx = node.pos[0] + node.size[0] * 0.5;
        let cy = node.pos[1] + node.size[1] * 0.5;
        s.board.view = Viewport {
            zoom,
            offset: [680. - cx * zoom, 390. - cy * zoom],
        };
        s.editor.initial_view = None;
        let mut rt = Runtime::new(s, view, (1360., 850.), Env::new(true, 1.));
        for _ in 0..3 {
            rt.frame(0.);
        }
        let card = rect_of(&rt, "movie-3-17");
        let missing = rect_of(&rt, "missing-3");
        assert!(contains(card, missing), "width={width}");
        if width >= 110. {
            let retry = rect_of(&rt, "retry-3");
            let relink = rect_of(&rt, "relink-3");
            let takes = rect_of(&rt, "open-history-3");
            assert!(
                contains(card, retry),
                "width={width}: retry {retry:?} vs {card:?}"
            );
            assert!(
                contains(card, relink),
                "width={width}: relink {relink:?} vs {card:?}"
            );
            assert!(
                separate(retry, relink, 1.),
                "width={width}: retry vs relink"
            );
            assert!(separate(takes, retry, 1.), "width={width}: takes vs retry");
            assert!(
                separate(takes, relink, 1.),
                "width={width}: takes vs relink"
            );
        }
    }
}

#[test]
fn hover_reveals_controls_on_unselected_card_and_expand_preserves_collapse_key() {
    let mut rt = demo_at_card_width(165., false, true);
    assert!(rt.find("controls-3").is_none());
    assert!(rt.find("play-mark-3").is_some());

    let (x, y) = rt.find("play-3").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.);
    assert!(rt.find("controls-3").is_some());
    assert!(rt.find("play-mark-3").is_none());

    let (ex, ey) = rt.find("expand-3").unwrap();
    rt.pointer_move(ex, ey);
    rt.pointer_down(ex, ey);
    rt.pointer_up(ex, ey);
    rt.frame(0.);
    assert!(rt.state.deck.expanded());
    assert!(rt.find("collapse").is_some());
    assert!(rt.find("toggle-3").is_some());
    assert!(rt.find("scrub-3").is_some());
}

#[test]
fn hover_preview_toggle_keeps_play_action_until_explicitly_playing() {
    let mut rt = demo_at_card_width(424., true, true);
    let target = Target { node: 3, take: 1 };
    rt.state.deck.hover(target, 0);
    rt.state.deck.clock(200);
    rt.state.reconcile();
    rt.invalidate();
    rt.frame(0.);
    assert_eq!(rt.state.deck.mode(), Mode::Preview);

    // Clicking toggle promotes hover preview to explicit playing instead of pausing.
    let (tx, ty) = rt.find("toggle-3").unwrap();
    rt.pointer_move(tx, ty);
    rt.pointer_down(tx, ty);
    rt.pointer_up(tx, ty);
    rt.frame(0.);
    assert_eq!(rt.state.deck.mode(), Mode::Playing);
}

#[test]
fn mute_control_respects_audio_track_availability_and_toggles_when_present() {
    let mut rt = demo_at_card_width(424., true, true);
    let target = Target { node: 3, take: 1 };
    rt.state.play(target);
    rt.invalidate();
    rt.frame(0.);
    rt.frame(0.);
    let has_sound = rt.state.player_for(target).and_then(|p| p.has_sound());
    let before_muted = rt.state.deck.muted();
    let (mx, my) = rt.find("mute-3").unwrap();
    rt.pointer_move(mx, my);
    rt.pointer_down(mx, my);
    rt.pointer_up(mx, my);
    rt.frame(0.);
    if has_sound == Some(false) {
        assert_eq!(rt.state.deck.muted(), before_muted);
    } else {
        assert_ne!(rt.state.deck.muted(), before_muted);
    }
}

#[test]
fn small_idle_takes_use_less_cover_area_without_losing_the_hit_target() {
    for width in [110., 165., 212.] {
        let mut rt = demo_at_card_width(width, false, true);
        let hit = rect_of(&rt, "open-history-3");
        let art = rect_of(&rt, "takes-art-3");
        assert!(contains(hit, art));
        assert!(art[2] * art[3] < hit[2] * hit[3] * 0.75);
        let (x, y) = (hit[0] + 1., hit[1] + 1.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        assert!(rt.state.compare.is_some());
    }
}
