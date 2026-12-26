use super::CpuRasterScratch;
use crate::{PropEntity, PropShape, RenderOptions, StageScene, render_frame_into};
use std::collections::HashMap;

fn office() -> StageScene {
    let mut scene = StageScene::default();
    let camera = &mut scene.cameras[0];
    camera.position = [-0.85, 1.53, 4.2];
    camera.target = [0., 1.1, 0.];
    camera.look_at_actor = None;
    camera.fov_deg = 34.;
    for (id, shape, position) in [
        ("window", PropShape::Window, [0.0, 1.45, -1.8]),
        ("table", PropShape::Desk, [0.1, 0., 0.12]),
    ] {
        scene.props.push(PropEntity {
            id: id.into(),
            shape,
            dimensions: shape.default_dimensions(),
            transform: crate::Transform3D {
                position,
                ..Default::default()
            },
            ..Default::default()
        });
    }
    scene
}

fn compare(scene: &StageScene, w: u32, h: u32, bgra: bool, pick: bool) {
    let opts = RenderOptions {
        width: w,
        height: h,
        camera_id: scene.active_camera_id.clone(),
        show_overlays: false,
        show_grid: false,
        ..Default::default()
    };
    let mut scratch = CpuRasterScratch::default();
    let mut render = |workers| {
        scratch.worker_limit = Some(workers);
        render_frame_into(
            scene,
            &opts,
            &HashMap::new(),
            None,
            &mut scratch,
            bgra,
            pick,
        );
        (
            scratch.color.clone(),
            scratch
                .depth
                .iter()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>(),
            scratch.pick_ids.clone(),
        )
    };
    let (expected, depth, ids) = render(8);
    assert!(depth.iter().any(|v| *v != 1.0_f32.to_bits()));
    assert_eq!(ids.iter().any(|&id| id != 0), pick);
    for workers in [1, 2, 3, 4, 5, 6, 7, 8] {
        let (actual, z, picked) = render(workers);
        let delta = expected.iter().zip(&actual).filter(|(a, b)| a != b).count();
        assert_eq!(
            delta, 0,
            "{w} × {h}, {workers} workers: changed color channels"
        );
        assert!(depth == z, "{w} × {h}, {workers} workers: depth changed");
        assert!(
            ids == picked,
            "{w} × {h}, {workers} workers: pick map changed"
        );
    }
}

#[test]
fn shot_pixels_depth_and_pick_ids_do_not_depend_on_worker_count() {
    let scene = office();
    compare(&scene, 640, 360, false, true);
    compare(&scene, 768, 448, false, true);
    compare(&scene, 641, 357, true, true);
}

#[test]
fn thumbnails_and_short_final_bands_ignore_worker_count() {
    let scene = office();
    compare(&scene, 169, 97, true, false);
    compare(&scene, 300, 160, false, false);
    compare(&scene, 1900, 33, true, true);
}
