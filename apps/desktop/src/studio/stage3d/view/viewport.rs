//! 1:1 Jimeng-aligned Interactive 3D Viewport hosted on `El::effect(STAGE_MAIN_SLOT)`:
//! - Adaptive floating vertical left gizmo rail (`0/1/2/3`, `落到地面 · G`, `绘制路径`, `[eye]` view settings)
//! - Clean borderless 3D actor labels + live cyan skeleton joint handles in Pose/IK mode
//! - Cinematic `机位视角` aspect-ratio letterbox viewfinder mask with corner brackets & `× 退出预览`
//! - Floating top-right PiP camera preview (`STAGE_PIP_SLOT`) with camera switcher, split & collapse
//! - Floating bottom-left `导演视角 v` view-mode dropdown (`导演视角 / 机位视角 / 2D 俯视图 / 漫游模式`)
//! - Floating bottom-right `镜头素材` shot tray + 3D XYZ Orientation Gizmo + `FOV` + `重置视角`
//! Strictly uses fixed media swatches (`MEDIA*`, `ON_MEDIA`, `SCRIM`) so switching
//! Day/Night theme NEVER alters the 3D scene or overlay appearance.
mod overlays;
use super::{gizmo_cube, shot_tray, viewport_gestures, viewport_menus};
use crate::studio::{Studio, controls::glyph, stage3d::pick};
use overlays::{draw_camera_viewfinder_mask, draw_left_gizmo_rail, media_chip, media_icon_btn};
use paida_core::stage3d::{StageAspect, Vec3};
use paida_feature_stage3d::{GizmoTool, STAGE_MAIN_SLOT, STAGE_PIP_SLOT, ViewMode};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, Drag, El, Phase, PointerButton, Tx, col, el, memo, row};

pub fn draw(s: &Studio, w: f32, h: f32) -> El {
    let split = s.stage3d.ui.split_preview && s.stage3d.ui.pip_open;
    let main_w = if split { (w * 0.56).floor() } else { w };
    let pip_w = if split {
        (w - main_w - 1.0).max(160.0)
    } else {
        s.stage3d.ui.pip_size[0].clamp(180.0, (w * 0.44).clamp(180.0, 420.0))
    };
    let pip_h = if split {
        h
    } else {
        s.stage3d.ui.pip_size[1].clamp(108.0, (h * 0.42).clamp(108.0, 260.0))
    };

    s.stage3d.main_rect.set([0.0, 0.0, main_w, h]);

    let cursor =
        if s.stage3d.ui.pending_placement.is_some() || s.stage3d.ui.tool == GizmoTool::Trajectory {
            Cursor::Crosshair
        } else if matches!(
            s.stage3d.ui.tool,
            GizmoTool::Move | GizmoTool::Rotate | GizmoTool::Scale
        ) {
            Cursor::Grab
        } else {
            Cursor::Default
        };

    let mut main = el()
        .key("stage3d-main-viewport")
        .absolute(0.0, 0.0)
        .size(main_w, h)
        .effect(STAGE_MAIN_SLOT)
        .fill(c(tone::MEDIA))
        .cursor(cursor)
        .pointer_buttons([
            PointerButton::Primary,
            PointerButton::Secondary,
            PointerButton::Middle,
        ])
        .on_layout_tx(|s: &mut Studio, rect, _| {
            s.stage3d.main_rect.set(rect);
        })
        .on_wheel(viewport_gestures::handle_wheel)
        .on_magnify(viewport_gestures::handle_magnify)
        .on_drag(viewport_gestures::handle_drag);

    let mut live_cam = None;
    let mut shot_summary = String::new();
    let mut active_cam_info = ("机位 1".to_owned(), StageAspect::Wide, 50.0f32);

    if let (Some(scene), Some(eval)) = (s.stage3d.scene.as_ref(), s.stage3d.eval_frame()) {
        let cam = pick::resolve_camera(
            scene,
            &eval,
            s.stage3d.ui.view_mode,
            s.stage3d.ui.active_camera_id.as_deref(),
            main_w / h.max(1.0),
        );
        live_cam = Some(cam);
        shot_summary = s.stage3d.shot_summary();
        if let Some(ec) = eval.camera(s.stage3d.ui.active_camera_id.as_deref()) {
            active_cam_info = (ec.entity.name.clone(), ec.aspect, ec.fov_deg);
        }

        // Pure borderless floating Jimeng 3D actor labels (zero dark pill box behind text!)
        if s.stage3d.ui.show_labels {
            for a in &eval.actors {
                if !a.entity.visible {
                    continue;
                }
                let head =
                    a.transform.pos() + Vec3::new(0.0, a.entity.preset.height_m() + 0.15, 0.0);
                if let Some([sx, sy, depth]) = cam.project(head, main_w, h)
                    && (0.0..=1.0).contains(&depth)
                    && sx > 52.0
                    && sx < main_w - 60.0
                    && sy > 18.0
                    && sy < h - 56.0
                {
                    let lw =
                        (a.entity.name.chars().count() as f32 * 11.0 + 10.0).clamp(40.0, 128.0);
                    main = main.child(
                        el().absolute((sx - lw * 0.5).max(52.0), (sy - 12.0).max(10.0))
                            .size(lw, 18.0)
                            .center()
                            .child(caption(&a.entity.name, 10.5, font::MEDIUM, tone::ON_MEDIA)),
                    );
                }
            }
            // Show 3D measurement callouts only when browsing Calibration (`物体 -> 实尺`)
            // so default 3D studio & environment views remain 100% clean like Jimeng.
            let in_calibration_tab = s.stage3d.ui.left_tab == paida_feature_stage3d::LeftTab::Props
                && s.stage3d.ui.asset_subfilter == 3;
            if s.stage3d.ui.view_mode != ViewMode::Camera
                && in_calibration_tab
                && !s.stage3d.ui.history_open
            {
                for m in &scene.calibration.measurements {
                    let mid = (Vec3::from_array(m.from) + Vec3::from_array(m.to)) * 0.5
                        + Vec3::new(0.0, 0.12, 0.0);
                    if let Some([sx, sy, depth]) = cam.project(mid, main_w, h)
                        && (0.0..=1.0).contains(&depth)
                    {
                        main = main.child(
                            el().absolute(
                                (sx - 30.0).clamp(52.0, (main_w - 86.0).max(52.0)),
                                (sy - 10.0).clamp(16.0, (h - 52.0).max(16.0)),
                            )
                            .h(18.0)
                            .px(6.0)
                            .center()
                            .radius(9.0)
                            .fill(c(tone::SCRIM).alpha(0.74))
                            .child(caption(
                                format!("{} ({:.2}m)", m.label, m.distance_m),
                                font::MICRO,
                                font::MEDIUM,
                                tone::MEDIA_FAVORITE,
                            )),
                        );
                    }
                }
            }
        }

        // Refined 7px Jimeng glowing cyan joint dots in Pose tab or IK tool (`jm_deep_11_pose_tab.png`)
        let show_joints = s.stage3d.ui.is_pose_mode() || s.stage3d.ui.tool == GizmoTool::PoseIk;
        if show_joints
            && let Some(sel) = s.stage3d.ui.selected_entity.as_deref()
            && let Some(actor) = eval.actors.iter().find(|a| a.entity.id == sel)
        {
            for &bone in pick::IK_HANDLES {
                if let Some(&pos) = actor.skeleton.positions.get(&bone)
                    && let Some([sx, sy, depth]) = cam.project(pos, main_w, h)
                    && (0.0..=1.0).contains(&depth)
                {
                    let active_bone = s.stage3d.ui.selected_bone.as_deref() == Some(bone.label());
                    main = main.child(
                        el().key(format!("stage3d-joint-{}", bone.label()))
                            .absolute(sx - 3.5, sy - 3.5)
                            .size(7.0, 7.0)
                            .radius(3.5)
                            .fill(c(if active_bone {
                                tone::MEDIA_FAVORITE
                            } else {
                                tone::MEDIA_ACTIVE
                            }))
                            .border(1.0, c(tone::ON_MEDIA).alpha(0.85)),
                    );
                }
            }
        }
    }

    // Cinematic `机位视角` aspect-ratio viewfinder letterbox mask (`jm_deep_20_cam_view.png`)
    if s.stage3d.ui.view_mode == ViewMode::Camera && s.stage3d.ui.show_camera_mask {
        main = main.child(draw_camera_viewfinder_mask(
            main_w,
            h,
            &active_cam_info.0,
            active_cam_info.1,
            active_cam_info.2,
        ));
    }

    // 1. Floating Vertical Left Gizmo Rail (memoized across 60fps orbit/pan/zoom!)
    let rail_ver = (
        s.stage3d.ui.left_collapsed,
        s.stage3d.ui.history_open,
        s.stage3d.ui.tool,
        s.stage3d.ui.actor_tab,
        s.stage3d.ui.mode,
        s.stage3d.ui.selected_entity.is_some(),
        s.stage3d.ui.display_menu_open,
    );
    main = main.child(memo("stage3d-rail-memo", rail_ver, || {
        el().child(draw_left_gizmo_rail(s))
    }));
    if s.stage3d.ui.display_menu_open {
        main = main.child(viewport_menus::draw_display_popover(s));
    }

    // Floating sidebar expand chip when left panel is collapsed
    if s.stage3d.ui.left_collapsed {
        main = main.child(
            media_icon_btn(
                "stage3d-left-expand",
                "side",
                "展开资产面板",
                false,
                true,
                |s, tx| {
                    s.stage3d.ui.left_collapsed = false;
                    s.stage3d.bump();
                    tx.instant();
                },
            )
            .absolute(12.0, 12.0),
        );
    }

    // 2. Trajectory Drawing HUD (top-center when active)
    if s.stage3d.ui.tool == GizmoTool::Trajectory {
        let pts = s.stage3d.ui.drawing_trajectory.len();
        let kind_txt = if s.stage3d.ui.trajectory_for_target {
            "注视点路径"
        } else if s.stage3d.ui.trajectory_walks {
            "行走路径"
        } else {
            "移动路径"
        };
        main = main.child(
            row()
                .absolute(((main_w - 320.0) * 0.5).max(58.0), 14.0)
                .h(30.0)
                .px(10.0)
                .gap(8.0)
                .center()
                .radius(15.0)
                .fill(c(tone::SCRIM).alpha(0.84))
                .border(1.0, c(tone::MEDIA_ACTIVE).alpha(0.45))
                .child(caption(
                    format!("点击地面绘制{kind_txt}（已选 {pts} 点）"),
                    font::MICRO,
                    font::MEDIUM,
                    tone::ON_MEDIA,
                ))
                .child(media_chip(
                    "stage3d-traj-commit",
                    "完成",
                    pts >= 2,
                    |s, tx| {
                        viewport_gestures::commit_drawn_trajectory(s);
                        tx.instant();
                    },
                ))
                .child(media_chip(
                    "stage3d-traj-clear",
                    "清空",
                    pts > 0,
                    |s, tx| {
                        s.stage3d.ui.drawing_trajectory.clear();
                        s.stage3d.bump();
                        tx.instant();
                    },
                )),
        );
    }

    // 3. Bottom-Left Floating View Mode Switcher (`[compass] 导演视角 v` / `机位视角 · 机位 v`)
    let view_label = if s.stage3d.ui.roam_mode {
        "漫游模式".to_owned()
    } else if s.stage3d.ui.view_mode == ViewMode::Camera {
        format!("机位视角 · {}", active_cam_info.0)
    } else {
        s.stage3d.ui.view_mode.label().to_owned()
    };
    main = main.child(
        row()
            .key("stage3d-view-menu-btn")
            .button_role()
            .label("切换视角")
            .absolute(14.0, (h - 42.0).max(16.0))
            .h(30.0)
            .px(10.0)
            .gap(6.0)
            .center()
            .radius(radius::ELEMENT)
            .fill(c(tone::SCRIM).alpha(0.78))
            .hover(c(tone::MEDIA_BUTTON))
            .border(1.0, c(tone::ON_MEDIA).alpha(0.14))
            .cursor(Cursor::Pointer)
            .child(glyph(
                if s.stage3d.ui.view_mode == ViewMode::Camera {
                    "camera"
                } else {
                    "compass"
                },
                13.0,
                tone::ON_MEDIA,
            ))
            .child(caption(
                view_label,
                font::MICRO,
                font::MEDIUM,
                tone::ON_MEDIA,
            ))
            .child(glyph("drop", 10.0, tone::MEDIA_DIM))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                let next = !s.stage3d.ui.view_menu_open;
                s.stage3d.ui.close_popups();
                s.stage3d.ui.view_menu_open = next;
                tx.instant();
            }),
    );
    if s.stage3d.ui.view_menu_open {
        main = main.child(viewport_menus::draw_view_menu(
            s,
            14.0,
            (h - 48.0).max(16.0),
        ));
    }

    // 4. Bottom-Center Floating Director Shot & AI Assistant Pill (memoized across orbit!)
    if main_w >= 460.0 && !shot_summary.is_empty() {
        let bar_w = (main_w - 290.0).clamp(240.0, 410.0);
        let bx = (main_w - bar_w) * 0.5;
        let by = (h - 44.0).max(16.0);
        let bbar_ver = (bar_w.to_bits(), bx.to_bits(), by.to_bits(), &shot_summary);
        main = main.child(memo("stage3d-bbar-memo", bbar_ver, || {
            el().child(
                row()
                    .key("stage3d-bottom-bar")
                    .absolute(bx, by)
                    .size(bar_w, 34.0)
                    .px(10.0)
                    .gap(8.0)
                    .items_center()
                    .radius(17.0)
                    .fill(c(tone::SCRIM).alpha(0.80))
                    .border(1.0, c(tone::ON_MEDIA).alpha(0.14))
                    .child(
                        row()
                            .key("stage3d-open-director")
                            .button_role()
                            .label("用导演助手搭建与调整场景")
                            .h(22.0)
                            .px(8.0)
                            .gap(4.0)
                            .center()
                            .radius(11.0)
                            .fill(c(tone::MEDIA_BUTTON))
                            .hover(c(tone::BLUE))
                            .cursor(Cursor::Pointer)
                            .child(glyph("sparkle", 11.5, tone::MEDIA_ACTIVE))
                            .child(caption("导演助手", 10.0, font::MEDIUM, tone::ON_MEDIA))
                            .on_press(|s: &mut Studio, tx: &mut Tx| {
                                let nid = s.stage3d.ui.open_node_id;
                                if s.leave_stage_editor()
                                    && let Some(id) = nid
                                {
                                    s.show_director(Some(id));
                                }
                                tx.instant();
                            }),
                    )
                    .child(caption(
                        format!("构图 · {shot_summary}"),
                        font::MICRO,
                        font::NORMAL,
                        tone::MEDIA_DIM,
                    ))
                    .child(el().grow(1.0))
                    .child(
                        el().key("stage3d-quick-capture")
                            .button_role()
                            .label("快速拍照到画布")
                            .size(24.0, 24.0)
                            .center()
                            .radius(12.0)
                            .fill(c(tone::MEDIA_BUTTON))
                            .hover(c(tone::BLUE))
                            .cursor(Cursor::Pointer)
                            .child(glyph("up", 12.0, tone::ON_MEDIA))
                            .on_press(|s: &mut Studio, tx: &mut Tx| {
                                s.stage_capture_now();
                                tx.instant();
                            }),
                    ),
            )
        }));
    }

    // 5. Bottom-Right Floating `镜头素材` Shot Tray (collapsible!) + 3D XYZ Orientation Gizmo
    let tray_bottom =
        if s.stage3d.ui.show_orientation_gizmo && s.stage3d.ui.view_mode != ViewMode::Camera {
            128.0
        } else {
            16.0
        };
    if s.stage3d.ui.shot_tray_open && main_w >= 280.0 && h >= 220.0 {
        let tray_h = if s.stage3d.ui.shot_tray_collapsed {
            34.0
        } else {
            258.0
        };
        main = main.child(shot_tray::draw(
            s,
            (main_w - 246.0).max(52.0),
            (h - tray_bottom - tray_h).max(16.0),
        ));
    }
    if let Some(cam) = live_cam
        && s.stage3d.ui.show_orientation_gizmo
        && s.stage3d.ui.view_mode != ViewMode::Camera
        && main_w >= 260.0
        && h >= 220.0
    {
        main = main.child(gizmo_cube::draw(cam, main_w - 82.0, h - 122.0));
    }

    let mut container = el()
        .key("stage3d-viewport-container")
        .size(w, h)
        .fill(c(tone::MEDIA))
        .child(main);

    if s.stage3d.ui.right_collapsed {
        container = container.child(
            media_icon_btn(
                "stage3d-right-expand",
                "side",
                "展开对象与属性面板",
                false,
                true,
                |s, tx| {
                    s.stage3d.ui.right_collapsed = false;
                    s.stage3d.bump();
                    tx.instant();
                },
            )
            .absolute((w - 40.0).max(12.0), 12.0),
        );
    }

    // 6. Top-Right Floating PiP Camera Preview (`STAGE_PIP_SLOT`) matching `jm_deep_02b_actor_loaded.png`
    if s.stage3d.ui.pip_open && s.stage3d.ui.view_mode != ViewMode::Camera {
        let pip_x = if split {
            main_w + 1.0
        } else {
            (w - pip_w
                - if s.stage3d.ui.right_collapsed {
                    48.0
                } else {
                    14.0
                })
            .max(58.0)
        };
        let pip_y = if split { 0.0 } else { 12.0 };
        let cam_name = active_cam_info.0.as_str();
        let start_size = [pip_w, pip_h];

        let mut pip = el()
            .key("stage3d-pip-panel")
            .absolute(pip_x, pip_y)
            .size(pip_w, pip_h)
            .radius(if split { 0.0 } else { radius::MENU })
            .clip_rounded(if split { 0.0 } else { radius::MENU })
            .fill(c(tone::MEDIA_TILE))
            .border(1.0, c(tone::ON_MEDIA).alpha(0.18))
            .child(
                el().key("stage3d-pip-surface")
                    .absolute(0.0, 0.0)
                    .size(pip_w, pip_h)
                    .effect(STAGE_PIP_SLOT),
            )
            .child(
                row()
                    .key("stage3d-pip-cam-btn")
                    .button_role()
                    .label("切换预览机位")
                    .absolute(8.0, 8.0)
                    .h(22.0)
                    .px(7.0)
                    .gap(4.0)
                    .center()
                    .radius(radius::SMALL)
                    .fill(c(tone::SCRIM).alpha(0.74))
                    .hover(c(tone::MEDIA_BUTTON))
                    .cursor(Cursor::Pointer)
                    .child(caption("⋮⋮", 9.0, font::MEDIUM, tone::MEDIA_DIM))
                    .child(caption(cam_name, font::MICRO, font::MEDIUM, tone::ON_MEDIA))
                    .child(glyph("drop", 9.0, tone::MEDIA_DIM))
                    .on_press(|s: &mut Studio, tx: &mut Tx| {
                        let next = !s.stage3d.ui.pip_cam_menu_open;
                        s.stage3d.ui.close_popups();
                        s.stage3d.ui.pip_cam_menu_open = next;
                        tx.instant();
                    }),
            )
            .child(
                el().key("stage3d-pip-hide")
                    .button_role()
                    .label("收起机位预览")
                    .absolute((pip_w - 30.0).max(8.0), 8.0)
                    .size(22.0, 22.0)
                    .center()
                    .radius(radius::SMALL)
                    .fill(c(tone::SCRIM).alpha(0.74))
                    .hover(c(tone::MEDIA_BUTTON))
                    .cursor(Cursor::Pointer)
                    .child(glyph("up", 11.0, tone::ON_MEDIA))
                    .on_press(|s: &mut Studio, tx: &mut Tx| {
                        s.stage3d.ui.pip_open = false;
                        s.stage3d.ui.split_preview = false;
                        s.stage3d.bump();
                        tx.instant();
                    }),
            );

        // Jimeng bottom-left `L` interactive corner resize handle!
        if !split {
            pip = pip.child(
                el().key("stage3d-pip-resize")
                    .button_role()
                    .label("拖动缩放机位预览窗口")
                    .absolute(4.0, (pip_h - 20.0).max(24.0))
                    .size(18.0, 18.0)
                    .cursor(Cursor::ResizeEw)
                    .child(
                        el().absolute(3.0, 5.0)
                            .size(1.6, 10.0)
                            .fill(c(tone::ON_MEDIA).alpha(0.76)),
                    )
                    .child(
                        el().absolute(3.0, 13.4)
                            .size(10.0, 1.6)
                            .fill(c(tone::ON_MEDIA).alpha(0.76)),
                    )
                    .on_drag(move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
                        if matches!(d.phase, Phase::Move) {
                            let nw = (start_size[0] - d.dx).clamp(180.0, 420.0);
                            let nh = (start_size[1] + d.dy).clamp(108.0, 260.0);
                            s.stage3d.ui.pip_size = [nw, nh];
                            s.stage3d.bump_view();
                            tx.instant();
                        }
                    }),
            );
        }

        container = container.child(pip);

        if s.stage3d.ui.pip_cam_menu_open
            && let Some(sc) = s.stage3d.scene.as_ref()
        {
            let mut menu = col()
                .key("stage3d-pip-cam-menu")
                .absolute(pip_x + 8.0, pip_y + 34.0)
                .w(128.0)
                .px(4.0)
                .py(4.0)
                .gap(2.0)
                .radius(radius::ELEMENT)
                .fill(c(tone::SCRIM).alpha(0.92))
                .border(1.0, c(tone::ON_MEDIA).alpha(0.16));
            for cam in &sc.cameras {
                let cid = cam.id.clone();
                let active = s.stage3d.ui.active_camera_id.as_deref() == Some(cid.as_str());
                menu = menu.child(
                    row()
                        .key(format!("stage3d-pip-pick-{cid}"))
                        .button_role()
                        .label(cam.name.clone())
                        .w(120.0)
                        .h(24.0)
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
                            &cam.name,
                            font::MICRO,
                            font::MEDIUM,
                            tone::ON_MEDIA,
                        ))
                        .on_press(move |s: &mut Studio, tx: &mut Tx| {
                            s.stage3d.ui.active_camera_id = Some(cid.clone());
                            s.stage3d.ui.pip_cam_menu_open = false;
                            s.stage3d.bump();
                            tx.instant();
                        }),
                );
            }
            menu = menu
                .child(el().size(120.0, 1.0).fill(c(tone::ON_MEDIA).alpha(0.12)))
                .child(
                    row()
                        .key("stage3d-pip-split")
                        .button_role()
                        .label(if split {
                            "恢复浮窗预览"
                        } else {
                            "左右分屏预览"
                        })
                        .w(120.0)
                        .h(24.0)
                        .px(8.0)
                        .items_center()
                        .radius(radius::SMALL)
                        .hover(c(tone::MEDIA_BUTTON))
                        .cursor(Cursor::Pointer)
                        .child(caption(
                            if split {
                                "恢复浮窗"
                            } else {
                                "分屏预览"
                            },
                            font::MICRO,
                            font::MEDIUM,
                            tone::MEDIA_ACTIVE,
                        ))
                        .on_press(|s: &mut Studio, tx: &mut Tx| {
                            s.stage3d.ui.split_preview = !s.stage3d.ui.split_preview;
                            s.stage3d.ui.pip_cam_menu_open = false;
                            s.stage3d.bump();
                            tx.instant();
                        }),
                );
            container = container.child(menu);
        }
    } else if s.stage3d.ui.view_mode != ViewMode::Camera {
        container = container.child(
            media_chip("stage3d-pip-show", "机位预览", true, |s, tx| {
                s.stage3d.ui.pip_open = true;
                s.stage3d.bump();
                tx.instant();
            })
            .absolute((w - 86.0).max(58.0), 12.0),
        );
    }

    container
}
