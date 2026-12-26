//! 1:1 Jimeng-aligned 3D Director Stage workbench layout:
//! - Minimal 44px sub-topbar below the desktop tab strip (`3D导演台`, `静态预演 | 动态预演`, capture/tray/export/close)
//! - Collapsible left `资产` 2-column visual catalog (swaps cleanly to `版本历史` with zero modal scrim)
//! - Immersive center 3D viewport (or 2D Plan view) with Jimeng floating gizmo rail, PiP, view menu, viewfinder mask, shot tray & XYZ cube
//! - Collapsible right column split vertically into `对象` outliner + context-sensitive `属性` inspector (`对象 | 姿势`)
//! - Full-width 30fps `时间轴` dock visible ONLY in `动态预演` mode
mod gizmo_cube;
mod history;
mod left_assets;
mod plan2d;
mod pose_modal;
mod right_env;
mod right_inspector;
mod right_outliner;
mod right_pose;
mod right_widgets;
mod shot_tray;
mod timeline;
mod topbar;
mod viewport;
mod viewport_gestures;
mod viewport_menus;

use crate::studio::{Studio, controls::glyph};
use paida_feature_stage3d::{StageMode, ViewMode};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, Tx, col, el, memo, row};

pub const TOP_H: f32 = 44.0;
pub const LEFT_W: f32 = 206.0;
pub const RIGHT_W: f32 = 236.0;

pub fn draw(s: &Studio, w: f32, h: f32) -> El {
    if let Some(options) = &s.stage3d.export_options {
        return super::export::draw(s, options, w, h);
    }
    if let Some(sources) = &s.stage3d.proposal_sources {
        return super::generation::draw(s, sources, w, h);
    }
    let dynamic = s.stage3d.ui.mode == StageMode::Dynamic;
    let timeline_h = if !dynamic {
        0.0
    } else if s.stage3d.ui.timeline_open {
        180.0
    } else {
        34.0
    };
    let body_h = (h - TOP_H - timeline_h).max(180.0);
    let left_w = if s.stage3d.ui.left_collapsed {
        0.0
    } else if w >= 1020.0 {
        LEFT_W
    } else {
        186.0
    };
    let right_w = if s.stage3d.ui.right_collapsed {
        0.0
    } else if w >= 1080.0 {
        RIGHT_W
    } else {
        212.0
    };
    let center_w = (w - left_w - right_w).max(260.0);

    let topbar_ver = (
        w.to_bits(),
        s.stage3d.ui.mode,
        s.stage3d.ui.history_open,
        s.stage3d.ui.shortcuts_open,
        s.stage3d.ui.shot_tray_open,
        s.stage3d.ui.shot_tray.len(),
        s.stage3d.dirty_gesture,
        s.session.revision,
        s.session.can_undo(),
        s.session.can_redo(),
        s.stage_export_busy(),
    );
    let mut root = el()
        .key("stage3d-workspace")
        .size(w, h)
        .fill(c(tone::BG))
        .child(
            memo("stage3d-topbar-memo", topbar_ver, || {
                el().size(w, TOP_H).child(topbar::draw(s, w))
            })
            .absolute(0.0, 0.0),
        );

    if left_w > 0.0 {
        let left_ver = (
            left_w.to_bits(),
            body_h.to_bits(),
            s.stage3d.render_version,
            s.stage3d.ui.history_open,
            s.stage3d.ui.left_tab,
            s.stage3d.ui.asset_subfilter,
            s.stage3d.ui.mode,
            &s.stage3d.ui.selected_history_id,
            &s.stage3d.ui.selected_entity,
            &s.stage3d.asset_search,
            s.session.revision,
            s.session.board.nodes.len(),
        );
        root = root.child(
            memo("stage3d-left-memo", left_ver, || {
                let panel = if s.stage3d.ui.history_open {
                    history::draw_left_panel(s, left_w, body_h)
                } else {
                    left_assets::draw(s, left_w, body_h)
                };
                el().size(left_w, body_h).child(panel)
            })
            .absolute(0.0, TOP_H),
        );
    }

    let center_view = if s.stage3d.ui.view_mode == ViewMode::Plan2D {
        plan2d::draw(s, center_w, body_h)
    } else {
        viewport::draw(s, center_w, body_h)
    };
    root = root.child(center_view.absolute(left_w, TOP_H));

    if right_w > 0.0 {
        let right_ver = (
            (
                right_w.to_bits(),
                body_h.to_bits(),
                s.stage3d.render_version,
                s.stage3d.ui.mode,
                &s.stage3d.ui.selected_entity,
                &s.stage3d.ui.active_camera_id,
                s.stage3d.ui.actor_tab,
                s.stage3d.ui.inspector_collapsed,
            ),
            (
                s.stage3d.ui.outliner_groups_open,
                s.stage3d.ui.pose_groups_open,
                s.stage3d.ui.pose_modal_open,
                s.stage3d.ui.env_preset_menu_open,
                s.stage3d.ui.aspect_menu_open,
                &s.stage3d.ui.color_picker_open,
                &s.stage3d.ui.expanded_cameras,
                &s.stage3d.outliner_search,
            ),
        );
        root = root.child(
            memo("stage3d-right-memo", right_ver, || {
                el().size(right_w, body_h)
                    .child(right_inspector::draw(s, right_w, body_h))
            })
            .absolute(left_w + center_w, TOP_H),
        );
    }

    if dynamic && timeline_h > 0.0 {
        let tl_ver = (
            (
                w.to_bits(),
                timeline_h.to_bits(),
                s.stage3d.render_version,
                s.stage3d.ui.current_frame,
                s.stage3d.ui.timeline_open,
                s.stage3d.ui.playing,
                s.stage3d.ui.loop_play,
            ),
            (
                s.stage3d.ui.hide_static_tracks,
                s.stage3d.ui.use_shot_cuts,
                s.stage3d.ui.timeline_zoom.to_bits(),
                s.stage3d.ui.fps_menu_open,
                &s.stage3d.ui.timeline_menu,
                &s.stage3d.ui.timeline_expanded,
            ),
        );
        root = root.child(
            memo("stage3d-tl-memo", tl_ver, || {
                el().size(w, timeline_h)
                    .child(timeline::draw(s, w, timeline_h))
            })
            .absolute(0.0, TOP_H + body_h),
        );
    }

    // 1:1 Jimeng top-center interactive ground placement pill (`放置 <名称> · 点击地面放置对象`)
    if let Some(ref place) = s.stage3d.ui.pending_placement {
        let pw = 296.0f32.min((center_w - 32.0).max(200.0));
        let px = left_w + (center_w - pw) * 0.5;
        root = root.child(
            row()
                .key("stage3d-placement-banner")
                .absolute(px, TOP_H + 12.0)
                .size(pw, 40.0)
                .px(12.0)
                .gap(8.0)
                .items_center()
                .radius(radius::MENU)
                .fill(c(tone::SCRIM).alpha(0.88))
                .border(1.0, c(tone::ON_MEDIA).alpha(0.16))
                .child(glyph("aim", 14.0, tone::MEDIA_ACTIVE))
                .child(
                    col()
                        .gap(1.0)
                        .child(caption(
                            format!("放置 {}", place.name()),
                            font::MICRO,
                            font::MEDIUM,
                            tone::ON_MEDIA,
                        ))
                        .child(caption(
                            "点击地面放置对象",
                            9.5,
                            font::NORMAL,
                            tone::MEDIA_DIM,
                        )),
                )
                .child(el().grow(1.0))
                .child(
                    row()
                        .key("stage3d-placement-cancel")
                        .button_role()
                        .label("取消放置")
                        .h(24.0)
                        .px(8.0)
                        .gap(3.0)
                        .center()
                        .radius(radius::SMALL)
                        .fill(c(tone::MEDIA_BUTTON))
                        .hover(c(tone::SCRIM))
                        .cursor(Cursor::Pointer)
                        .child(caption("× 取消", 10.0, font::MEDIUM, tone::ON_MEDIA))
                        .on_press(|s: &mut Studio, tx: &mut Tx| {
                            s.stage3d.ui.pending_placement = None;
                            tx.instant();
                        }),
                ),
        );
    } else {
        // Jimeng-style top-center status pill (read-only history banner or action notice)
        let banner_msg: Option<(String, bool)> = if s.stage3d.ui.history_open {
            Some(("只读预览，无法编辑或保存更改".into(), false))
        } else {
            s.stage3d.ui.notice.clone().map(|m| (m, true))
        };
        if let Some((msg, dismissible)) = banner_msg {
            let pill_w = ((msg.chars().count() as f32) * 11.8 + 40.0).clamp(168.0, center_w - 36.0);
            let px = left_w + (center_w - pill_w) * 0.5;
            let mut pill = row()
                .key("stage3d-notice")
                .absolute(px, TOP_H + 12.0)
                .size(pill_w, 28.0)
                .center()
                .gap(8.0)
                .radius(radius::ELEMENT)
                .fill(c(tone::SCRIM).alpha(0.78))
                .border(1.0, c(tone::ON_MEDIA).alpha(0.14))
                .child(caption(msg, font::MICRO, font::MEDIUM, tone::ON_MEDIA));
            if dismissible {
                pill = pill.child(
                    el().key("stage3d-notice-close")
                        .button_role()
                        .label("关闭提示")
                        .size(16.0, 16.0)
                        .center()
                        .radius(8.0)
                        .cursor(Cursor::Pointer)
                        .child(caption("×", font::CAPTION, font::MEDIUM, tone::MEDIA_DIM))
                        .on_press(|s: &mut Studio, tx: &mut Tx| {
                            s.stage3d.ui.notice = None;
                            tx.instant();
                        }),
                );
            }
            root = root.child(pill);
        }
    }

    // 1:1 Jimeng top-left anchored `?` shortcuts popover (no full-screen dark modal scrim)
    if s.stage3d.ui.shortcuts_open {
        root = root.child(shortcuts_popover());
    }

    // 1:1 Jimeng centered 4-column visual Pose & Action Library modal
    if s.stage3d.ui.pose_modal_open {
        root = root.child(pose_modal::draw(s, w, h));
    }

    root
}

fn shortcuts_popover() -> El {
    let pw = 312.0;
    let ph = 312.0;
    let mut card = el()
        .key("stage3d-shortcuts-dialog")
        .role("dialog")
        .label("快捷键")
        .absolute(46.0, TOP_H + 6.0)
        .size(pw, ph)
        .radius(radius::MENU)
        .fill(c(tone::PANEL))
        .border(1.0, c(tone::EDGE_STRONG))
        .hit()
        .child(caption("快捷键", font::CAPTION, font::MEDIUM, tone::INK).absolute(14.0, 12.0))
        .child(
            el().key("stage3d-shortcuts-close")
                .button_role()
                .label("关闭快捷键说明")
                .absolute(pw - 30.0, 8.0)
                .size(22.0, 22.0)
                .center()
                .radius(radius::SMALL)
                .hover(c(tone::HOVER))
                .cursor(Cursor::Pointer)
                .child(glyph("close", 11.0, tone::MUTED))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.shortcuts_open = false;
                    tx.instant();
                }),
        );

    // 1:1 Jimeng `对象编辑` + `视角控制` keycap layout (`jm_deep_16_shortcuts.png`)
    card = card
        .child(caption("对象编辑", 10.0, font::MEDIUM, tone::MUTED).absolute(14.0, 40.0))
        .child(
            shortcut_row(pw, 62.0, "切换编辑工具")
                .child(keycap("1"))
                .child(sep_txt("/"))
                .child(keycap("2"))
                .child(sep_txt("/"))
                .child(keycap("3")),
        )
        .child(shortcut_row(pw, 88.0, "移动选中对象 (X / Z)").child(keycap("↑  ↓  ←  →")))
        .child(shortcut_row(pw, 114.0, "落到地面").child(keycap("G")))
        .child(caption("视角控制", 10.0, font::MEDIUM, tone::MUTED).absolute(14.0, 148.0))
        .child(
            row()
                .absolute(14.0, 170.0)
                .size(pw - 28.0, 42.0)
                .items_center()
                .child(caption("移动视角", 10.5, font::NORMAL, tone::SECONDARY))
                .child(el().grow(1.0))
                .child(
                    col()
                        .gap(3.0)
                        .child(
                            row()
                                .gap(3.0)
                                .child(keycap("Q"))
                                .child(keycap("W"))
                                .child(keycap("E")),
                        )
                        .child(
                            row()
                                .gap(3.0)
                                .child(keycap("A"))
                                .child(keycap("S"))
                                .child(keycap("D")),
                        ),
                ),
        )
        .child(
            row()
                .absolute(14.0, 218.0)
                .size(pw - 28.0, 42.0)
                .items_center()
                .child(caption("旋转视角", 10.5, font::NORMAL, tone::SECONDARY))
                .child(el().grow(1.0))
                .child(
                    col().gap(3.0).items_center().child(keycap("I")).child(
                        row()
                            .gap(3.0)
                            .child(keycap("J"))
                            .child(keycap("K"))
                            .child(keycap("L")),
                    ),
                )
                .child(sep_txt("或"))
                .child(keycap("左键拖拽"))
                .child(sep_txt("/"))
                .child(keycap("滑动滚轮")),
        )
        .child(shortcut_row(pw, 264.0, "平移视角").child(keycap("右键拖拽")))
        .child(
            shortcut_row(pw, 286.0, "调整视野")
                .child(keycap("Alt"))
                .child(sep_txt("+"))
                .child(keycap("滚轮"))
                .child(sep_txt("或"))
                .child(keycap("双指捏合"))
                .child(sep_txt("或"))
                .child(keycap("-"))
                .child(sep_txt("/"))
                .child(keycap("=")),
        );
    card
}

fn shortcut_row(pw: f32, y: f32, desc: &str) -> El {
    row()
        .absolute(14.0, y)
        .size(pw - 28.0, 20.0)
        .gap(3.0)
        .items_center()
        .child(caption(desc, 10.5, font::NORMAL, tone::SECONDARY))
        .child(el().grow(1.0))
}

fn keycap(label: &str) -> El {
    let min_w = if label.chars().count() == 1 {
        18.0
    } else {
        0.0
    };
    let mut cap = el()
        .h(18.0)
        .px(if min_w > 0.0 { 4.0 } else { 6.0 })
        .center()
        .radius(4.0)
        .fill(c(tone::CARD))
        .border(1.0, c(tone::EDGE))
        .child(caption(label, 9.5, font::MEDIUM, tone::INK));
    if min_w > 0.0 {
        cap = cap.w(min_w);
    }
    cap
}

fn sep_txt(s: &str) -> El {
    caption(s, 9.5, font::NORMAL, tone::MUTED)
}
