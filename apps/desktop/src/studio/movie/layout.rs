//! Adaptive geometry planner for video card transport, badges, and play mark.
//! Every element rect is bounded inside `[0, 0, w, h]` with verified separation.
use paida_ui::tokens::metrics;

pub(super) type Rect = [f32; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tier {
    /// Too small for reliable click-to-play or in-card buttons; title & drag handle ops.
    Micro,
    /// Small thumbnail: non-clickable visual indicators only; body drag/click stays active.
    Thumbnail,
    /// ~26% mini card (e.g. 110x62): clickable candidate pill + compact icon transport.
    Mini,
    /// ~39% compact card (e.g. 165x93): icon + elapsed time, mute, expand, scrub.
    Compact,
    /// ~50% medium card (e.g. 212x119): icon + elapsed/total time, mute, expand, scrub.
    Medium,
    /// Standard canvas card (e.g. 424x238, 576x324): full desktop transport.
    Standard,
    /// Fullscreen expanded or zoomed-in large card (>= 640x360).
    Large,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TimeMode {
    None,
    ElapsedOnly,
    ElapsedTotal,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct LayoutSpec {
    pub large: bool,
    pub compare: bool,
    pub take_count: usize,
    pub audition: bool,
    pub has_hours: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct BadgeLayout {
    pub rect: Rect,
    pub radius: f32,
    pub font_size: f32,
    pub icon_size: f32,
    pub gap: f32,
    pub show_chevron: bool,
    pub clickable: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PlayMarkLayout {
    pub rect: Rect,
    pub icon_size: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct AuditionLayout {
    pub rect: Rect,
    pub font_size: f32,
    pub short: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ControlsLayout {
    /// Local bar rect inside the card: `[0, h - bar_h, w, bar_h]`.
    pub bar: Rect,
    /// Button and scrub rects are local to `bar`.
    pub toggle: Rect,
    pub mute: Option<Rect>,
    pub expand: Rect,
    pub scrub: Rect,
    pub scrub_interactive: bool,
    pub style: metrics::VideoBar,
    pub radius: f32,
    pub time_mode: TimeMode,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct MovieLayout {
    pub tier: Tier,
    pub clickable_body: bool,
    pub takes: Option<BadgeLayout>,
    pub play_mark: Option<PlayMarkLayout>,
    pub audition: Option<AuditionLayout>,
    pub controls: Option<ControlsLayout>,
}

pub(super) fn within(w: f32, h: f32, r: Rect) -> bool {
    r[0] >= -0.01
        && r[1] >= -0.01
        && r[2] > 0.
        && r[3] > 0.
        && r[0] + r[2] <= w + 0.01
        && r[1] + r[3] <= h + 0.01
}

pub(super) fn separate(a: Rect, b: Rect, pad: f32) -> bool {
    a[0] + a[2] + pad <= b[0] + 0.01
        || b[0] + b[2] + pad <= a[0] + 0.01
        || a[1] + a[3] + pad <= b[1] + 0.01
        || b[1] + b[3] + pad <= a[1] + 0.01
}

pub(super) fn format_time(seconds: f64, with_hours: bool) -> String {
    let total = if seconds.is_finite() && seconds > 0. {
        seconds.floor() as u64
    } else {
        0
    };
    let s = total % 60;
    let m = (total / 60) % 60;
    let h = total / 3600;
    if with_hours || h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn single_time_width(with_hours: bool, digit_w: f32, colon_w: f32) -> f32 {
    if with_hours {
        6. * digit_w + 2. * colon_w
    } else {
        4. * digit_w + colon_w
    }
}

pub(super) fn time_block_width(
    mode: TimeMode,
    with_hours: bool,
    digit_w: f32,
    colon_w: f32,
    slash_w: f32,
) -> f32 {
    let one = single_time_width(with_hours, digit_w, colon_w);
    match mode {
        TimeMode::None => 0.,
        TimeMode::ElapsedOnly => one,
        TimeMode::ElapsedTotal => one * 2. + slash_w,
    }
}

impl MovieLayout {
    pub(super) fn compute(w: f32, h: f32, spec: LayoutSpec) -> Self {
        let w = w.max(0.);
        let h = h.max(0.);
        let tier = classify_tier(w, h, spec.large);
        let clickable_body = spec.large || spec.compare || !matches!(tier, Tier::Micro);

        let mut takes = compute_takes_badge(w, h, tier, spec);
        let controls = compute_controls(w, h, tier, spec.has_hours);

        // Ensure clickable takes badge never collides with the bottom transport bar.
        if let (Some(tb), Some(ctrl)) = (takes, controls)
            && !separate(tb.rect, ctrl.bar, 1.)
        {
            takes = None;
        }

        let (play_mark, takes) = compute_play_mark(w, h, tier, takes);
        let audition = compute_audition(w, h, tier, spec, takes, controls);

        Self {
            tier,
            clickable_body,
            takes,
            play_mark,
            audition,
            controls,
        }
    }

    pub(super) fn controls_hot_y(&self, h: f32) -> f32 {
        self.controls.map_or(h, |c| c.bar[1])
    }
}

fn classify_tier(w: f32, h: f32, large: bool) -> Tier {
    if (large && w >= 420. && h >= 220.) || (w >= 640. && h >= 360.) {
        Tier::Large
    } else if w >= metrics::VIDEO_STANDARD_MIN[0] && h >= metrics::VIDEO_STANDARD_MIN[1] {
        Tier::Standard
    } else if w >= metrics::VIDEO_MEDIUM_MIN[0] && h >= metrics::VIDEO_MEDIUM_MIN[1] {
        Tier::Medium
    } else if w >= metrics::VIDEO_COMPACT_MIN[0] && h >= metrics::VIDEO_COMPACT_MIN[1] {
        Tier::Compact
    } else if w >= metrics::VIDEO_MINI_MIN[0] && h >= metrics::VIDEO_MINI_MIN[1] {
        Tier::Mini
    } else if w >= metrics::VIDEO_CLICK_MIN[0] && h >= metrics::VIDEO_CLICK_MIN[1] {
        Tier::Thumbnail
    } else {
        Tier::Micro
    }
}

fn digit_count(n: usize) -> f32 {
    if n >= 100 {
        3.
    } else if n >= 10 {
        2.
    } else {
        1.
    }
}

fn compute_takes_badge(w: f32, h: f32, tier: Tier, spec: LayoutSpec) -> Option<BadgeLayout> {
    if spec.large || spec.compare || spec.take_count <= 1 {
        return None;
    }
    let extra = (digit_count(spec.take_count) - 1.).max(0.);
    // Match panel::edge_tools geometry whenever the card is >= 260x146.
    let standard_slot = matches!(tier, Tier::Standard | Tier::Large) || (w >= 260. && h >= 146.);
    let badge = if standard_slot {
        let inset = metrics::VIDEO_TAKES_INSET;
        let bw = metrics::VIDEO_TAKES_WIDTH + extra * 8.;
        let bh = metrics::VIDEO_TAKES_HEIGHT;
        BadgeLayout {
            rect: [w - inset - bw, inset, bw, bh],
            radius: 9.,
            font_size: 13.5,
            icon_size: 13.,
            gap: 5.,
            show_chevron: true,
            clickable: true,
        }
    } else {
        match tier {
            Tier::Medium => {
                let inset = 8.;
                let bw = 44. + extra * 7.;
                let bh = 26.;
                BadgeLayout {
                    rect: [w - inset - bw, inset, bw, bh],
                    radius: 8.,
                    font_size: 12.,
                    icon_size: 12.,
                    gap: 4.,
                    show_chevron: true,
                    clickable: true,
                }
            }
            Tier::Compact => {
                let inset = 6.;
                let bw = 38. + extra * 6.5;
                let bh = 22.;
                BadgeLayout {
                    rect: [w - inset - bw, inset, bw, bh],
                    radius: 7.,
                    font_size: 11.5,
                    icon_size: 11.,
                    gap: 3.,
                    show_chevron: true,
                    clickable: true,
                }
            }
            Tier::Mini => {
                let inset = 4.;
                let bw = 32. + extra * 6.;
                let bh = 19.;
                BadgeLayout {
                    rect: [w - inset - bw, inset, bw, bh],
                    radius: 6.,
                    font_size: 10.5,
                    icon_size: 10.,
                    gap: 2.,
                    show_chevron: true,
                    clickable: true,
                }
            }
            Tier::Thumbnail | Tier::Micro => {
                if w < 36. || h < 20. {
                    return None;
                }
                let inset = 3.;
                let show_chevron = w >= 62. && h >= 36.;
                let bw = (if show_chevron { 28. } else { 18. }) + extra * 5.5;
                let bh = if h >= 36. { 16. } else { 14. };
                BadgeLayout {
                    rect: [w - inset - bw, inset, bw, bh],
                    radius: 5.,
                    font_size: 10.,
                    icon_size: 9.,
                    gap: 2.,
                    show_chevron,
                    clickable: false,
                }
            }
            Tier::Standard | Tier::Large => unreachable!(),
        }
    };
    within(w, h, badge.rect).then_some(badge)
}

fn compute_play_mark(
    w: f32,
    h: f32,
    tier: Tier,
    takes: Option<BadgeLayout>,
) -> (Option<PlayMarkLayout>, Option<BadgeLayout>) {
    let min_side = w.min(h);
    if min_side < metrics::VIDEO_PLAY_MARK_MIN {
        return (None, takes);
    }
    let d = match tier {
        Tier::Standard | Tier::Large => (min_side * 0.19).clamp(34., metrics::VIDEO_PLAY_MARK_MAX),
        Tier::Medium => (min_side * 0.22).clamp(23., 34.),
        Tier::Compact => (min_side * 0.23).clamp(18., 25.),
        Tier::Mini => (min_side * 0.23).clamp(13., 19.),
        Tier::Thumbnail | Tier::Micro => (min_side * 0.28).clamp(10., 14.),
    };
    let centered = [(w - d) * 0.5, (h - d) * 0.5, d, d];
    let Some(tb) = takes else {
        return (
            Some(PlayMarkLayout {
                rect: centered,
                icon_size: d * 0.48,
            }),
            None,
        );
    };
    if separate(centered, tb.rect, 2.) {
        return (
            Some(PlayMarkLayout {
                rect: centered,
                icon_size: d * 0.48,
            }),
            takes,
        );
    }
    // Try centering below the takes pill when vertical space permits.
    let below_y = tb.rect[1] + tb.rect[3] + 2.;
    let below = [(w - d) * 0.5, below_y, d, d];
    if below_y + d <= h - 3. && within(w, h, below) && separate(below, tb.rect, 2.) {
        return (
            Some(PlayMarkLayout {
                rect: below,
                icon_size: d * 0.48,
            }),
            takes,
        );
    }
    // Otherwise center inside the free left lane so tiny cards expose both count and play mark.
    let left_lane = tb.rect[0] - 2.;
    let d_fit = d.min((left_lane - 4.).max(0.)).min((h - 4.).max(0.));
    if d_fit >= 10. {
        let left_rect = [
            ((left_lane - d_fit) * 0.5).max(2.),
            (h - d_fit) * 0.5,
            d_fit,
            d_fit,
        ];
        if within(w, h, left_rect) && separate(left_rect, tb.rect, 1.5) {
            return (
                Some(PlayMarkLayout {
                    rect: left_rect,
                    icon_size: d_fit * 0.48,
                }),
                takes,
            );
        }
    }
    // Extreme sliver where both cannot coexist cleanly: prioritize play mark at center.
    (
        Some(PlayMarkLayout {
            rect: centered,
            icon_size: d * 0.48,
        }),
        None,
    )
}

fn compute_audition(
    w: f32,
    h: f32,
    tier: Tier,
    spec: LayoutSpec,
    takes: Option<BadgeLayout>,
    controls: Option<ControlsLayout>,
) -> Option<AuditionLayout> {
    if spec.compare || !spec.audition {
        return None;
    }
    let (inset, bw, bh, font_size, short) = match tier {
        Tier::Large | Tier::Standard | Tier::Medium => (8., 74., 24., 11.5, false),
        Tier::Compact => {
            let room = takes.map_or(w - 12., |tb| tb.rect[0] - 10.);
            if room >= 64. {
                (6., 64., 20., 10.5, false)
            } else {
                (6., 38., 20., 10.5, true)
            }
        }
        Tier::Mini => (4., 34., 18., 10., true),
        Tier::Thumbnail | Tier::Micro => return None,
    };
    let rect = [inset, inset, bw, bh];
    if !within(w, h, rect) {
        return None;
    }
    if let Some(tb) = takes
        && !separate(rect, tb.rect, 4.)
    {
        return None;
    }
    if let Some(ctrl) = controls
        && !separate(rect, ctrl.bar, 2.)
    {
        return None;
    }
    Some(AuditionLayout {
        rect,
        font_size,
        short,
    })
}

fn compute_controls(w: f32, h: f32, tier: Tier, has_hours: bool) -> Option<ControlsLayout> {
    let style = match tier {
        Tier::Large => metrics::VIDEO_LARGE,
        Tier::Standard => metrics::VIDEO_STANDARD,
        Tier::Medium => metrics::VIDEO_MEDIUM,
        Tier::Compact => metrics::VIDEO_COMPACT,
        Tier::Mini if h >= 56. => metrics::VIDEO_MINI,
        Tier::Mini => metrics::VideoBar {
            height: 26.,
            button: 18.,
            scrub: 6.,
            ..metrics::VIDEO_MINI
        },
        Tier::Thumbnail | Tier::Micro => return None,
    };
    let side = style.button + if tier == Tier::Mini { 2. } else { 0. };
    let progress_y = style.height - style.scrub;
    let button_y = progress_y - style.button - style.bottom_gap;
    let expand_x = w - style.inset - side;
    let mute_x = expand_x - style.gap - side;
    let mute = (mute_x >= style.inset + side + style.gap).then_some([
        mute_x,
        button_y,
        side,
        style.button,
    ]);
    let free = mute.map_or(expand_x, |m| m[0]) - style.inset - style.gap;
    // Reserve digit cells even for slim glyphs so the time never jitters.
    let mut time_mode = TimeMode::None;
    let mut toggle_width = side;
    if tier != Tier::Mini {
        for mode in [TimeMode::ElapsedTotal, TimeMode::ElapsedOnly] {
            let need = 2. * style.time_pad
                + style.play_icon
                + style.time_gap
                + time_block_width(mode, has_hours, style.digit, style.colon, style.slash);
            let extra = if tier == Tier::Compact && mode == TimeMode::ElapsedTotal {
                style.gap
            } else {
                0.
            };
            if need + extra <= free + 0.01 {
                time_mode = mode;
                toggle_width = need;
                break;
            }
        }
    }
    Some(ControlsLayout {
        bar: [0., h - style.height, w, style.height],
        toggle: [style.inset, button_y, toggle_width, style.button],
        mute,
        expand: [expand_x, button_y, side, style.button],
        scrub: [style.inset, progress_y, w - 2. * style.inset, style.scrub],
        scrub_interactive: style.scrub >= 8.,
        radius: style.button * 0.5,
        time_mode,
        style,
    })
}
