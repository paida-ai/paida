//! Keyboard shortcuts and gesture edits for the active scene.
use super::*;

impl Studio {
    pub(in crate::studio) fn stage_on_window_key_up(&mut self, code: PhysicalKeyCode) {
        if !self.stage3d.is_open() {
            return;
        }
        let ch = match code {
            PhysicalKeyCode::KeyW => 'w',
            PhysicalKeyCode::KeyS => 's',
            PhysicalKeyCode::KeyA => 'a',
            PhysicalKeyCode::KeyD => 'd',
            PhysicalKeyCode::KeyE => 'e',
            PhysicalKeyCode::KeyQ => 'q',
            _ => return,
        };
        self.stage3d.ui.handle_key_up(ch);
    }

    pub(in crate::studio) fn stage_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.stage3d.owns_keys() {
            return false;
        }
        if self.stage3d.export_options.is_some() {
            if e.key == Key::Escape {
                self.dismiss_stage_export(tx);
                return true;
            }
            return !matches!(e.key, Key::Tab | Key::Enter);
        }
        if self.stage3d.proposal_sources.is_some() {
            if e.key == Key::Escape {
                self.stage3d.proposal_sources = None;
                tx.focus("stage3d-generation", true);
                tx.instant();
                return true;
            }
            return !matches!(e.key, Key::Tab | Key::Enter);
        }
        if self.stage3d.search_focused() {
            if e.key == Key::Escape {
                self.stage3d.blur_searches();
                tx.instant();
                return true;
            }
            return false;
        }
        if e.is_command('s') {
            if self.flush().is_ok() {
                self.stage3d.set_notice("已保存片场和画布");
            }
            tx.instant();
            return true;
        }
        let cmd = e.mods.cmd || e.mods.ctrl;
        let Some(action) = self.stage3d.ui.handle_key_down(&e.key, cmd, e.mods.shift) else {
            return true;
        };
        tx.instant();
        match action {
            StageAction::ToolChanged(_)
            | StageAction::ViewModeChanged(_)
            | StageAction::TogglePip
            | StageAction::ToggleGrid => {
                self.stage3d.bump();
            }
            StageAction::TogglePlay => {
                self.stage3d.last_tick = Some(Instant::now());
                self.stage3d.play_accum = 0.0;
                if self.stage3d.ui.playing {
                    tx.wake_after(Duration::from_millis(16));
                }
            }
            StageAction::RoamUpdated => {
                self.stage3d.last_tick = Some(Instant::now());
                if self.stage3d.ui.roam.any() {
                    tx.wake_after(Duration::from_millis(16));
                }
            }
            StageAction::StepFrame(delta) => {
                if let Some(scene) = self.stage3d.scene.as_ref() {
                    let next = (self.stage3d.ui.current_frame as i32 + delta).clamp(
                        scene.timeline.start_frame as i32,
                        scene.timeline.end_frame as i32,
                    ) as u32;
                    self.stage3d.ui.current_frame = next;
                    self.stage3d.bump();
                }
            }
            StageAction::DropToGround => {
                self.stage_drop_selected_to_ground();
            }
            StageAction::NudgeSelected(dxz) => {
                self.stage_nudge_selected(dxz);
            }
            StageAction::OrbitStep([dyaw, dpitch]) => {
                if let Some(scene) = self.stage3d.scene.as_mut() {
                    scene.director_view.yaw_deg = (scene.director_view.yaw_deg + dyaw) % 360.0;
                    scene.director_view.pitch_deg =
                        (scene.director_view.pitch_deg + dpitch).clamp(-80.0, 82.0);
                    self.stage3d.dirty_gesture = true;
                    self.stage3d.bump_view();
                }
            }
            StageAction::AdjustFov(delta) => {
                if let Some(scene) = self.stage3d.scene.as_mut() {
                    scene.director_view.fov_deg =
                        (scene.director_view.fov_deg + delta).clamp(18.0, 100.0);
                    self.stage3d.dirty_gesture = true;
                    self.stage3d.bump_view();
                }
            }
            StageAction::ToggleGroundSnap => {
                let next = self
                    .stage3d
                    .scene
                    .as_ref()
                    .map_or(true, |s| !s.environment.ground_snap);
                self.stage_apply_ops(
                    &[StageOp::SetEnvironment {
                        bg_mode: None,
                        bg_color: None,
                        bg_source_node: None,
                        bg_image: None,
                        ground_visible: None,
                        ground_snap: Some(next),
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
                self.stage3d.set_notice(if next {
                    "已开启自动贴地 (X)"
                } else {
                    "已关闭自动贴地 (X)"
                });
            }
            StageAction::FocusSelected => {
                if let (Some(scene), Some(sel)) = (
                    self.stage3d.scene.as_mut(),
                    self.stage3d.ui.selected_entity.as_deref(),
                ) && let Some(pt) =
                    pick::entity_focus_point(scene, self.stage3d.ui.current_frame, sel)
                {
                    scene.director_view.target = pt.to_array();
                    scene.director_view.distance = scene.director_view.distance.clamp(1.8, 5.2);
                    self.stage3d.dirty_gesture = true;
                    self.stage3d.bump_view();
                }
            }
            StageAction::ToggleVisibility => {
                self.stage_toggle_selected_flag(true);
            }
            StageAction::ToggleLock => {
                self.stage_toggle_selected_flag(false);
            }
            StageAction::InsertKeyframe => {
                self.stage_insert_keyframe_for_selected();
            }
            StageAction::DeleteSelected => {
                self.stage_delete_selected();
            }
            StageAction::Undo => {
                self.replay_stage_edit(false);
            }
            StageAction::Redo => {
                self.replay_stage_edit(true);
            }
            StageAction::CloseStage => {
                self.stage_close();
            }
        }
        true
    }

    fn stage_toggle_selected_flag(&mut self, visibility: bool) {
        let Some(sel) = self.stage3d.ui.selected_entity.clone() else {
            return;
        };
        let Some(scene) = self.stage3d.scene.as_ref() else {
            return;
        };
        if let Some(a) = scene.actors.iter().find(|a| a.id == sel) {
            self.stage_apply_ops(
                &[StageOp::UpdateActor {
                    id: sel,
                    name: None,
                    position: None,
                    rotation_deg: None,
                    scale: None,
                    color_index: None,
                    character_node: None,
                    outfit_label: None,
                    model_asset: None,
                    visible: visibility.then_some(!a.visible),
                    locked: (!visibility).then_some(!a.locked),
                }],
                false,
            );
        } else if let Some(p) = scene.props.iter().find(|p| p.id == sel) {
            self.stage_apply_ops(
                &[StageOp::UpdateProp {
                    id: sel,
                    name: None,
                    position: None,
                    rotation_deg: None,
                    scale: None,
                    dimensions: None,
                    source: None,
                    material_node: None,
                    material_label: None,
                    color_index: None,
                    visible: visibility.then_some(!p.visible),
                    locked: (!visibility).then_some(!p.locked),
                }],
                false,
            );
        } else if let Some(c) = scene.cameras.iter().find(|c| c.id == sel) {
            self.stage_apply_ops(
                &[StageOp::UpdateCamera {
                    id: sel,
                    name: None,
                    position: None,
                    target: None,
                    look_at_actor: None,
                    fov_deg: None,
                    roll_deg: None,
                    aspect: None,
                    visible: visibility.then_some(!c.visible),
                    locked: (!visibility).then_some(!c.locked),
                }],
                false,
            );
        }
    }

    pub(in crate::studio) fn stage_insert_keyframe_for_selected(&mut self) {
        let Some(sel) = self.stage3d.ui.selected_entity.clone() else {
            self.stage3d
                .set_notice("请先选中角色、道具或机位再打关键帧 (Shift + I)");
            return;
        };
        let Some(scene) = self.stage3d.scene.as_ref() else {
            return;
        };
        let frame = self.stage3d.ui.current_frame;
        let eval = evaluate_frame(scene, frame);
        let mut ops = Vec::new();
        if let Some(a) = eval.actors.iter().find(|a| a.entity.id == sel) {
            ops.push(StageOp::SetKeyframe {
                entity_id: sel.clone(),
                channel: AnimChannel::Position,
                frame,
                value: a.transform.position,
                interp: Interpolation::Bezier,
            });
            ops.push(StageOp::SetKeyframe {
                entity_id: sel,
                channel: AnimChannel::Rotation,
                frame,
                value: a.transform.rotation_deg,
                interp: Interpolation::Bezier,
            });
        } else if let Some(p) = eval.props.iter().find(|p| p.entity.id == sel) {
            if p.entity.source == paida_core::stage3d::GeometrySource::Measured {
                self.stage3d
                    .set_notice("请先解除道具的实测锁定，再打关键帧");
                return;
            }
            ops.push(StageOp::SetKeyframe {
                entity_id: sel.clone(),
                channel: AnimChannel::Position,
                frame,
                value: p.transform.position,
                interp: Interpolation::Bezier,
            });
            ops.push(StageOp::SetKeyframe {
                entity_id: sel,
                channel: AnimChannel::Rotation,
                frame,
                value: p.transform.rotation_deg,
                interp: Interpolation::Bezier,
            });
        } else if let Some(c) = eval.cameras.iter().find(|c| c.entity.id == sel) {
            ops.push(StageOp::SetKeyframe {
                entity_id: sel.clone(),
                channel: AnimChannel::Position,
                frame,
                value: c.eye.to_array(),
                interp: Interpolation::Bezier,
            });
            ops.push(StageOp::SetKeyframe {
                entity_id: sel,
                channel: AnimChannel::CameraTarget,
                frame,
                value: c.target.to_array(),
                interp: Interpolation::Bezier,
            });
        }
        if !ops.is_empty() {
            self.stage_apply_ops(&ops, false);
            if self.stage3d.ui.notice.is_none() {
                self.stage3d
                    .set_notice(format!("已在第 {frame} 帧写入关键帧"));
            }
        }
    }

    pub(in crate::studio) fn stage_delete_selected(&mut self) {
        let Some(sel) = self.stage3d.ui.selected_entity.clone() else {
            return;
        };
        let Some(scene) = self.stage3d.scene.as_ref() else {
            return;
        };
        let op = if scene.actors.iter().any(|a| a.id == sel) {
            Some(StageOp::RemoveActor { id: sel })
        } else if scene.props.iter().any(|p| p.id == sel) {
            Some(StageOp::RemoveProp { id: sel })
        } else if scene.cameras.iter().any(|c| c.id == sel) {
            Some(StageOp::RemoveCamera { id: sel })
        } else if scene.trajectories.iter().any(|t| t.id == sel) {
            Some(StageOp::RemoveTrajectory { id: sel })
        } else {
            None
        };
        if let Some(op) = op {
            self.stage3d.ui.select_entity(None);
            self.stage_apply_ops(&[op], false);
        }
    }

    pub(in crate::studio) fn stage_solve_ik_drag(
        &mut self,
        actor_id: &str,
        bone: BoneId,
        target: Vec3,
    ) {
        let Some(scene) = self.stage3d.scene.as_mut() else {
            return;
        };
        if let Some(actor) = scene.actors.iter_mut().find(|a| a.id == actor_id) {
            solve_limb_ik(
                actor.transform,
                actor.preset.height_m(),
                &mut actor.pose,
                bone,
                target,
            );
            self.stage3d.dirty_gesture = true;
            self.stage3d.bump();
        }
    }
}
