//! A shot must match the previous take at entry, not just at the endpoints of a clip.
use paida_stage3d::{
    BoneId, RenderOptions, StageOp, StageScene, Vec3, action_presets, apply_ops, describe_shot,
    evaluate_frame, render_frame, rig::preset_pose_state, summarize_scene_for_director,
};
use serde_json::{Value, json};

fn apply(scene: &mut StageScene, value: Value) {
    let ops: Vec<StageOp> = serde_json::from_value(value).unwrap();
    apply_ops(scene, &ops, false).unwrap();
}

fn office() -> StageScene {
    let mut scene = StageScene::default();
    apply(
        &mut scene,
        json!([
            {"op":"set_timeline_range", "fps":24, "start_frame":0, "end_frame":123},
            {"op":"update_actor", "id":"actor-1", "name":"来电者", "position":[-1.1,0,0],
             "rotation_deg":[0,82,0]},
            {"op":"set_pose", "actor_id":"actor-1", "preset_id":"stand"},
            {"op":"add_actor", "id":"actor-2", "name":"听者", "preset":"adult_male",
             "position":[1.1,0,0], "rotation_deg":[0,-82,0], "pose_preset":"talk"},
            {"op":"add_prop", "id":"desk", "name":"桌", "shape":"desk", "position":[0,0,0],
             "dimensions":[1.6,0.76,0.82]},
            {"op":"add_camera", "id":"medium", "name":"中景", "position":[-0.85,1.53,4.2],
             "target":[0,1.1,0], "fov_deg":34},
            {"op":"set_active_camera", "id":"medium"},
            {"op":"add_action_clip", "id":"phone", "actor_id":"actor-1", "action_id":"phone_call",
             "start_frame":0, "end_frame":119, "loops":true}
        ]),
    );
    scene
}

fn direct(scene: &mut StageScene) {
    apply(
        scene,
        json!([
            {"op":"add_action_clip", "id":"release", "actor_id":"actor-1",
             "action_id":"end_phone_call", "start_frame":16, "end_frame":61},
            {"op":"add_action_clip", "id":"response", "actor_id":"actor-2",
             "action_id":"nod", "start_frame":75, "end_frame":104}
        ]),
    );
}

fn still(scene: &StageScene, frame: u32) -> image::RgbaImage {
    render_frame(
        scene,
        &RenderOptions {
            frame,
            show_grid: false,
            show_overlays: false,
            ..Default::default()
        },
    )
    .rgba
}

#[test]
fn declared_one_shots_keep_their_defaults_and_serialize_without_schema_changes() {
    let mut scene = office();
    direct(&mut scene);
    assert!(scene.timeline.action_clips[0].loops);
    for clip in &scene.timeline.action_clips[1..] {
        let p = action_presets()
            .iter()
            .find(|p| p.id == clip.action_id)
            .unwrap();
        assert_eq!(p.default_frames, clip.end_frame - clip.start_frame);
        assert!(!p.loops);
        assert_eq!(clip.loops, p.loops);
    }
    let restored: StageScene =
        serde_json::from_value(serde_json::to_value(&scene).unwrap()).unwrap();
    assert_eq!(scene, restored);
    assert!(still(&scene, 88) == still(&restored, 88));
}

#[test]
fn release_interrupts_the_call_without_changing_its_first_frame_or_retriggering() {
    let original = office();
    let mut shot = original.clone();
    direct(&mut shot);
    let hand = |scene: &StageScene, f| {
        let frame = evaluate_frame(scene, f);
        frame.actors[0].skeleton.positions[&BoneId::RightHand]
    };
    assert!(still(&shot, 0) == still(&original, 0));
    assert!(still(&shot, 16) == still(&original, 16));
    assert!(hand(&shot, 16).y > 1.5);
    let mut previous = hand(&shot, 16);
    for f in 17..=61 {
        let current = hand(&shot, f);
        assert!(current.y <= previous.y + 0.0001, "hand rises at {f}");
        assert!(previous.distance(current) < 0.060, "wrist jumped at {f}");
        assert!(
            current.x < -0.84 || current.y > 0.81,
            "wrist inside desk at {f}"
        );
        previous = current;
    }
    let neutral = hand(&original, 123);
    assert!(neutral.y < 0.9);
    for f in 61..=123 {
        assert_eq!(hand(&shot, f), neutral, "resumed old clip at {f}");
    }
    assert!(still(&shot, 61) == still(&shot, 62));
    assert!(still(&shot, 123) == still(&original, 123));
    apply(
        &mut shot,
        json!([{"op":"remove_action_clip", "id":"release"}]),
    );
    assert_eq!(hand(&shot, 84), hand(&original, 84));
}

#[test]
fn nod_is_a_visible_single_dip_with_a_clean_return_and_no_body_drift() {
    let mut scene = office();
    direct(&mut scene);
    let initial = evaluate_frame(&scene, 74);
    let listener = &initial.actors[1];
    let crown = |skeleton: &paida_stage3d::SkeletonWorld| {
        skeleton.positions[&BoneId::Head]
            + skeleton.rotations[&BoneId::Head]
                .rotate(Vec3::new(0.0, 0.102, -0.002) * skeleton.height_scale)
    };
    let start = crown(&listener.skeleton);
    let mut previous = start;
    for f in 75..=104 {
        let actor = &evaluate_frame(&scene, f).actors[1];
        for bone in [BoneId::RightShoulder, BoneId::LeftHand, BoneId::LeftFoot] {
            assert_eq!(
                actor.skeleton.positions[&bone],
                listener.skeleton.positions[&bone]
            );
        }
        let current = crown(&actor.skeleton);
        assert!(current.distance(previous) < 0.02);
        // The crown centre sits 2 mm behind the head axis, causing a tiny
        // upward arc (< 0.03 mm) as the chin first pitches forward.
        if f <= 87 {
            assert!(current.y <= previous.y + 0.00003);
        } else {
            assert!(current.y >= previous.y - 0.00003);
        }
        if f == 87 {
            assert!(start.y - current.y > 0.015);
            assert!(start.x - current.x > 0.068);
        }
        previous = current;
    }
    let upright = still(&scene, 74);
    assert!(upright == still(&scene, 75));
    let dip = still(&scene, 87);
    let changed = (70..122)
        .flat_map(|y| (425..495).map(move |x| (x, y)))
        .filter(|&(x, y)| upright.get_pixel(x, y) != dip.get_pixel(x, y))
        .count();
    assert!(
        changed > 250,
        "no visible head movement in the rendered take"
    );
    assert!(upright == still(&scene, 104));
    assert!(upright == still(&scene, 105));
}

#[test]
fn nod_respects_a_seated_pose_and_a_directed_gaze() {
    let mut scene = office();
    scene.actors[1].pose = preset_pose_state("sit");
    scene.actors[1]
        .pose
        .bone_euler_deg
        .insert(BoneId::Head, [-7., 14., 2.]);
    direct(&mut scene);
    let seated = &scene.actors[1].pose;
    let middle = &evaluate_frame(&scene, 87).actors[1].pose;
    assert_eq!(middle.hip_offset_y, seated.hip_offset_y);
    let head = middle.bone_euler_deg[&BoneId::Head];
    assert!(head[0] > 9.);
    assert_eq!(&head[1..], &[14., 2.]);
    assert_eq!(&evaluate_frame(&scene, 104).actors[1].pose, seated);
}

#[test]
fn the_seated_callers_feet_stay_put_across_the_cut() {
    let mut scene = office();
    scene.actors[0].pose = preset_pose_state("sit");
    direct(&mut scene);
    let seated = evaluate_frame(&scene, 123);
    let feet = &seated.actors[0].skeleton.positions;
    for f in (0..=62).rev() {
        let caller = &evaluate_frame(&scene, f).actors[0];
        for bone in [BoneId::Hips, BoneId::LeftFoot, BoneId::RightFoot] {
            assert_eq!(caller.skeleton.positions[&bone], feet[&bone], "frame {f}");
        }
    }
}

#[test]
fn a_second_release_cannot_reuse_the_previous_call() {
    let mut scene = office();
    direct(&mut scene);
    apply(
        &mut scene,
        json!([
            {"op":"add_action_clip", "id":"again", "actor_id":"actor-1",
             "action_id":"end_phone_call", "start_frame":76, "end_frame":121}
        ]),
    );
    let before = evaluate_frame(&scene, 75);
    let next = evaluate_frame(&scene, 76);
    assert_eq!(before.actors[0].pose, next.actors[0].pose);
}

#[test]
fn prompts_keep_action_order_and_clip_to_the_requested_shot() {
    let mut scene = office();
    direct(&mut scene);
    scene.timeline.action_clips.swap(1, 2);
    let render = |bounds| describe_shot(&scene, &evaluate_frame(&scene, 0), None, bounds).prompt;
    let prompt = render(Some([0, 123]));
    assert!(prompt.contains("124 帧，24 帧/秒，5.17 秒"));
    let release = prompt.find("放下电话").unwrap();
    let response = prompt.find("点头").unwrap();
    assert!(release < response);
    assert!(prompt.contains("16–61") && prompt.contains("75–104"));
    let first = render(Some([0, 12]));
    assert!(first.contains("接打电话"));
    assert!(!first.contains("放下电话") && !first.contains("点头"));
    let last = render(Some([91, 123]));
    assert!(last.contains("91–104") && !last.contains("放下电话"));
    assert!(!render(None).contains("点头"));
    let director = summarize_scene_for_director(&scene);
    assert!(director.contains("放下电话") && director.contains("点头"));
}

#[test]
fn invalid_requests_never_replace_a_working_clip_with_an_idle_animation() {
    for (actor, action, reason) in [
        ("missing", "nod", "角色"),
        ("actor-1", "nod_typo", "动作"),
        ("actor-2", "nod", "GLB"),
    ] {
        let mut scene = office();
        scene.actors[1].model_asset = Some("models/rigid.glb".into());
        let before = scene.clone();
        let ops: Vec<StageOp> = serde_json::from_value(json!([
            {"op":"remove_action_clip", "id":"phone"},
            {"op":"add_action_clip", "id":"phone", "actor_id":actor,
             "action_id":action, "start_frame":16, "end_frame":61}
        ]))
        .unwrap();
        let error = apply_ops(&mut scene, &ops, false).unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert_eq!(scene, before);
    }
}

#[test]
fn explicit_cuts_match_the_original_at_entry_and_respect_the_export_rate() {
    let mut shot = office();
    let original = still(&shot, 0);
    shot.timeline.action_clips[0].end_frame = 16;
    let before = still(&shot, 16);
    direct(&mut shot);
    assert!(still(&shot, 0) == original);
    assert!(still(&shot, 16) == before);
    assert!(still(&shot, 61) == still(&shot, 123));
    let summary = paida_stage3d::prompt_gen::describe_shot_at_fps(
        &shot,
        &evaluate_frame(&shot, 0),
        None,
        Some([0, 123]),
        30,
    );
    assert!(summary.prompt.contains("124 帧，30 帧/秒，4.13 秒"));
    assert!(summary.prompt.contains("第 0–16 帧，来电者接打电话"));
    assert!(summary.prompt.contains("第 75–104 帧，听者点头回应"));
    shot.actors[1].visible = false;
    let hidden = summarize_scene_for_director(&shot);
    assert!(!hidden.contains("点头"));
}

#[test]
fn changing_the_rate_never_wraps_the_last_frame_back_to_the_ear() {
    let mut shot = office();
    direct(&mut shot);
    for speed in [0.1, 0.8, 1.0, 2.5, 4.0] {
        for loops in [true, false] {
            for clip in &mut shot.timeline.action_clips[1..] {
                clip.speed = speed;
                clip.loops = loops;
            }
            let end = evaluate_frame(&shot, 61);
            assert_eq!(end.actors[0].pose, shot.actors[0].pose);
            let response = evaluate_frame(&shot, 104);
            assert_eq!(response.actors[1].pose, shot.actors[1].pose);
        }
    }
}

#[test]
fn a_new_call_can_start_after_a_release_and_standalone_gestures_ease_in() {
    let mut scene = office();
    direct(&mut scene);
    apply(
        &mut scene,
        json!([
            {"op":"add_action_clip", "id":"another", "actor_id":"actor-1",
             "action_id":"phone_call", "start_frame":83, "end_frame":123}
        ]),
    );
    assert_eq!(
        evaluate_frame(&scene, 91).actors[0].pose.preset_id,
        "phone_call"
    );
    assert_eq!(
        evaluate_frame(&scene, 70).actors[0].pose,
        scene.actors[0].pose
    );
    scene
        .timeline
        .action_clips
        .retain(|c| c.action_id != "phone_call");
    assert_eq!(
        evaluate_frame(&scene, 16).actors[0].pose,
        scene.actors[0].pose
    );
    assert!(evaluate_frame(&scene, 32).actors[0].skeleton.positions[&BoneId::RightHand].y > 1.5);
    assert_eq!(
        evaluate_frame(&scene, 61).actors[0].pose,
        scene.actors[0].pose
    );
}
