//! 1:1 Jimeng-aligned 44px Stage sub-topbar sitting beneath the desktop tab strip:
//! - Left: `3D导演台` + `?` shortcuts + `版本历史` clock + undo/redo + save status
//! - Center: refined 2-tab segmented switch `静态预演 | 动态预演`
//! - Right: `[导出视频]` (Dynamic mode) + grouped `[拍照到画布 | 深度图]` pill + `×` (`返回画布`)
use super::TOP_H;
use crate::studio::{Studio, controls::glyph};
use paida_feature_stage3d::StageMode;
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, Tx, el, row};

pub fn draw(s: &Studio, w: f32) -> El {
    let mode = s.stage3d.ui.mode;
    let exporting = s.stage3d.pending_video_task.is_some();
    let dirty = s.stage3d.dirty_gesture;

    let left = row()
        .key("stage3d-top-left")
        .h(28.0)
        .gap(4.0)
        .items_center()
        .child(caption("3D导演台", font::BODY, font::MEDIUM, tone::INK))
        .child(el().size(4.0, 1.0))
        .child(subtle_icon(
            "stage3d-shortcuts-btn",
            "question",
            "快捷键说明",
            s.stage3d.ui.shortcuts_open,
            true,
            |s, tx| {
                s.stage3d.ui.shortcuts_open = !s.stage3d.ui.shortcuts_open;
                tx.instant();
            },
        ))
        .child(subtle_icon(
            "stage3d-history-btn",
            "clock",
            "版本历史",
            s.stage3d.ui.history_open,
            true,
            |s, tx| {
                s.stage3d.ui.history_open = !s.stage3d.ui.history_open;
                if s.stage3d.ui.history_open {
                    s.stage3d.ui.left_collapsed = false;
                }
                tx.instant();
            },
        ))
        .child(subtle_icon(
            "stage3d-undo",
            "undo",
            "撤销",
            false,
            s.session.can_undo(),
            |s, tx| {
                s.replay_stage_edit(false);
                tx.instant();
            },
        ))
        .child(subtle_icon(
            "stage3d-redo",
            "redo",
            "重做",
            false,
            s.session.can_redo(),
            |s, tx| {
                s.replay_stage_edit(true);
                tx.instant();
            },
        ))
        .child(if w >= 960.0 {
            caption(
                if dirty { "未保存" } else { "已保存" },
                font::MICRO,
                font::NORMAL,
                tone::MUTED,
            )
        } else {
            el().size(1.0, 1.0)
        });

    // Center segmented switch: 静态预演 | 动态预演 (sleek borderless Jimeng pill)
    let center = row()
        .key("stage3d-mode-switch")
        .h(28.0)
        .px(2.0)
        .gap(2.0)
        .items_center()
        .radius(radius::ELEMENT)
        .fill(c(tone::PANEL_QUIET))
        .child(mode_seg(
            "stage3d-mode-static",
            StageMode::Static,
            mode == StageMode::Static,
        ))
        .child(mode_seg(
            "stage3d-mode-dynamic",
            StageMode::Dynamic,
            mode == StageMode::Dynamic,
        ));

    // Right actions: [↓ 导出视频] (in Dynamic mode) + sleek [📷 | 🖼️] pill + × 返回画布
    let mut right = row()
        .key("stage3d-top-right")
        .h(28.0)
        .gap(6.0)
        .items_center();

    if mode == StageMode::Dynamic {
        right = right.child(
            row()
                .key("stage3d-export-video")
                .button_role()
                .label("导出视频")
                .h(26.0)
                .px(10.0)
                .gap(5.0)
                .center()
                .radius(radius::ELEMENT)
                .fill(c(if exporting {
                    tone::ACCENT_ACTIVE
                } else {
                    tone::CARD
                }))
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph("download", 12.5, tone::INK))
                .child(caption(
                    if exporting {
                        "导出中…"
                    } else {
                        "导出视频"
                    },
                    font::MICRO,
                    font::MEDIUM,
                    tone::INK,
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage_export_video_now();
                    tx.instant();
                }),
        );
    }

    // Compact icon-only grouped `[📷 | 🖼️]` pill matching Jimeng `jm_deep_10_static_actor_selected.png`
    let capture_group = row()
        .h(26.0)
        .px(2.0)
        .radius(radius::ELEMENT)
        .fill(c(tone::PANEL_QUIET))
        .items_center()
        .child(
            el().key("stage3d-capture-btn")
                .button_role()
                .label("拍照到画布")
                .size(26.0, 22.0)
                .center()
                .radius(radius::SMALL)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph("camera", 13.0, tone::SECONDARY))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage_capture_now();
                    tx.instant();
                }),
        )
        .child({
            let tray_open = s.stage3d.ui.shot_tray_open;
            let count = s.stage3d.ui.shot_tray.len();
            let mut tray_btn = row()
                .key("stage3d-shot-tray-btn")
                .button_role()
                .label("镜头素材")
                .h(22.0)
                .px(6.0)
                .gap(4.0)
                .center()
                .radius(radius::SMALL)
                .fill(c(if tray_open {
                    tone::CARD
                } else {
                    tone::PANEL_QUIET
                }))
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph(
                    "image",
                    13.0,
                    if tray_open {
                        tone::INK
                    } else {
                        tone::SECONDARY
                    },
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.shot_tray_open = !s.stage3d.ui.shot_tray_open;
                    tx.instant();
                });
            if count > 0 {
                tray_btn =
                    tray_btn.child(caption(format!("{count}"), 10.0, font::MEDIUM, tone::INK));
            }
            tray_btn
        });

    right = right
        .child(capture_group)
        .child(super::super::generation::entry())
        .child(
            el().key("stage3d-back")
                .button_role()
                .label("返回画布")
                .size(28.0, 28.0)
                .center()
                .radius(radius::ELEMENT)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph("close", 14.0, tone::SECONDARY))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage_close();
                    tx.instant();
                }),
        );

    el().key("stage3d-topbar")
        .size(w, TOP_H)
        .fill(c(tone::PANEL))
        .child(
            el().absolute(0.0, TOP_H - 1.0)
                .size(w, 1.0)
                .fill(c(tone::EDGE)),
        )
        .child(
            row()
                .absolute(0.0, 0.0)
                .size(w, TOP_H)
                .px(14.0)
                .items_center()
                .child(left)
                .child(el().grow(1.0))
                .child(center)
                .child(el().grow(1.0))
                .child(right),
        )
}

fn mode_seg(key: &str, mode: StageMode, active: bool) -> El {
    el().key(key)
        .button_role()
        .label(mode.label())
        .h(24.0)
        .px(12.0)
        .center()
        .radius(radius::SMALL)
        .fill(c(if active {
            tone::CARD
        } else {
            tone::PANEL_QUIET
        }))
        .hover(c(if active { tone::CARD } else { tone::HOVER_SOFT }))
        .cursor(Cursor::Pointer)
        .child(caption(
            mode.label(),
            font::MICRO,
            font::MEDIUM,
            if active { tone::INK } else { tone::MUTED },
        ))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.stage3d.ui.set_mode(mode);
            s.stage3d.bump();
            tx.instant();
        })
}

fn subtle_icon(
    key: &str,
    icon_name: &str,
    label: &str,
    active: bool,
    enabled: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let fg = if !enabled {
        tone::DISABLED
    } else if active {
        tone::INK
    } else {
        tone::SECONDARY
    };
    let mut b = el()
        .key(key)
        .button_role()
        .label(label)
        .size(26.0, 26.0)
        .center()
        .radius(radius::SMALL)
        .fill(c(if active { tone::CARD } else { tone::PANEL }))
        .child(glyph(icon_name, 13.5, fg));
    if enabled {
        b = b
            .hover(c(tone::HOVER))
            .cursor(Cursor::Pointer)
            .on_press(act);
    }
    b
}
