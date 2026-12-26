//! 1:1 Jimeng-aligned `姿势` (Pose & Joint Editor) tab inside right-panel `属性`
//! matching `jm_deep_11_pose_tab.png`:
//! - Header card: `<角色名> / 姿势` + `预设姿势` (opens 4-col visual modal) + `重置`
//! - 7 collapsible body-part joint groups (`身体整体`, `胸腰`, `头部`, `左臂`, `右臂`, `左腿`, `右腿`)
//!   using sleek Jimeng horizontal drag-to-scrub numeric fields!
use super::right_widgets::scrub_field;
use crate::studio::{Studio, controls::glyph};
use paida_core::stage3d::{ActorEntity, BoneId, StageOp, pose_presets};
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, Tx, col, el, row};

struct BodyGroup {
    title: &'static str,
    bone: BoneId,
    axes: [&'static str; 3],
}

const GROUPS: &[BodyGroup] = &[
    BodyGroup {
        title: "身体整体",
        bone: BoneId::Hips,
        axes: ["前后倾", "转身", "侧倾"],
    },
    BodyGroup {
        title: "胸腰",
        bone: BoneId::Chest,
        axes: ["前后倾", "转身", "侧倾"],
    },
    BodyGroup {
        title: "头部",
        bone: BoneId::Head,
        axes: ["点头", "转头", "歪头"],
    },
    BodyGroup {
        title: "左臂",
        bone: BoneId::LeftUpperArm,
        axes: ["前摆", "旋转", "抬举"],
    },
    BodyGroup {
        title: "右臂",
        bone: BoneId::RightUpperArm,
        axes: ["前摆", "旋转", "抬举"],
    },
    BodyGroup {
        title: "左腿",
        bone: BoneId::LeftUpperLeg,
        axes: ["抬腿", "旋转", "外展"],
    },
    BodyGroup {
        title: "右腿",
        bone: BoneId::RightUpperLeg,
        axes: ["抬腿", "旋转", "外展"],
    },
];

pub(super) fn build(s: &Studio, actor: &ActorEntity, w: f32) -> El {
    let mut stack = col().w(w).gap(8.0);
    let aid_reset = actor.id.clone();
    let aid_modal = actor.id.clone();
    let pose_label = pose_presets()
        .iter()
        .find(|p| p.id == actor.pose.preset_id)
        .map_or("自定义", |p| p.name);

    // Header summary card matching `jm_deep_11_pose_tab.png`
    stack = stack.child(
        row()
            .w(w)
            .h(42.0)
            .px(8.0)
            .gap(6.0)
            .items_center()
            .radius(6.0)
            .fill(c(tone::CARD))
            .child(glyph("person", 15.0, tone::SECONDARY))
            .child(
                col()
                    .gap(1.0)
                    .child(caption(&actor.name, font::MICRO, font::MEDIUM, tone::INK))
                    .child(caption(pose_label, 9.5, font::NORMAL, tone::MUTED)),
            )
            .child(el().grow(1.0))
            .child(
                el().key("stage3d-pose-presets-btn")
                    .button_role()
                    .label("预设姿势")
                    .h(22.0)
                    .px(8.0)
                    .center()
                    .radius(4.0)
                    .fill(c(if s.stage3d.ui.pose_modal_open {
                        tone::ACCENT_ACTIVE
                    } else {
                        tone::PANEL_QUIET
                    }))
                    .hover(c(tone::HOVER))
                    .cursor(Cursor::Pointer)
                    .child(caption("预设姿势", 10.0, font::MEDIUM, tone::INK))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.stage3d.ui.pose_modal_actor = Some(aid_modal.clone());
                        s.stage3d.ui.pose_modal_tab = 1; // 静态姿势
                        s.stage3d.ui.pose_modal_open = true;
                        tx.instant();
                    }),
            )
            .child(
                el().key("stage3d-pose-reset")
                    .button_role()
                    .label("重置姿势")
                    .size(24.0, 24.0)
                    .center()
                    .radius(radius::SMALL)
                    .hover(c(tone::HOVER))
                    .cursor(Cursor::Pointer)
                    .child(glyph("refresh", 12.0, tone::MUTED))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.stage_apply_ops(
                            &[StageOp::SetPose {
                                actor_id: aid_reset.clone(),
                                preset_id: "stand".into(),
                            }],
                            false,
                        );
                        tx.instant();
                    }),
            ),
    );

    stack = stack.child(caption("调整姿势", 10.5, font::NORMAL, tone::MUTED));

    // 7 collapsible body-part joint groups with Jimeng horizontal scrub bars
    for (gidx, grp) in GROUPS.iter().enumerate() {
        let open = s
            .stage3d
            .ui
            .pose_groups_open
            .get(gidx)
            .copied()
            .unwrap_or(false);
        stack = stack.child(
            row()
                .key(format!("stage3d-pose-grp-{gidx}"))
                .button_role()
                .label(grp.title)
                .w(w)
                .h(20.0)
                .px(2.0)
                .gap(5.0)
                .items_center()
                .hover(c(tone::HOVER_SOFT))
                .radius(4.0)
                .cursor(Cursor::Pointer)
                .child(glyph(if open { "drop" } else { "right" }, 8.5, tone::MUTED))
                .child(caption(grp.title, font::MICRO, font::MEDIUM, tone::INK))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Some(slot) = s.stage3d.ui.pose_groups_open.get_mut(gidx) {
                        *slot = !*slot;
                    }
                    tx.instant();
                }),
        );

        if open {
            let cur = actor
                .pose
                .bone_euler_deg
                .get(&grp.bone)
                .copied()
                .unwrap_or([0.0; 3]);
            for (axis, axis_label) in grp.axes.iter().enumerate() {
                let aid_b = actor.id.clone();
                let bone = grp.bone;
                let base_deg = cur;
                let val = cur[axis];
                stack = stack.child(scrub_field(
                    format!("stage3d-bone-{gidx}-{axis}"),
                    axis_label,
                    val,
                    "°",
                    6.0,
                    -150.0,
                    150.0,
                    1,
                    w,
                    move |s, next| {
                        let mut deg = base_deg;
                        deg[axis] = next;
                        s.stage_apply_ops(
                            &[StageOp::SetBoneRotation {
                                actor_id: aid_b.clone(),
                                bone,
                                euler_deg: deg,
                            }],
                            false,
                        );
                    },
                ));
            }
        }
    }

    stack
}
