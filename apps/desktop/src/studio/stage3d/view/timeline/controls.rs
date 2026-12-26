use super::*;

pub(super) fn draw_timeline_menu(s: &Studio, menu: &TimelineMenu) -> El {
    let mut pop = col()
        .key("stage3d-tl-popover")
        .absolute(140.0, 24.0)
        .w(156.0)
        .px(5.0)
        .py(5.0)
        .gap(2.0)
        .radius(radius::ELEMENT)
        .fill(c(tone::PANEL))
        .border(1.0, c(tone::EDGE_STRONG))
        .hit();

    match menu {
        TimelineMenu::ActorRow(aid) => {
            let a1 = aid.clone();
            let a2 = aid.clone();
            let a3 = aid.clone();
            let a4 = aid.clone();
            pop = pop
                .child(tl_menu_item(
                    "stage3d-tlm-action",
                    "play",
                    "添加动作到时间轴",
                    move |s, tx| {
                        // Opens Jimeng 4-column visual Action & Pose Library modal!
                        s.stage3d.ui.pose_modal_actor = Some(a1.clone());
                        s.stage3d.ui.pose_modal_tab = 0;
                        s.stage3d.ui.pose_modal_open = true;
                        s.stage3d.ui.timeline_menu = None;
                        tx.instant();
                    },
                ))
                .child(tl_menu_item(
                    "stage3d-tlm-walk",
                    "compass",
                    "绘制行走路径",
                    move |s, tx| {
                        s.stage3d.ui.select_entity(Some(a2.clone()));
                        s.stage3d.ui.trajectory_walks = true;
                        s.stage3d.ui.tool = GizmoTool::Trajectory;
                        s.stage3d.ui.drawing_trajectory.clear();
                        s.stage3d.ui.timeline_menu = None;
                        s.stage3d.bump();
                        tx.instant();
                    },
                ))
                .child(tl_menu_item(
                    "stage3d-tlm-move",
                    "move",
                    "绘制移动路径",
                    move |s, tx| {
                        s.stage3d.ui.select_entity(Some(a3.clone()));
                        s.stage3d.ui.trajectory_walks = false;
                        s.stage3d.ui.tool = GizmoTool::Trajectory;
                        s.stage3d.ui.drawing_trajectory.clear();
                        s.stage3d.ui.timeline_menu = None;
                        s.stage3d.bump();
                        tx.instant();
                    },
                ))
                .child(tl_menu_item(
                    "stage3d-tlm-kf",
                    "add",
                    "记录当前关键帧",
                    move |s, tx| {
                        s.stage3d.ui.select_entity(Some(a4.clone()));
                        s.stage_insert_keyframe_for_selected();
                        s.stage3d.ui.timeline_menu = None;
                        tx.instant();
                    },
                ));
        }
        TimelineMenu::CameraRow(cid) => {
            let c1 = cid.clone();
            let c2 = cid.clone();
            let c3 = cid.clone();
            let c4 = cid.clone();
            pop = pop
                .child(tl_menu_item(
                    "stage3d-tlm-dolly",
                    "film",
                    "添加运镜",
                    move |s, tx| {
                        s.stage3d.ui.active_camera_id = Some(c1.clone());
                        s.stage3d.ui.left_collapsed = false;
                        s.stage3d.ui.history_open = false;
                        s.stage3d.ui.left_tab = LeftTab::Cameras;
                        s.stage3d.ui.asset_subfilter = 1; // Opens Jimeng `运镜` catalog!
                        s.stage3d.ui.timeline_menu = None;
                        tx.instant();
                    },
                ))
                .child(tl_menu_item(
                    "stage3d-tlm-cam-path",
                    "compass",
                    "绘制机位路径",
                    move |s, tx| {
                        s.stage3d.ui.select_entity(Some(c2.clone()));
                        s.stage3d.ui.trajectory_walks = false;
                        s.stage3d.ui.trajectory_for_target = false;
                        s.stage3d.ui.tool = GizmoTool::Trajectory;
                        s.stage3d.ui.drawing_trajectory.clear();
                        s.stage3d.ui.timeline_menu = None;
                        s.stage3d.bump();
                        tx.instant();
                    },
                ))
                .child(tl_menu_item(
                    "stage3d-tlm-tgt-path",
                    "aim",
                    "绘制注视点路径",
                    move |s, tx| {
                        s.stage3d.ui.active_camera_id = Some(c3.clone());
                        s.stage3d.ui.select_entity(Some(c3.clone()));
                        s.stage3d.ui.trajectory_walks = false;
                        s.stage3d.ui.trajectory_for_target = true;
                        s.stage3d.ui.tool = GizmoTool::Trajectory;
                        s.stage3d.ui.drawing_trajectory.clear();
                        s.stage3d.ui.timeline_menu = None;
                        s.stage3d.bump();
                        tx.instant();
                    },
                ))
                .child(tl_menu_item(
                    "stage3d-tlm-cam-kf",
                    "add",
                    "记录机位关键帧",
                    move |s, tx| {
                        s.stage3d.ui.select_entity(Some(c4.clone()));
                        s.stage_insert_keyframe_for_selected();
                        s.stage3d.ui.timeline_menu = None;
                        tx.instant();
                    },
                ));
        }
        TimelineMenu::ShotCut => {
            pop = pop.child(caption("选择机位", 10.0, font::NORMAL, tone::MUTED).px(6.0));
            if let Some(sc) = s.stage3d.scene.as_ref() {
                for cam in &sc.cameras {
                    let cid = cam.id.clone();
                    pop = pop.child(tl_menu_item(
                        format!("stage3d-tlm-cut-{cid}"),
                        "camera",
                        &cam.name,
                        move |s, tx| {
                            let st = s.stage3d.ui.current_frame;
                            let en = s
                                .stage3d
                                .scene
                                .as_ref()
                                .map_or(st + 45, |sc| (st + 45).min(sc.timeline.end_frame));
                            if en > st {
                                s.stage_apply_ops(
                                    &[StageOp::SetShotCut {
                                        start_frame: st,
                                        end_frame: en,
                                        camera_id: cid.clone(),
                                    }],
                                    false,
                                );
                                s.stage3d.ui.use_shot_cuts = true;
                            }
                            s.stage3d.ui.timeline_menu = None;
                            tx.instant();
                        },
                    ));
                }
            }
        }
    }
    pop
}

fn tl_menu_item(
    key: impl Into<String>,
    icon_name: &str,
    label: &str,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .key(key.into())
        .button_role()
        .label(label.to_owned())
        .w(144.0)
        .h(24.0)
        .px(7.0)
        .gap(6.0)
        .items_center()
        .radius(radius::SMALL)
        .hover(c(tone::HOVER))
        .cursor(Cursor::Pointer)
        .child(glyph(icon_name, 11.5, tone::SECONDARY))
        .child(caption(label, font::MICRO, font::NORMAL, tone::INK))
        .on_press(act)
}

pub(super) fn dur_btn(key: &str, txt: &str, act: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    el().key(key)
        .button_role()
        .label(txt.to_owned())
        .size(16.0, 16.0)
        .center()
        .radius(3.0)
        .hover(c(tone::HOVER))
        .cursor(Cursor::Pointer)
        .child(caption(txt, 10.0, font::MEDIUM, tone::SECONDARY))
        .on_press(act)
}

pub(super) fn tl_icon(
    key: &str,
    icon_name: &str,
    label: &str,
    active: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .button_role()
        .label(label)
        .size(24.0, 24.0)
        .center()
        .radius(radius::SMALL)
        .fill(c(if active { tone::CARD } else { tone::PANEL }))
        .hover(c(tone::HOVER))
        .cursor(Cursor::Pointer)
        .child(glyph(
            icon_name,
            12.5,
            if active { tone::BLUE } else { tone::SECONDARY },
        ))
        .on_press(act)
}
