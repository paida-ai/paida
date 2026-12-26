//! Reusable Jimeng-style right-inspector widgets:
//! - Horizontal drag-to-scrub numeric fields (`标签  数值  单位`, click left/right to nudge)
//! - Color-coded 3-column XYZ scrub rows (`X` red, `Y` green, `Z` blue)
//! - Color swatch + `#HEX` readout + reset button rows (100% semantic `ui/tokens`)
//! - iOS-style pill toggle switches & optional keyframe-diamond section headers
use crate::studio::{Studio, controls::glyph};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, Swatch, font},
};
use rune::{Cursor, Drag, El, Phase, Tx, el, row};
use std::rc::Rc;

pub fn entity_title(icon_name: &str, name: &str) -> El {
    row()
        .h(22.0)
        .gap(6.0)
        .items_center()
        .child(glyph(icon_name, 12.5, tone::SECONDARY))
        .child(caption(name, font::CAPTION, font::MEDIUM, tone::INK))
}

pub fn section_hdr(title: &str) -> El {
    row()
        .h(18.0)
        .gap(4.0)
        .items_center()
        .child(glyph("drop", 8.0, tone::MUTED))
        .child(caption(title, 10.5, font::NORMAL, tone::MUTED))
}

/// Section header that ONLY displays the `◇` keyframe diamond in `动态预演` mode
/// (matching `jm_deep_10_static_actor_selected.png` vs `jm_deep_02b_actor_loaded.png`).
pub fn section_with_kf(title: &str, key: &'static str, show_kf: bool) -> El {
    let mut r = row()
        .h(20.0)
        .gap(4.0)
        .items_center()
        .child(glyph("drop", 8.0, tone::MUTED))
        .child(caption(title, 10.5, font::NORMAL, tone::MUTED))
        .child(el().grow(1.0));
    if show_kf {
        r = r.child(
            el().key(key)
                .button_role()
                .label(format!("为{title}打关键帧"))
                .size(18.0, 18.0)
                .center()
                .radius(4.0)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(caption("◇", 11.0, font::MEDIUM, tone::SECONDARY))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage_insert_keyframe_for_selected();
                    tx.instant();
                }),
        );
    }
    r
}

fn fmt_clean(val: f32, decimals: usize) -> String {
    let v = if val.abs() < 0.005 { 0.0 } else { val };
    if decimals == 0 {
        format!("{v:.0}")
    } else if (v - v.round()).abs() < 0.005 {
        format!("{:.0}", v.round())
    } else if decimals == 2 {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        format!("{v:.1}")
    }
}

/// Flat borderless Jimeng horizontal drag-to-scrub field (`label  value ... unit`).
#[allow(clippy::too_many_arguments)]
pub fn scrub_field(
    key: String,
    label: &str,
    val: f32,
    unit: &str,
    step: f32,
    min: f32,
    max: f32,
    decimals: usize,
    w: f32,
    apply: impl Fn(&mut Studio, f32) + 'static,
) -> El {
    let apply = Rc::new(apply);
    let val_txt = fmt_clean(val, decimals);
    let mut pill = row()
        .key(key)
        .button_role()
        .label(format!("{label} {val_txt}{unit}"))
        .size(w, 25.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(5.0)
        .fill(c(tone::CARD))
        .hover(c(tone::HOVER))
        .cursor(Cursor::ResizeEw)
        .child(caption(label, 10.5, font::NORMAL, tone::MUTED))
        .child(caption(val_txt, 10.5, font::NORMAL, tone::INK))
        .child(el().grow(1.0));

    if !unit.is_empty() {
        pill = pill.child(caption(unit, 9.5, font::NORMAL, tone::DIM));
    }

    pill.on_drag(
        move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| match d.phase {
            Phase::Move if d.dx.abs() >= 2.0 => {
                let next = (val + d.dx * (step * 0.08)).clamp(min, max);
                apply(s, next);
                tx.instant();
            }
            Phase::Up if !d.cancelled() && d.dx.abs() < 2.0 => {
                let dir = if d.x < d.w * 0.45 { -1.0 } else { 1.0 };
                let next = (val + dir * step).clamp(min, max);
                apply(s, next);
                tx.instant();
            }
            _ => {}
        },
    )
}

/// 1:1 Jimeng flat borderless color-coded 3-column XYZ scrub boxes (`X -0.38 m`).
#[allow(clippy::too_many_arguments)]
pub fn xyz_scrub_row(
    prefix: &str,
    vals: [f32; 3],
    unit: &str,
    step: f32,
    min: f32,
    max: f32,
    w: f32,
    apply: impl Fn(&mut Studio, usize, f32) + Clone + 'static,
) -> El {
    let cw = ((w - 8.0) / 3.0).floor();
    let specs = [
        ("X", 0usize, tone::DANGER),
        ("Y", 1usize, tone::SUCCESS),
        ("Z", 2usize, tone::BLUE),
    ];
    let mut r = row().w(w).gap(4.0);
    for (axis_lbl, axis, tint) in specs {
        let v = vals[axis];
        let f = apply.clone();
        let val_str = fmt_clean(v, if step >= 5.0 { 0 } else { 2 });
        let mut cell = row()
            .key(format!("stage3d-{prefix}-{axis}"))
            .button_role()
            .label(format!("{axis_lbl} {val_str}{unit}"))
            .size(cw, 24.0)
            .px(6.0)
            .gap(5.0)
            .items_center()
            .radius(5.0)
            .fill(c(tone::CARD))
            .hover(c(tone::HOVER))
            .cursor(Cursor::ResizeEw)
            .child(caption(axis_lbl, 10.0, font::MEDIUM, tint))
            .child(caption(val_str, 10.0, font::NORMAL, tone::INK))
            .child(el().grow(1.0));
        if !unit.is_empty() && cw >= 62.0 {
            cell = cell.child(caption(unit, 9.0, font::NORMAL, tone::DIM));
        }
        cell = cell.on_drag(
            move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| match d.phase {
                Phase::Move if d.dx.abs() >= 2.0 => {
                    let next = (v + d.dx * (step * 0.06)).clamp(min, max);
                    f(s, axis, next);
                    tx.instant();
                }
                Phase::Up if !d.cancelled() && d.dx.abs() < 2.0 => {
                    let dir = if d.x < d.w * 0.45 { -1.0 } else { 1.0 };
                    let next = (v + dir * step).clamp(min, max);
                    f(s, axis, next);
                    tx.instant();
                }
                _ => {}
            },
        );
        r = r.child(cell);
    }
    r
}

/// 1:1 Jimeng flat color row (`颜色   [swatch] [#7C7897] [↺]`) using semantic swatches.
#[allow(clippy::too_many_arguments)]
pub fn color_swatch_row(
    key: &str,
    label: &str,
    swatch: Swatch,
    hex: &str,
    w: f32,
    on_pick: impl Fn(&mut Studio, &mut Tx) + 'static,
    on_reset: Option<(&'static str, Box<dyn Fn(&mut Studio, &mut Tx)>)>,
) -> El {
    let mut r = row()
        .w(w)
        .h(25.0)
        .gap(6.0)
        .items_center()
        .child(caption(label, 10.5, font::NORMAL, tone::MUTED))
        .child(el().grow(1.0))
        .child(
            row()
                .key(key)
                .button_role()
                .label(format!("{label} {hex}"))
                .h(24.0)
                .gap(6.0)
                .items_center()
                .cursor(Cursor::Pointer)
                .child(
                    el().size(18.0, 18.0)
                        .radius(4.0)
                        .fill(c(swatch))
                        .border(1.0, c(tone::EDGE)),
                )
                .child(
                    el().h(24.0)
                        .px(8.0)
                        .center()
                        .radius(5.0)
                        .fill(c(tone::CARD))
                        .hover(c(tone::HOVER))
                        .child(caption(hex, 10.0, font::NORMAL, tone::INK)),
                )
                .on_press(on_pick),
        );

    if let Some((rkey, ract)) = on_reset {
        r = r.child(
            el().key(rkey)
                .button_role()
                .label("恢复原色")
                .size(22.0, 22.0)
                .center()
                .radius(4.0)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph("refresh", 11.0, tone::MUTED))
                .on_press(move |s: &mut Studio, tx: &mut Tx| ract(s, tx)),
        );
    }
    r
}

/// Jimeng-style pill toggle switch row (`显示地面`, `显示网格`, `阴影`, `沿路径自动转向`).
pub fn toggle_row(
    label: &str,
    key: &'static str,
    on: bool,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .button_role()
        .label(label)
        .w(w)
        .h(24.0)
        .items_center()
        .cursor(Cursor::Pointer)
        .child(caption(label, 10.5, font::NORMAL, tone::SECONDARY))
        .child(el().grow(1.0))
        .child(
            el().size(30.0, 16.0)
                .radius(8.0)
                .fill(c(if on { tone::INK } else { tone::EDGE }))
                .child(
                    el().absolute(if on { 16.0 } else { 2.0 }, 2.0)
                        .size(12.0, 12.0)
                        .radius(6.0)
                        .fill(c(if on { tone::ON_PRIMARY } else { tone::MUTED })),
                ),
        )
        .on_press(act)
}

pub fn chip_btn(
    key: String,
    label: &str,
    active: bool,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .button_role()
        .label(label.to_owned())
        .size(w, 24.0)
        .center()
        .radius(5.0)
        .fill(c(if active {
            tone::CARD
        } else {
            tone::PANEL_QUIET
        }))
        .hover(c(tone::HOVER))
        .cursor(Cursor::Pointer)
        .child(caption(
            label,
            10.5,
            font::MEDIUM,
            if active { tone::INK } else { tone::MUTED },
        ))
        .on_press(act)
}

pub fn clay_swatch(index: u8) -> Swatch {
    match index % 6 {
        0 => tone::VIOLET,
        1 => tone::BLUE,
        2 => tone::SUCCESS,
        3 => tone::DANGER,
        4 => tone::WARNING,
        _ => tone::SECONDARY,
    }
}
