use super::*;
fn track(ed: &Editor, info: &RetakeSource, value: u32, w: f32) -> El {
    let max = info.frames.saturating_sub(1);
    let pad = space::XS;
    let span = w - pad * 2.;
    let pos = |p: u32| pad + span * p as f32 / max.max(1) as f32;
    let center = 18.;
    let mut strip = el()
        .key("retake-rail")
        .size(w, 36.)
        .radius(radius::ELEMENT)
        .role("slider")
        .label("定位当前视频帧")
        .range_value(value as f64, 0., max as f64)
        .range_step(1.)
        .focusable(true)
        .keyboard_focus_only()
        .focus_ring(1.5, 1., c(tone::FOCUS))
        .child(rect(pad, center - 3., span, 6., 3., tone::PAPER));
    if let Ok((a, b)) = ed.selected().range() {
        let (l, r) = (pos(a), pos(b - 1));
        strip = strip.child(rect(l, center - 3., (r - l).max(2.), 6., 3., tone::BLUE));
        for x in [l, r] {
            strip = strip.child(rect(x - 2., center - 7., 4., 14., 2., tone::BLUE));
        }
    }
    for i in 0..=12 {
        let x = pad + span * i as f32 / 12.;
        strip = strip.child(rect(x, center + 7., space::HAIR, 4., 0., tone::EDGE_STRONG));
    }
    strip
        .child(rect(
            pos(value) - 1.5,
            center - 11.,
            3.,
            22.,
            1.5,
            tone::INK,
        ))
        .cursor(Cursor::Pointer)
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .on_set_value(move |s: &mut Studio, n, tx| {
            s.retake_seek(n.round() as u32, false);
            tx.instant();
        })
        .on_drag(move |s: &mut Studio, d, tx| {
            let ratio = ((d.x - pad) / span).clamp(0., 1.);
            if d.phase == Phase::Down {
                d.data = value as f32;
            }
            let to = if d.cancelled() {
                d.data as u32
            } else {
                (ratio * max as f32).round() as u32
            };
            s.retake_seek(to, d.phase != Phase::Up);
            tx.instant();
        })
}
pub(super) fn draw(s: &Studio, ed: &Editor, w: f32, h: f32) -> El {
    let chosen = ed.selected();
    let pad = if w < 630. { space::SM } else { space::MD };
    let inner = w - pad * 2.;
    let controls = if h < 530. { 128. } else { 144. };
    let height = h - controls - space::SM;
    let mut screen = el().size(w, h).key("retake-viewport");
    let film = if chosen.info.is_some() && chosen.valid(s) {
        movie(s, chosen.target, w, height, false)
    } else {
        center("等待素材", font::BODY, tone::LESS, w, height).fill(c(tone::PANEL))
    };
    screen = screen.child(film.absolute(0., 0.));
    let mut strip = el()
        .size(w, controls)
        .radius(radius::TILE)
        .fill(c(tone::PANEL));
    let value = ed.current(s);
    if ed.page == Page::Assemble && ed.patch.is_some() {
        for (i, (id, name)) in [
            ("retake-show-source", "原片"),
            ("retake-show-patch", "补拍"),
        ]
        .into_iter()
        .enumerate()
        {
            strip = strip.child(
                option(id, name, 62., ed.preview_patch == (i == 1), move |s| {
                    s.retake_show(i == 1, None)
                })
                .absolute(pad + i as f32 * 68., pad),
            );
        }
    } else {
        strip = strip.child(heading("原片", 128.).absolute(pad, pad + 6.));
    }
    if let Some(info) = &chosen.info {
        let msg = format!(
            "第 {value} 帧   /   {:.3} 秒",
            value as f64 / info.fps as f64
        );
        strip = strip.child(
            text(&msg, font::CONTROL, tone::INK, 188.)
                .key("retake-cursor")
                .role("status")
                .label(msg)
                .absolute(w - pad - 168., pad + 6.),
        );
        let bw = (inner - 4. * space::XS) / 5.;
        let y = controls - pad - metrics::HIT;
        let labels = ["上一帧", "下一帧", "标起帧", "标末帧", "看选区"];
        let keys = [
            "retake-step-prev",
            "retake-step-next",
            "retake-mark-start",
            "retake-mark-last",
            "retake-jump-in",
        ];
        for index in 0..5 {
            let enabled = match index {
                0 => value > 0,
                1 => value < info.frames - 1,
                4 => chosen.range().is_ok(),
                _ => true,
            };
            strip = strip.child(
                btn(
                    keys[index],
                    labels[index],
                    bw,
                    enabled,
                    move |s| match index {
                        0 => s.retake_step(-1),
                        1 => s.retake_step(1),
                        2 => s.retake_mark(true),
                        3 => s.retake_mark(false),
                        _ => {
                            if let Some(t) =
                                s.retake.as_ref().and_then(|e| e.selected().range().ok())
                            {
                                s.retake_seek(t.0, false);
                            }
                        }
                    },
                )
                .absolute(pad + index as f32 * (bw + space::XS), y),
            );
        }
        strip = strip.child(track(ed, info, value, inner).absolute(pad, (controls - 36.) * 0.5));
    }
    screen.child(strip.absolute(0., h - controls))
}
