use super::*;

pub(super) fn draw_camera_viewfinder_mask(
    w: f32,
    h: f32,
    cam_name: &str,
    aspect: StageAspect,
    fov_deg: f32,
) -> El {
    let pad_x = 58.0;
    let pad_y = 44.0;
    let avail_w = (w - pad_x * 2.0).max(160.0);
    let avail_h = (h - pad_y * 2.0).max(120.0);
    let r = aspect.ratio();
    let (fw, fh) = if avail_w / avail_h > r {
        (avail_h * r, avail_h)
    } else {
        (avail_w, avail_w / r)
    };
    let fx = ((w - fw) * 0.5).floor();
    let fy = ((h - fh) * 0.5).floor();
    let mask = c(tone::SCRIM).alpha(0.54);
    let brk = c(tone::ON_MEDIA).alpha(0.88);
    let blen = 16.0;

    el().key("stage3d-cam-viewfinder")
        .absolute(0.0, 0.0)
        .size(w, h)
        // Outer letterbox bars
        .child(el().absolute(0.0, 0.0).size(w, fy).fill(mask))
        .child(
            el().absolute(0.0, fy + fh)
                .size(w, (h - fy - fh).max(0.0))
                .fill(mask),
        )
        .child(el().absolute(0.0, fy).size(fx, fh).fill(mask))
        .child(
            el().absolute(fx + fw, fy)
                .size((w - fx - fw).max(0.0), fh)
                .fill(mask),
        )
        // Subtle frame outline + 4 crisp L-shaped viewfinder corner brackets
        .child(
            el().absolute(fx, fy)
                .size(fw, fh)
                .border(1.0, c(tone::ON_MEDIA).alpha(0.24)),
        )
        .child(el().absolute(fx, fy).size(blen, 2.0).fill(brk))
        .child(el().absolute(fx, fy).size(2.0, blen).fill(brk))
        .child(el().absolute(fx + fw - blen, fy).size(blen, 2.0).fill(brk))
        .child(el().absolute(fx + fw - 2.0, fy).size(2.0, blen).fill(brk))
        .child(el().absolute(fx, fy + fh - 2.0).size(blen, 2.0).fill(brk))
        .child(el().absolute(fx, fy + fh - blen).size(2.0, blen).fill(brk))
        .child(
            el().absolute(fx + fw - blen, fy + fh - 2.0)
                .size(blen, 2.0)
                .fill(brk),
        )
        .child(
            el().absolute(fx + fw - 2.0, fy + fh - blen)
                .size(2.0, blen)
                .fill(brk),
        )
        // Top-left readout: `机位 · 16:9 · FOV 50°`
        .child(
            row()
                .absolute(fx, (fy - 24.0).max(6.0))
                .h(20.0)
                .gap(8.0)
                .items_center()
                .child(caption(
                    format!("{cam_name}  ·  {}  ·  FOV {:.0}°", aspect.label(), fov_deg),
                    10.5,
                    font::MEDIUM,
                    tone::MEDIA_DIM,
                )),
        )
        // Top-right `× 退出预览`
        .child(
            row()
                .key("stage3d-exit-camview")
                .button_role()
                .label("退出机位预览")
                .absolute((fx + fw - 78.0).max(fx + 140.0), (fy - 24.0).max(6.0))
                .h(20.0)
                .px(6.0)
                .gap(4.0)
                .center()
                .radius(4.0)
                .hover(c(tone::MEDIA_BUTTON))
                .cursor(Cursor::Pointer)
                .child(glyph("close", 10.0, tone::MEDIA_DIM))
                .child(caption("退出预览", 10.5, font::MEDIUM, tone::MEDIA_DIM))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.stage3d.ui.view_mode = ViewMode::Director3D;
                    s.stage3d.bump();
                    tx.instant();
                }),
        )
}

pub(super) fn draw_left_gizmo_rail(s: &Studio) -> El {
    let top_y = if s.stage3d.ui.left_collapsed {
        48.0
    } else {
        12.0
    };
    let mut rail = col()
        .key("stage3d-gizmo-rail")
        .absolute(12.0, top_y)
        .w(32.0)
        .px(2.0)
        .py(4.0)
        .gap(3.0)
        .items_center()
        .radius(8.0)
        .fill(c(tone::SCRIM).alpha(0.72))
        .border(1.0, c(tone::ON_MEDIA).alpha(0.08));

    if !s.stage3d.ui.history_open {
        let pose_mode = s.stage3d.ui.is_pose_mode();
        let tools: &[(GizmoTool, &str, &str, &str)] = if pose_mode {
            &[
                (GizmoTool::Select, "select", "选择关节 · 0", "0"),
                (GizmoTool::Move, "move", "拖拽 IK 关节 · 1", "1"),
                (GizmoTool::Rotate, "refresh", "旋转关节 · 2", "2"),
            ]
        } else {
            &[
                (GizmoTool::Select, "select", "选择 · 0", "0"),
                (GizmoTool::Move, "move", "移动 · 1", "1"),
                (GizmoTool::Rotate, "refresh", "旋转 · 2", "2"),
                (GizmoTool::Scale, "expand", "缩放 · 3", "3"),
            ]
        };
        for (idx, &(tool, icon, label, sub)) in tools.iter().enumerate() {
            let active = s.stage3d.ui.tool == tool;
            rail = rail.child(rail_tool_btn(
                format!("stage3d-tool-{idx}"),
                icon,
                label,
                sub,
                active,
                true,
                move |s, tx| {
                    s.stage3d.ui.tool = tool;
                    s.stage3d.ui.drawing_trajectory.clear();
                    s.stage3d.bump();
                    tx.instant();
                },
            ));
        }

        if !pose_mode {
            let has_sel = s.stage3d.ui.selected_entity.is_some();
            rail = rail.child(rail_tool_btn(
                "stage3d-drop-ground",
                "align-bottom",
                "落到地面 · G",
                "G",
                false,
                has_sel,
                |s, tx| {
                    s.stage_drop_selected_to_ground();
                    tx.instant();
                },
            ));
        }
        rail = rail.child(el().size(20.0, 1.0).fill(c(tone::ON_MEDIA).alpha(0.14)));
    }

    rail.child(media_icon_btn(
        "stage3d-display-menu-btn",
        "eye",
        "视图设置",
        s.stage3d.ui.display_menu_open,
        true,
        |s, tx| {
            let next = !s.stage3d.ui.display_menu_open;
            s.stage3d.ui.close_popups();
            s.stage3d.ui.display_menu_open = next;
            tx.instant();
        },
    ))
}

/// Jimeng left-rail button with crisp tiny subscript shortcut digit (`0/1/2/3/G`).
fn rail_tool_btn(
    key: impl Into<String>,
    icon_name: &str,
    label: &str,
    sub: &str,
    active: bool,
    enabled: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    media_icon_btn(key, icon_name, label, active, enabled, act).child(
        caption(
            sub,
            7.5,
            font::MEDIUM,
            if active {
                tone::MEDIA_ACTIVE
            } else {
                tone::MEDIA_DIM
            },
        )
        .absolute(20.0, 18.0),
    )
}

pub(super) fn media_icon_btn(
    key: impl Into<String>,
    icon_name: &str,
    label: &str,
    active: bool,
    enabled: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let fg = if !enabled {
        tone::MEDIA_DIM
    } else if active {
        tone::MEDIA_ACTIVE
    } else {
        tone::ON_MEDIA
    };
    let mut b = el()
        .key(key.into())
        .button_role()
        .label(label)
        .size(28.0, 28.0)
        .center()
        .radius(radius::SMALL)
        .fill(
            c(if active {
                tone::MEDIA_BUTTON
            } else {
                tone::SCRIM
            })
            .alpha(if active { 0.95 } else { 0.0 }),
        )
        .child(glyph(icon_name, 14.0, fg));
    if enabled {
        b = b
            .hover(c(tone::MEDIA_BUTTON))
            .cursor(Cursor::Pointer)
            .on_press(act);
    }
    b
}

pub(super) fn media_chip(
    key: &str,
    label: &str,
    enabled: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let mut b = el()
        .key(key)
        .button_role()
        .label(label)
        .h(22.0)
        .px(8.0)
        .center()
        .radius(radius::SMALL)
        .fill(c(tone::SCRIM).alpha(0.74))
        .child(caption(
            label,
            font::MICRO,
            font::MEDIUM,
            if enabled {
                tone::ON_MEDIA
            } else {
                tone::MEDIA_DIM
            },
        ));
    if enabled {
        b = b
            .hover(c(tone::MEDIA_BUTTON))
            .cursor(Cursor::Pointer)
            .on_press(act);
    }
    b
}
