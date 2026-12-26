use paida_stage3d::{
    ActorPreset, AnimChannel, BoneId, GeometrySource, Interpolation, PropShape, RenderOptions,
    StageOp, StageScene, Vec3, apply_ops, build_plan2d, compute_skeleton_world, describe_shot,
    evaluate_frame, glb, mesh, render_depth, render_frame, solve_limb_ik,
};

#[test]
fn calibration_measured_protection_preserves_geometry_while_swapping_material_ref() {
    let mut scene = StageScene::default();
    let report = apply_ops(
        &mut scene,
        &[
            StageOp::SetCalibrationRoom {
                width_m: 6.4,
                depth_m: 5.2,
                height_m: 3.0,
                source: GeometrySource::Measured,
            },
            StageOp::AddProp {
                id: Some("desk-main".into()),
                name: "林岚办公桌".into(),
                shape: PropShape::Desk,
                dimensions: Some([1.6, 0.75, 0.8]),
                position: [0.0, 0.0, -0.5],
                rotation_deg: [0.0, 0.0, 0.0],
                source: GeometrySource::Measured,
                model_asset: None,
                material_node: Some(10),
                material_label: Some("浅胡桃木纹".into()),
            },
            StageOp::SetMeasurement {
                id: Some("aisle-1".into()),
                label: "通道净宽".into(),
                from: [-1.4, 0.0, -0.5],
                to: [-0.2, 0.0, -0.5],
                distance_m: 1.2,
                source: GeometrySource::Measured,
            },
        ],
        false,
    )
    .expect("measured setup");
    assert_eq!(report.applied, 3);

    // An AI/inferred re-pass attempts to move the measured desk & swap its wood grain.
    let rep2 = apply_ops(
        &mut scene,
        &[
            StageOp::SetCalibrationRoom {
                width_m: 9.0,
                depth_m: 9.0,
                height_m: 4.0,
                source: GeometrySource::Inferred,
            },
            StageOp::UpdateProp {
                id: "desk-main".into(),
                name: None,
                position: Some([2.5, 0.0, 2.5]),
                rotation_deg: None,
                scale: None,
                dimensions: Some([2.2, 0.9, 1.0]),
                source: Some(GeometrySource::Inferred),
                material_node: Some(11),
                material_label: Some("深橡木纹".into()),
                color_index: None,
                visible: None,
                locked: None,
            },
        ],
        false,
    )
    .expect("protected apply");
    assert!(
        rep2.skipped_measured
            .contains(&"calibration.room".to_owned())
    );
    assert!(rep2.skipped_measured.contains(&"desk-main".to_owned()));
    let desk = scene.props.iter().find(|p| p.id == "desk-main").unwrap();
    assert_eq!(desk.transform.position, [0.0, 0.0, -0.5]);
    assert_eq!(desk.dimensions, [1.6, 0.75, 0.8]);
    assert_eq!(desk.material_node, Some(11));
    assert_eq!(desk.material_label.as_deref(), Some("深橡木纹"));
    assert_eq!(scene.calibration.room.as_ref().unwrap().width_m, 6.4);
}

#[test]
fn timeline_trajectory_shot_cuts_and_ik_evaluate_deterministically() {
    let mut scene = StageScene::default();
    apply_ops(
        &mut scene,
        &[
            StageOp::AddActor {
                id: Some("xuchuan".into()),
                name: "许川".into(),
                preset: ActorPreset::AdultMale,
                position: [-2.0, 0.0, -2.0],
                rotation_deg: [0.0, 0.0, 0.0],
                color_index: Some(1),
                character_node: Some(2),
                outfit_label: Some("深蓝衬衫".into()),
                pose_preset: Some("walk".into()),
            },
            StageOp::AddTrajectory {
                id: Some("walk-around-desk".into()),
                name: "绕桌走位".into(),
                points: vec![[-2.0, 0.0, -2.0], [-1.2, 0.0, 0.6], [0.2, 0.0, 0.8]],
                closed: false,
                target_entity: Some("xuchuan".into()),
                start_frame: Some(0),
                end_frame: Some(120),
                auto_orient: Some(true),
                walk_cycle: Some(true),
            },
            StageOp::AddCamera {
                id: Some("cam-ots".into()),
                name: "反打机位".into(),
                position: [1.5, 1.45, -1.6],
                target: [0.0, 1.2, 0.5],
                look_at_actor: Some("xuchuan".into()),
                fov_deg: Some(40.0),
                aspect: None,
                preset_id: Some("ots_right".into()),
            },
            StageOp::SetKeyframe {
                entity_id: "cam-1".into(),
                channel: AnimChannel::CameraFov,
                frame: 0,
                value: [50.0, 0.0, 0.0],
                interp: Interpolation::Bezier,
            },
            StageOp::SetKeyframe {
                entity_id: "cam-1".into(),
                channel: AnimChannel::CameraFov,
                frame: 60,
                value: [36.0, 0.0, 0.0],
                interp: Interpolation::Bezier,
            },
            StageOp::SetShotCut {
                start_frame: 0,
                end_frame: 60,
                camera_id: "cam-1".into(),
            },
            StageOp::SetShotCut {
                start_frame: 61,
                end_frame: 150,
                camera_id: "cam-ots".into(),
            },
        ],
        false,
    )
    .expect("setup animation");

    let e0 = evaluate_frame(&scene, 0);
    let e30 = evaluate_frame(&scene, 30);
    let e90 = evaluate_frame(&scene, 90);
    assert_eq!(e30.active_camera_id.as_deref(), Some("cam-1"));
    assert_eq!(e90.active_camera_id.as_deref(), Some("cam-ots"));
    let fov30 = e30.camera(Some("cam-1")).unwrap().fov_deg;
    assert!((fov30 - 43.0).abs() < 0.2, "bezier midpoint fov={fov30}");
    let xu0 = e0.actors.iter().find(|a| a.entity.id == "xuchuan").unwrap();
    let xu90 = e90
        .actors
        .iter()
        .find(|a| a.entity.id == "xuchuan")
        .unwrap();
    assert!(xu90.transform.position[2] > xu0.transform.position[2] + 1.5);

    // 2-bone IK reaches forward target for right hand
    let mut actor = scene.actors[0].clone();
    let before = compute_skeleton_world(actor.transform, actor.preset.height_m(), &actor.pose);
    let target = before.positions[&BoneId::RightUpperArm] + Vec3::new(0.0, -0.1, 0.42);
    assert!(solve_limb_ik(
        actor.transform,
        actor.preset.height_m(),
        &mut actor.pose,
        BoneId::RightHand,
        target
    ));
    let after = compute_skeleton_world(actor.transform, actor.preset.height_m(), &actor.pose);
    assert!(after.positions[&BoneId::RightHand].distance(target) < 0.25);

    let summary = describe_shot(&scene, &e90, None, Some([0, 120]));
    assert!(summary.prompt.contains("反打机位"));
    assert!(summary.prompt.contains("分镜切镜"));
}

#[test]
fn glb_roundtrip_and_security_rejection() {
    let cube = mesh::build_prop_mesh(PropShape::Desk, [1.5, 0.75, 0.8], [0.6, 0.5, 0.4, 1.0]);
    let bytes = glb::encode_minimal_glb(&cube);
    let loaded = glb::load_glb_bytes(&bytes).expect("valid glb");
    assert_eq!(loaded.triangles as usize, cube.indices.len() / 3);
    assert!((loaded.bounds_max[1] - 0.75).abs() < 1e-3);

    // Reject external URI in GLB JSON
    let mut bad_json = serde_json::json!({
        "asset": {"version": "2.0"},
        "buffers": [{"uri": "../../etc/passwd", "byteLength": 16}]
    })
    .to_string()
    .into_bytes();
    while !bad_json.len().is_multiple_of(4) {
        bad_json.push(b' ');
    }
    let total = (12 + 8 + bad_json.len()) as u32;
    let mut bad = Vec::new();
    bad.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
    bad.extend_from_slice(&2u32.to_le_bytes());
    bad.extend_from_slice(&total.to_le_bytes());
    bad.extend_from_slice(&(bad_json.len() as u32).to_le_bytes());
    bad.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    bad.extend_from_slice(&bad_json);
    assert!(glb::load_glb_bytes(&bad).is_err());
}

#[test]
fn cpu_rasterizer_produces_visible_geometry_pick_ids_and_depth_map() {
    let scene = StageScene::default();
    let out = render_frame(
        &scene,
        &RenderOptions {
            width: 320,
            height: 180,
            frame: 0,
            use_director_view: false,
            show_cameras: false,
            ..Default::default()
        },
    );
    let hits = out.pick_ids.iter().filter(|&&id| id > 0).count();
    assert!(
        hits > 500,
        "actor mannequin should occupy visible pixels, got {hits}"
    );
    let depth = render_depth(&out);
    let non_zero_depth = depth.pixels().filter(|p| p.0[0] > 0).count();
    assert_eq!(non_zero_depth, hits);

    let plan = build_plan2d(&scene, 0);
    let [sx, sy] = plan.world_to_screen(1.2, -0.8, 400.0, 400.0);
    let [wx, wz] = plan.screen_to_world(sx, sy, 400.0, 400.0);
    assert!((wx - 1.2).abs() < 1e-3 && (wz + 0.8).abs() < 1e-3);
}

#[test]
fn stage3d_parallel_raster_and_rig_perf_smoke() {
    use std::time::Instant;
    let mut scene = StageScene::default();
    let _ = apply_ops(
        &mut scene,
        &[
            StageOp::AddActor {
                id: Some("a2".into()),
                name: "角色 B".into(),
                preset: ActorPreset::AdultMale,
                position: [1.1, 0.0, 0.2],
                rotation_deg: [0.0, -70.0, 0.0],
                color_index: Some(1),
                character_node: None,
                outfit_label: None,
                pose_preset: Some("stand".into()),
            },
            StageOp::AddProp {
                id: Some("desk".into()),
                name: "长桌".into(),
                shape: PropShape::Desk,
                dimensions: Some([1.8, 0.76, 0.85]),
                position: [0.0, 0.0, 0.0],
                rotation_deg: [0.0, 0.0, 0.0],
                source: GeometrySource::Manual,
                model_asset: None,
                material_node: None,
                material_label: None,
            },
        ],
        false,
    );

    let t0 = Instant::now();
    for f in 0..120u32 {
        let _ = evaluate_frame(&scene, f % 90);
    }
    let eval_ms = t0.elapsed().as_secs_f64() * 1000.0 / 120.0;

    let eval = evaluate_frame(&scene, 0);
    let t1 = Instant::now();
    let empty_models = std::collections::HashMap::new();
    for _ in 0..40 {
        let _ = paida_stage3d::build_render_scene(&scene, &eval, &empty_models, Some("a2"), true);
    }
    let mesh_ms = t1.elapsed().as_secs_f64() * 1000.0 / 40.0;

    let hd_opts = RenderOptions {
        width: 1280,
        height: 720,
        frame: 0,
        camera_id: None,
        use_director_view: true,
        selected_id: Some("a2".into()),
        show_grid: true,
        show_overlays: true,
        show_cameras: true,
        low_lod: false,
    };
    let t2 = Instant::now();
    let out = render_frame(&scene, &hd_opts);
    let hd_ms = t2.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(out.rgba.dimensions(), (1280, 720));
    assert!(out.pick_ids.iter().any(|&id| id > 0));

    let mut scratch = paida_stage3d::CpuRasterScratch::default();
    let _ = paida_stage3d::render_frame_into(
        &scene,
        &hd_opts,
        &empty_models,
        None,
        &mut scratch,
        true,
        false,
    );
    let t3 = Instant::now();
    for _ in 0..10 {
        let _ = paida_stage3d::render_frame_into(
            &scene,
            &hd_opts,
            &empty_models,
            None,
            &mut scratch,
            true,
            false,
        );
    }
    let hd_reuse_ms = t3.elapsed().as_secs_f64() * 1000.0 / 10.0;
    eprintln!(
        "stage3d_perf: evaluate_frame={eval_ms:.3}ms build_render_scene={mesh_ms:.3}ms hd720p_cold={hd_ms:.2}ms hd720p_reuse_bgra={hd_reuse_ms:.2}ms"
    );
}
