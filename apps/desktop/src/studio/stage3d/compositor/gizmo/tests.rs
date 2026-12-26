use super::*;
use crate::studio::stage3d::{
    compositor::cpu_size,
    pick::{GizmoAxis, pick_handle, resolve_camera},
};
use paida_core::stage3d::{RenderOptions, StageScene, Vec3, render_frame_into};
use paida_feature_stage3d::{ActorInspectorTab, GizmoTool, STAGE_PIP_SLOT};

fn fixture(width: u32, height: u32) -> (StageWorkspace, CpuSlotCache, RenderFrameMeta) {
    let mut scene = StageScene::default();
    scene.actors[0].transform.position = [-0.65, 0.0, 0.0];
    let mut state = StageWorkspace::default();
    state.ui.open(1, scene.active_camera_id.clone());
    state.ui.select_entity(Some(scene.actors[0].id.clone()));
    let mut slot = CpuSlotCache::default();
    let frame = render_frame_into(
        &scene,
        &RenderOptions {
            width,
            height,
            use_director_view: true,
            ..Default::default()
        },
        &Default::default(),
        None,
        &mut slot.scratch,
        true,
        false,
    );
    state.scene = Some(scene);
    (state, slot, frame)
}

#[test]
fn capped_software_view_preserves_projection_and_clickable_handle_tips() {
    for (width, height, scale) in [(930., 844., 2.), (2560., 420., 2.), (560., 1200., 1.)] {
        let (w, h) = cpu_size(width, height, scale);
        assert!(w <= 1280 && h <= 960);
        let (mut state, mut slot, frame) = fixture(w, h);
        let eval = state.eval_frame().unwrap();
        let cam = resolve_camera(
            state.scene.as_ref().unwrap(),
            &eval,
            state.ui.view_mode,
            None,
            width / height,
        );
        let origin = eval.actors[0].transform.pos();
        let length = cam.gizmo_length(origin);
        let original = slot.scratch.color.clone();
        for tool in [GizmoTool::Move, GizmoTool::Scale] {
            state.ui.tool = tool;
            slot.scratch.color.copy_from_slice(&original);
            draw(&mut slot, STAGE_MAIN_SLOT, &state, &frame);
            for (axis, direction, channel) in [
                (GizmoAxis::X, Vec3::X, 2),
                (GizmoAxis::Y, Vec3::Y, 1),
                (GizmoAxis::Z, Vec3::Z, 0),
            ] {
                let tip = origin + direction * length;
                let [x, y, _] = cam.project(tip, width, height).unwrap();
                let hit = pick_handle(&eval, cam, &state.ui, width, height, x, y);
                assert_eq!(hit, Some(axis));
                let px = (x / width * w as f32).round() as i32;
                let py = (y / height * h as f32).round() as i32;
                let found = (-4..=4).any(|dy| {
                    (-4..=4).any(|dx| {
                        let offset = ((py + dy) * w as i32 + px + dx) as usize * 4;
                        let pixel = &slot.scratch.color[offset..offset + 4];
                        pixel[channel] > 175
                            && pixel[(channel + 1) % 3] < 150
                            && pixel[(channel + 2) % 3] < 150
                            && pixel != &original[offset..offset + 4]
                    })
                });
                assert!(found, "{tool:?} {axis:?} at {width}x{height}");
            }
        }
    }
}

#[test]
fn rotation_ring_is_visible_and_clickable_only_in_the_director_view() {
    let (mut state, mut slot, frame) = fixture(640, 360);
    let before = slot.scratch.color.clone();
    state.ui.tool = GizmoTool::Rotate;
    draw(&mut slot, STAGE_PIP_SLOT, &state, &frame);
    state.ui.view_mode = ViewMode::Camera;
    draw(&mut slot, STAGE_MAIN_SLOT, &state, &frame);
    state.ui.view_mode = ViewMode::Director3D;
    state.ui.actor_tab = ActorInspectorTab::Pose;
    draw(&mut slot, STAGE_MAIN_SLOT, &state, &frame);
    assert!(slot.scratch.color == before);

    state.ui.actor_tab = ActorInspectorTab::Object;
    draw(&mut slot, STAGE_MAIN_SLOT, &state, &frame);
    let eval = state.eval_frame().unwrap();
    let cam = resolve_camera(
        state.scene.as_ref().unwrap(),
        &eval,
        state.ui.view_mode,
        None,
        640. / 360.,
    );
    let ring = &slot.gizmo.lines[slot.gizmo.lines.len() - 7..];
    let [x, y] = cam.gizmo_vertex(ring, 640., 360.).unwrap();
    let hit = |state: &StageWorkspace| pick_handle(&eval, cam, &state.ui, 640., 360., x, y);
    assert_eq!(hit(&state), Some(GizmoAxis::Y));
    state.ui.view_mode = ViewMode::Camera;
    assert_eq!(hit(&state), None);
    let changed = slot
        .scratch
        .color
        .chunks_exact(4)
        .zip(before.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > 200);
    assert!(slot.scratch.pick_ids.is_empty());
}

#[test]
fn clipped_lines_and_both_triangle_windings_stay_inside_the_bgra_target() {
    let mut bytes = [0_u8; 4 * 8 * 6];
    let mut target = Target {
        pixels: &mut bytes,
        width: 8,
        height: 6,
    };
    let fill = [12, 34, 56, 255];
    let mut tri = [[-1e8, -1e8], [1e8, -1e8], [0., 1e8]];
    for _ in 0..2 {
        target.triangle(tri, fill);
        assert!(target.pixels.chunks_exact(4).all(|p| p == fill));
        target.line([-1e8, 2.5], [1e8, 2.5], [212, 34, 56, 128]);
        assert_eq!(target.pixels[2 * 8 * 4], 112);
        target.line([4., -1e8], [4., 1e8], [33, 22, 11, 255]);
        assert_eq!(target.pixels[(5 * 8 + 4) * 4], 33);
        tri.swap(0, 1);
    }
}
