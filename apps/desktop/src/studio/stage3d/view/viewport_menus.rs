//! 1:1 Jimeng-aligned Viewport Floating Popovers split from `viewport.rs`:
//! - `[eye]` Display Settings popover (`jm_deep_13_eye_menu.png`): 地面 / 网格 / 运动路径 /
//!   对象名称 / 对象高度参考线 / 机位画幅遮罩 / 视角指示器 (+ 机位视锥体 / 角色骨骼)
//! - Bottom-Left `导演视角 v` View Mode popover (`jm_deep_14_view_menu.png`): lists `导演视角`,
//!   every individual scene camera (`机位 1`, `机位 2`, ...), `2D 俯视图` & `漫游 (WASD+QE)`
use crate::studio::Studio;
use paida_core::stage3d::StageOp;
use paida_feature_stage3d::ViewMode;
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, Tx, col, el, row};

pub(super) fn draw_display_popover(s: &Studio) -> El {
    let ground_on = s
        .stage3d
        .scene
        .as_ref()
        .is_none_or(|sc| sc.environment.ground_visible);
    let items: &[(&str, &str, bool)] = &[
        ("stage3d-disp-ground", "地面", ground_on),
        ("stage3d-disp-grid", "网格", s.stage3d.ui.show_grid),
        (
            "stage3d-disp-traj",
            "运动路径",
            s.stage3d.ui.show_trajectories,
        ),
        ("stage3d-disp-labels", "对象名称", s.stage3d.ui.show_labels),
        (
            "stage3d-disp-height",
            "对象高度参考线",
            s.stage3d.ui.show_height_guide,
        ),
        (
            "stage3d-disp-mask",
            "机位画幅遮罩",
            s.stage3d.ui.show_camera_mask,
        ),
        (
            "stage3d-disp-orient",
            "视角指示器",
            s.stage3d.ui.show_orientation_gizmo,
        ),
        ("stage3d-disp-cams", "机位视锥体", s.stage3d.ui.show_cameras),
        (
            "stage3d-disp-skel",
            "角色骨骼线框",
            s.stage3d.ui.show_skeleton,
        ),
    ];
    let mut pop = col()
        .key("stage3d-display-popover")
        .absolute(52.0, 128.0)
        .w(162.0)
        .px(6.0)
        .py(6.0)
        .gap(2.0)
        .radius(radius::ELEMENT)
        .fill(c(tone::SCRIM).alpha(0.92))
        .border(1.0, c(tone::ON_MEDIA).alpha(0.16))
        .hit();

    for (idx, &(key, text, on)) in items.iter().enumerate() {
        if idx == 7 {
            pop = pop.child(el().size(150.0, 1.0).fill(c(tone::ON_MEDIA).alpha(0.10)));
        }
        pop = pop.child(
            row()
                .key(key)
                .button_role()
                .label(text)
                .w(150.0)
                .h(24.0)
                .px(8.0)
                .items_center()
                .radius(radius::SMALL)
                .hover(c(tone::MEDIA_BUTTON))
                .cursor(Cursor::Pointer)
                .child(caption(text, font::MICRO, font::NORMAL, tone::ON_MEDIA))
                .child(el().grow(1.0))
                .child(caption(
                    if on { "✓" } else { "" },
                    font::MICRO,
                    font::MEDIUM,
                    tone::ON_MEDIA,
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    match idx {
                        0 => {
                            let next = !s
                                .stage3d
                                .scene
                                .as_ref()
                                .is_none_or(|sc| sc.environment.ground_visible);
                            s.stage_apply_ops(
                                &[StageOp::SetEnvironment {
                                    bg_mode: None,
                                    bg_color: None,
                                    bg_source_node: None,
                                    bg_image: None,
                                    ground_visible: Some(next),
                                    ground_snap: None,
                                    ground_opacity: None,
                                    ground_height: None,
                                    show_labels: None,
                                    show_skeleton: None,
                                    key_light_intensity: None,
                                    key_light_yaw_deg: None,
                                    key_light_pitch_deg: None,
                                    fill_light_intensity: None,
                                }],
                                false,
                            );
                        }
                        1 => s.stage3d.ui.show_grid = !s.stage3d.ui.show_grid,
                        2 => s.stage3d.ui.show_trajectories = !s.stage3d.ui.show_trajectories,
                        3 => s.stage3d.ui.show_labels = !s.stage3d.ui.show_labels,
                        4 => s.stage3d.ui.show_height_guide = !s.stage3d.ui.show_height_guide,
                        5 => s.stage3d.ui.show_camera_mask = !s.stage3d.ui.show_camera_mask,
                        6 => {
                            s.stage3d.ui.show_orientation_gizmo =
                                !s.stage3d.ui.show_orientation_gizmo
                        }
                        7 => s.stage3d.ui.show_cameras = !s.stage3d.ui.show_cameras,
                        8 => s.stage3d.ui.show_skeleton = !s.stage3d.ui.show_skeleton,
                        _ => {}
                    }
                    s.stage3d.bump();
                    tx.instant();
                }),
        );
    }
    pop
}

pub(super) fn draw_view_menu(s: &Studio, x: f32, bottom_anchor_y: f32) -> El {
    let cam_count = s
        .stage3d
        .scene
        .as_ref()
        .map_or(1, |sc| sc.cameras.len().max(1));
    let est_h = (3 + cam_count) as f32 * 28.0 + 22.0;
    let y = (bottom_anchor_y - est_h).max(16.0);

    let mut menu = col()
        .key("stage3d-view-menu")
        .absolute(x, y)
        .w(156.0)
        .px(6.0)
        .py(6.0)
        .gap(2.0)
        .radius(radius::ELEMENT)
        .fill(c(tone::SCRIM).alpha(0.92))
        .border(1.0, c(tone::ON_MEDIA).alpha(0.16))
        .hit();

    // 1. Director 3D View (`导演视角`, key `stage3d-vm-0`)
    let dir_on = !s.stage3d.ui.roam_mode && s.stage3d.ui.view_mode == ViewMode::Director3D;
    menu = menu.child(view_row(
        "stage3d-vm-0".into(),
        "导演视角",
        dir_on,
        |s, tx| {
            s.stage3d.ui.view_mode = ViewMode::Director3D;
            s.stage3d.ui.roam_mode = false;
            s.stage3d.ui.roam.clear();
            s.stage3d.ui.view_menu_open = false;
            s.stage3d.bump();
            tx.instant();
        },
    ));

    // 2. Every scene camera directly listed (`jm_deep_14_view_menu.png`; first keeps key `stage3d-vm-1`)
    if let Some(sc) = s.stage3d.scene.as_ref() {
        for (i, cam) in sc.cameras.iter().enumerate() {
            let cid = cam.id.clone();
            let active = !s.stage3d.ui.roam_mode
                && s.stage3d.ui.view_mode == ViewMode::Camera
                && s.stage3d
                    .ui
                    .active_camera_id
                    .as_deref()
                    .or_else(|| sc.cameras.first().map(|c| c.id.as_str()))
                    == Some(cid.as_str());
            let key = if i == 0 {
                "stage3d-vm-1".to_owned()
            } else {
                format!("stage3d-vm-cam-{i}")
            };
            menu = menu.child(view_row(key, &cam.name, active, move |s, tx| {
                s.stage3d.ui.active_camera_id = Some(cid.clone());
                s.stage3d.ui.view_mode = ViewMode::Camera;
                s.stage3d.ui.roam_mode = false;
                s.stage3d.ui.roam.clear();
                s.stage3d.ui.view_menu_open = false;
                s.stage3d.bump();
                tx.instant();
            }));
        }
    }

    // 3. Paida extension: `2D 俯视图` (key `stage3d-vm-2`) & `漫游 (WASD+QE)`
    let plan_on = !s.stage3d.ui.roam_mode && s.stage3d.ui.view_mode == ViewMode::Plan2D;
    let roam_on = s.stage3d.ui.roam_mode;
    menu.child(el().size(144.0, 1.0).fill(c(tone::ON_MEDIA).alpha(0.12)))
        .child(view_row(
            "stage3d-vm-2".into(),
            "2D 俯视图",
            plan_on,
            |s, tx| {
                s.stage3d.ui.view_mode = ViewMode::Plan2D;
                s.stage3d.ui.roam_mode = false;
                s.stage3d.ui.roam.clear();
                s.stage3d.ui.view_menu_open = false;
                s.stage3d.bump();
                tx.instant();
            },
        ))
        .child(view_row(
            "stage3d-roam".into(),
            "漫游 (WASD+QE)",
            roam_on,
            |s, tx| {
                s.stage3d.ui.roam_mode = !s.stage3d.ui.roam_mode;
                if !s.stage3d.ui.roam_mode {
                    s.stage3d.ui.roam.clear();
                }
                s.stage3d.ui.view_menu_open = false;
                tx.instant();
            },
        ))
}

fn view_row(
    key: String,
    label: &str,
    active: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .button_role()
        .label(label.to_owned())
        .w(144.0)
        .h(26.0)
        .px(8.0)
        .items_center()
        .radius(radius::SMALL)
        .fill(c(if active {
            tone::MEDIA_BUTTON
        } else {
            tone::SCRIM
        }))
        .hover(c(tone::MEDIA_BUTTON))
        .cursor(Cursor::Pointer)
        .child(caption(
            label,
            font::MICRO,
            font::MEDIUM,
            if active {
                tone::MEDIA_ACTIVE
            } else {
                tone::ON_MEDIA
            },
        ))
        .child(el().grow(1.0))
        .child(caption(
            if active { "✓" } else { "" },
            font::MICRO,
            font::MEDIUM,
            tone::MEDIA_ACTIVE,
        ))
        .on_press(act)
}
