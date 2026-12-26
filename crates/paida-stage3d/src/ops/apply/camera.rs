use super::*;

pub(super) fn apply_camera_preset(
    s: &mut StageScene,
    camera_id: Option<String>,
    preset_id: &str,
    focus_actor: Option<String>,
    report: &mut ApplyReport,
) -> Result<(), String> {
    let preset = presets::cameras()
        .iter()
        .find(|p| p.id == preset_id)
        .ok_or_else(|| format!("未知机位预设 {preset_id}"))?;
    let anchor = focus_actor
        .as_deref()
        .and_then(|aid| s.actors.iter().find(|a| a.id == aid))
        .map(|a| a.transform.position)
        .unwrap_or([0.0, 0.0, 0.0]);
    let cid = match camera_id {
        Some(id) => id,
        None => {
            let cid = next_id("cam", s.cameras.iter().map(|c| c.id.clone()));
            s.cameras.push(CameraEntity {
                id: cid.clone(),
                name: preset.name.into(),
                ..Default::default()
            });
            report.created_ids.push(cid.clone());
            cid
        }
    };
    let cam = s
        .cameras
        .iter_mut()
        .find(|c| c.id == cid)
        .ok_or_else(|| format!("找不到机位 {cid}"))?;
    cam.position = [
        anchor[0] + preset.position[0],
        anchor[1] + preset.position[1],
        anchor[2] + preset.position[2],
    ];
    cam.target = [
        anchor[0] + preset.target[0],
        anchor[1] + preset.target[1],
        anchor[2] + preset.target[2],
    ];
    cam.fov_deg = preset.fov_deg;
    cam.preset_id = Some(preset.id.into());
    cam.look_at_actor = focus_actor;
    s.active_camera_id = Some(cid.clone());
    if preset.dynamic {
        let start = s.timeline.start_frame;
        let end = s.timeline.end_frame.max(start + 60);
        let p0 = cam.position;
        let t0 = cam.target;
        let is_fixed_cam = matches!(
            preset.id,
            "motion_pan_left" | "motion_pan_right" | "motion_tilt_up" | "motion_tilt_down"
        );
        if is_fixed_cam {
            let t1 = match preset.id {
                "motion_pan_left" => [anchor[0] - 1.4, t0[1], anchor[2]],
                "motion_pan_right" => [anchor[0] + 1.4, t0[1], anchor[2]],
                "motion_tilt_up" => [anchor[0], anchor[1] + 2.05, anchor[2]],
                _ => [anchor[0], anchor[1] + 0.45, anchor[2]],
            };
            s.timeline.tracks.retain(|tr| {
                !(tr.entity_id == cid && tr.channel == crate::timeline::AnimChannel::CameraTarget)
            });
            s.timeline.tracks.push(AnimTrack {
                entity_id: cid,
                channel: crate::timeline::AnimChannel::CameraTarget,
                keyframes: vec![
                    Keyframe {
                        frame: start,
                        value: t0,
                        interp: crate::timeline::Interpolation::Bezier,
                    },
                    Keyframe {
                        frame: end,
                        value: t1,
                        interp: crate::timeline::Interpolation::Bezier,
                    },
                ],
            });
        } else {
            let (pts, closed) = match preset.id {
                "motion_orbit_360" => {
                    let r = (p0[0] - anchor[0]).hypot(p0[2] - anchor[2]).max(2.5);
                    let pts = (0..12)
                        .map(|i| {
                            let a = std::f32::consts::TAU * (i as f32 / 12.0);
                            [anchor[0] + r * a.cos(), p0[1], anchor[2] + r * a.sin()]
                        })
                        .collect();
                    (pts, true)
                }
                "motion_orbit_180" => {
                    let r = (p0[0] - anchor[0]).hypot(p0[2] - anchor[2]).max(2.5);
                    let pts = (0..=6)
                        .map(|i| {
                            let a = std::f32::consts::PI * (i as f32 / 6.0);
                            [anchor[0] + r * a.cos(), p0[1], anchor[2] + r * a.sin()]
                        })
                        .collect();
                    (pts, false)
                }
                "motion_spiral_up" => {
                    let pts = (0..=8)
                        .map(|i| {
                            let f = i as f32 / 8.0;
                            let a = std::f32::consts::TAU * 0.75 * f;
                            let r = 4.2 - 1.6 * f;
                            [
                                anchor[0] + r * a.cos(),
                                p0[1] + 2.2 * f,
                                anchor[2] + r * a.sin(),
                            ]
                        })
                        .collect();
                    (pts, false)
                }
                "motion_push_in" | "motion_dolly_zoom" => {
                    (vec![p0, [anchor[0], p0[1], anchor[2] + 1.8]], false)
                }
                "motion_pull_out" => (vec![p0, [anchor[0], p0[1] + 0.3, anchor[2] + 5.6]], false),
                "motion_truck_right" => (vec![p0, [anchor[0] + 2.2, p0[1], p0[2]]], false),
                "motion_crane_down" => (
                    vec![p0, [p0[0], (p0[1] - 2.1).max(0.5), p0[2] - 0.6]],
                    false,
                ),
                "motion_dutch_roll" => {
                    cam.roll_deg = 16.0;
                    (vec![p0, [p0[0] - 1.2, p0[1] + 0.25, p0[2] - 0.5]], false)
                }
                _ => (vec![p0, [p0[0], p0[1] + 2.4, p0[2] + 0.8]], false),
            };
            if preset.id == "motion_dolly_zoom" {
                s.timeline.tracks.retain(|tr| {
                    !(tr.entity_id == cid && tr.channel == crate::timeline::AnimChannel::CameraFov)
                });
                s.timeline.tracks.push(AnimTrack {
                    entity_id: cid.clone(),
                    channel: crate::timeline::AnimChannel::CameraFov,
                    keyframes: vec![
                        Keyframe {
                            frame: start,
                            value: [30.0, 0.0, 0.0],
                            interp: crate::timeline::Interpolation::Bezier,
                        },
                        Keyframe {
                            frame: end,
                            value: [68.0, 0.0, 0.0],
                            interp: crate::timeline::Interpolation::Bezier,
                        },
                    ],
                });
            }
            let tid = next_id("path", s.trajectories.iter().map(|t| t.id.clone()));
            s.trajectories.push(TrajectoryPath {
                id: tid.clone(),
                name: preset.name.into(),
                points: pts,
                closed,
                target_entity: Some(cid),
                start_frame: start,
                end_frame: end,
                auto_orient: false,
                walk_cycle: false,
            });
            report.created_ids.push(tid);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_env(
    env: &mut EnvironmentSpec,
    bg_mode: Option<BackgroundMode>,
    bg_color: Option<[u8; 3]>,
    bg_source_node: Option<Option<u64>>,
    bg_image: Option<Option<PathBuf>>,
    ground_visible: Option<bool>,
    ground_snap: Option<bool>,
    ground_opacity: Option<f32>,
    ground_height: Option<f32>,
    show_labels: Option<bool>,
    show_skeleton: Option<bool>,
    key_light_intensity: Option<f32>,
    key_light_yaw_deg: Option<f32>,
    key_light_pitch_deg: Option<f32>,
    fill_light_intensity: Option<f32>,
) {
    if let Some(v) = bg_mode {
        env.bg_mode = v;
    }
    if let Some(v) = bg_color {
        env.bg_color = v;
    }
    if let Some(v) = bg_source_node {
        env.bg_source_node = v;
    }
    if let Some(v) = bg_image {
        env.bg_image = v;
    }
    if let Some(v) = ground_visible {
        env.ground_visible = v;
    }
    if let Some(v) = ground_snap {
        env.ground_snap = v;
    }
    if let Some(v) = ground_opacity {
        env.ground_opacity = v.clamp(0.0, 1.0);
    }
    if let Some(v) = ground_height {
        env.ground_height = v.clamp(-20.0, 20.0);
    }
    if let Some(v) = show_labels {
        env.show_labels = v;
    }
    if let Some(v) = show_skeleton {
        env.show_skeleton = v;
    }
    if let Some(v) = key_light_intensity {
        env.key_light.intensity = v.clamp(0.0, 5.0);
    }
    if let Some(v) = key_light_yaw_deg {
        env.key_light.yaw_deg = v;
    }
    if let Some(v) = key_light_pitch_deg {
        env.key_light.pitch_deg = v.clamp(-85.0, 85.0);
    }
    if let Some(v) = fill_light_intensity {
        env.fill_light.intensity = v.clamp(0.0, 5.0);
    }
}
