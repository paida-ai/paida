//! Compare actual CPU captures with the desktop's two-sided triangle contract.
use paida_stage3d::{
    LoadedGlb, PropEntity, PropShape, RenderOptions, RenderOutput, StageScene, Vec3,
    load_glb_bytes, render_depth, render_frame, render_frame_with_assets,
};
use std::{collections::HashMap, path::PathBuf};

const PANEL: &str = "models/panel.glb";

/// Non-indexed GLB with POSITION only. The importer derives +Z normals from CCW winding.
fn panel_glb() -> LoadedGlb {
    let positions = [-1.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let mut json = serde_json::to_vec(&serde_json::json!({
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": 36}],
        "bufferViews": [{"buffer": 0, "byteLength": 36}],
        "accessors": [{
            "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
            "min": [-1, 0, 0], "max": [1, 1, 0]
        }],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
        "nodes": [{"mesh": 0}], "scenes": [{"nodes": [0]}], "scene": 0
    }))
    .unwrap();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut data = b"glTF".to_vec();
    data.extend(2_u32.to_le_bytes());
    data.extend((28 + json.len() as u32 + 36).to_le_bytes());
    data.extend((json.len() as u32).to_le_bytes());
    data.extend(b"JSON");
    data.extend(json);
    data.extend(36_u32.to_le_bytes());
    data.extend(b"BIN\0");
    data.extend(positions.into_iter().flat_map(f32::to_le_bytes));
    load_glb_bytes(&data).unwrap()
}

fn panel() -> PropEntity {
    PropEntity {
        id: "panel".into(),
        shape: PropShape::GlbModel,
        dimensions: [2.0, 1.0, 0.1],
        model_asset: Some(PANEL.into()),
        ..Default::default()
    }
}

fn cube() -> PropEntity {
    PropEntity {
        id: "cube".into(),
        shape: PropShape::Box,
        dimensions: [1.0, 1.0, 1.0],
        ..Default::default()
    }
}

fn setup(props: Vec<PropEntity>) -> (StageScene, RenderOptions) {
    let mut scene = StageScene::default();
    scene.actors.clear();
    scene.props = props;
    scene.cameras[0].position = [0.0, 0.5, 4.0];
    scene.cameras[0].target = [0.0, 0.5, 0.0];
    scene.cameras[0].look_at_actor = None;
    scene.cameras[0].fov_deg = 45.0;
    scene.environment.ground_visible = false;
    scene.environment.shadows_enabled = false;
    scene.environment.key_light.yaw_deg = 0.0;
    scene.environment.key_light.pitch_deg = 0.0;
    scene.environment.fill_light.enabled = false;
    let opts = RenderOptions {
        width: 128,
        height: 128,
        camera_id: Some(scene.cameras[0].id.clone()),
        show_grid: false,
        show_overlays: false,
        ..Default::default()
    };
    (scene, opts)
}

fn check_center(output: &RenderOutput, expected: &str, z: f32) -> u8 {
    let (w, h) = output.rgba.dimensions();
    let (x, y) = (w / 2, h / 2);
    let index = (y * w + x) as usize;
    let pick = output.pick_ids[index] as usize;
    assert_eq!(output.id_to_entity[pick], expected);
    let vp = output.proj.mul_mat4(output.view);
    let projected = vp
        .project_point(Vec3::new(0.0, 0.5, z), w as f32, h as f32)
        .unwrap();
    let actual = output.depth[index];
    assert!(
        (actual - projected[2]).abs() < 1e-5,
        "z={z}, depth={actual}, expected {}",
        projected[2]
    );
    assert!(render_depth(output).get_pixel(x, y)[0] > 0);
    output.rgba.get_pixel(x, y)[0]
}

#[test]
fn ccw_glb_visible_from_both_sides_with_original_normals() {
    let glb = panel_glb();
    assert!(
        glb.mesh
            .vertices
            .iter()
            .all(|v| v.normal == [0.0, 0.0, 1.0])
    );
    let models = HashMap::from([(PathBuf::from(PANEL), glb)]);
    let (mut scene, opts) = setup(vec![panel()]);
    let front = render_frame_with_assets(&scene, &opts, &models, None);
    scene.props[0].transform.rotation_deg[1] = 180.0;
    let back = render_frame_with_assets(&scene, &opts, &models, None);
    let back_red = check_center(&back, "panel", 0.0);
    let front_red = check_center(&front, "panel", 0.0);
    assert!(
        front_red > back_red + 40,
        "front={front_red}, back={back_red}"
    );
}

#[test]
fn solid_box_nearest_face_provides_depth_and_lighting_from_either_side() {
    let (mut scene, opts) = setup(vec![cube()]);
    let front_red = check_center(&render_frame(&scene, &opts), "cube", 0.5);
    scene.cameras[0].position[2] = -4.0;
    let back_red = check_center(&render_frame(&scene, &opts), "cube", -0.5);
    assert!(
        front_red > back_red + 40,
        "front={front_red}, back={back_red}"
    );
}

#[test]
fn solid_box_occludes_embedded_glb_independent_of_submission_order() {
    let models = HashMap::from([(PathBuf::from(PANEL), panel_glb())]);
    let (mut scene, mut opts) = setup(vec![panel(), cube()]);
    opts.width = 320;
    opts.height = 180;
    scene.props[0].transform.rotation_deg[1] = 180.0;
    for _ in 0..2 {
        let output = render_frame_with_assets(&scene, &opts, &models, None);
        check_center(&output, "cube", 0.5);
        scene.props.reverse();
    }
}

#[test]
fn curved_and_faceted_solids_show_their_outward_lighting() {
    for shape in [PropShape::Sphere, PropShape::Cylinder, PropShape::Pyramid] {
        let (mut scene, opts) = setup(vec![PropEntity { shape, ..cube() }]);
        let front = render_frame(&scene, &opts);
        scene.cameras[0].position[2] = -4.0;
        let back = render_frame(&scene, &opts);
        let front_red = front.rgba.get_pixel(64, 64)[0];
        let back_red = back.rgba.get_pixel(64, 64)[0];
        assert!(
            front_red > back_red + 40,
            "{shape:?}: front={front_red}, back={back_red}"
        );
        for image in [front, back] {
            let center = 64 * 128 + 64;
            assert_ne!(image.pick_ids[center], 0, "{shape:?}");
            let vp = image.proj.mul_mat4(image.view);
            let middle = vp
                .project_point(Vec3::new(0.0, 0.5, 0.0), 128.0, 128.0)
                .unwrap();
            assert!(image.depth[center] < middle[2], "{shape:?}");
        }
    }
}

#[test]
fn reversing_winding_keeps_textured_vertex_attributes_in_place() {
    let mut glb = panel_glb();
    glb.mesh.vertices[1].uv = [1.0, 0.0];
    glb.mesh.vertices[2].uv = [0.0, 1.0];
    glb.mesh.vertices[1].color[1] = 0.25;
    glb.mesh.vertices[2].normal = [0.0, 1.0, 0.0];
    glb.mesh.texture_rgba = Some((2, 1, vec![255, 64, 0, 255, 0, 64, 255, 255]));
    let mut models = HashMap::from([(PathBuf::from(PANEL), glb)]);
    let (scene, opts) = setup(vec![panel()]);
    let front = render_frame_with_assets(&scene, &opts, &models, None);
    check_center(&front, "panel", 0.0);
    models.values_mut().next().unwrap().mesh.indices.swap(1, 2);
    let reversed = render_frame_with_assets(&scene, &opts, &models, None);
    assert_eq!(front.rgba, reversed.rgba);
    assert_eq!(front.depth, reversed.depth);
    assert_eq!(front.pick_ids, reversed.pick_ids);
}

#[test]
fn reusable_bgra_preview_matches_capture_outside_and_inside_a_solid() {
    let (mut scene, opts) = setup(vec![cube()]);
    let mut scratch = paida_stage3d::CpuRasterScratch::default();
    for (camera_z, surface_z) in [(4.0, 0.5), (0.25, -0.5), (4.0, 0.5)] {
        scene.cameras[0].position[2] = camera_z;
        let output = render_frame(&scene, &opts);
        check_center(&output, "cube", surface_z);
        paida_stage3d::render_frame_into(
            &scene,
            &opts,
            &HashMap::new(),
            None,
            &mut scratch,
            true,
            false,
        );
        assert!(scratch.pick_ids.is_empty());
        assert_eq!(scratch.depth, output.depth);
        for (bgra, rgba) in scratch.color.chunks_exact(4).zip(output.rgba.pixels()) {
            assert_eq!(bgra, [rgba[2], rgba[1], rgba[0], rgba[3]]);
        }
    }
}
