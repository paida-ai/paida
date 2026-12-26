//! 3D Director Stage UI state machine, view modes, gizmo tools, Jimeng-aligned
//! keyboard shortcuts, placement mode, shot tray, timeline popovers, and slot IDs.
//! Strictly decoupled from `apps/desktop`, sibling features, and `paida-core`.

use rune::Key;
use std::path::PathBuf;

/// Effect slot mark for the primary 3D Director Stage viewport (`El::effect`).
pub const STAGE_MAIN_SLOT: u32 = 3101;
/// Effect slot mark for the floating Picture-in-Picture camera preview.
pub const STAGE_PIP_SLOT: u32 = 3102;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ViewMode {
    #[default]
    Director3D,
    Camera,
    Plan2D,
}

impl ViewMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Director3D => "导演视角",
            Self::Camera => "机位视角",
            Self::Plan2D => "2D 俯视图",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "director3d" | "director" | "3d" => Some(Self::Director3D),
            "camera" | "cam" => Some(Self::Camera),
            "plan2d" | "2d" | "top" => Some(Self::Plan2D),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GizmoTool {
    #[default]
    Select,
    Move,
    Rotate,
    Scale,
    Trajectory,
    PoseIk,
}

impl GizmoTool {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Select => "选择 (0)",
            Self::Move => "移动 (1)",
            Self::Rotate => "旋转 (2)",
            Self::Scale => "缩放 (3)",
            Self::Trajectory => "绘制路径",
            Self::PoseIk => "骨骼姿态",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Select => "选择",
            Self::Move => "移动",
            Self::Rotate => "旋转",
            Self::Scale => "缩放",
            Self::Trajectory => "路径",
            Self::PoseIk => "姿态",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StageMode {
    #[default]
    Static,
    Dynamic,
}

impl StageMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Static => "静态预演",
            Self::Dynamic => "动态预演",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LeftTab {
    #[default]
    Actors,
    Props,
    Backdrop,
    Cameras,
}

impl LeftTab {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Actors => "角色",
            Self::Props => "物体",
            Self::Backdrop => "背景",
            Self::Cameras => "机位",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Actors => "person",
            Self::Props => "cube",
            Self::Backdrop => "image",
            Self::Cameras => "camera",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ActorInspectorTab {
    #[default]
    Object,
    Pose,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlacementKind {
    Actor {
        preset_index: usize,
        name: String,
    },
    Prop {
        shape_index: usize,
        name: String,
        dims: [f32; 3],
    },
}

impl PlacementKind {
    pub fn name(&self) -> &str {
        match self {
            Self::Actor { name, .. } | Self::Prop { name, .. } => name,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TimelineMenu {
    ActorRow(String),
    CameraRow(String),
    ShotCut,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayShot {
    pub id: u64,
    pub node_id: u64,
    pub title: String,
    pub camera_name: String,
    pub file: PathBuf,
    pub selected: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoamKeys {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
}

impl RoamKeys {
    pub fn any(self) -> bool {
        self.forward || self.back || self.left || self.right || self.up || self.down
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Returns local camera movement vector `[right, up, forward]` in `[-1, 1]`.
    pub fn axes(self) -> [f32; 3] {
        let x = (self.right as i32 - self.left as i32) as f32;
        let y = (self.up as i32 - self.down as i32) as f32;
        let z = (self.forward as i32 - self.back as i32) as f32;
        [x, y, z]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StageAction {
    ToolChanged(GizmoTool),
    ViewModeChanged(ViewMode),
    ToggleGroundSnap,
    DropToGround,
    NudgeSelected([f32; 2]),
    OrbitStep([f32; 2]),
    AdjustFov(f32),
    FocusSelected,
    ToggleVisibility,
    ToggleLock,
    InsertKeyframe,
    TogglePlay,
    StepFrame(i32),
    DeleteSelected,
    TogglePip,
    ToggleGrid,
    Undo,
    Redo,
    CloseStage,
    RoamUpdated,
}

/// Pure UI state for the 1:1 Jimeng-aligned 3D Director Stage workbench.
#[derive(Clone, Debug)]
pub struct StageEditorState {
    pub open_node_id: Option<u64>,
    pub mode: StageMode,
    pub view_mode: ViewMode,
    pub tool: GizmoTool,
    pub left_tab: LeftTab,
    pub asset_subfilter: u8,
    pub actor_tab: ActorInspectorTab,
    pub pose_groups_open: [bool; 7],
    pub pose_presets_open: bool,
    pub pose_modal_open: bool,
    pub pose_modal_tab: u8,
    pub pose_modal_actor: Option<String>,
    pub outliner_groups_open: [bool; 4],
    pub inspector_collapsed: bool,
    pub env_preset_menu_open: bool,
    pub aspect_menu_open: bool,
    pub color_picker_open: Option<String>,
    pub left_collapsed: bool,
    pub right_collapsed: bool,
    pub view_menu_open: bool,
    pub display_menu_open: bool,
    pub pip_cam_menu_open: bool,
    pub timeline_menu: Option<TimelineMenu>,
    pub timeline_zoom: f32,
    pub timeline_expanded: Vec<String>,
    pub fps_menu_open: bool,
    pub shot_tray_open: bool,
    pub shot_tray_collapsed: bool,
    pub shot_tray: Vec<TrayShot>,
    pub selected_history_id: Option<String>,
    pub pending_placement: Option<PlacementKind>,
    pub selected_entity: Option<String>,
    pub selected_bone: Option<String>,
    pub expanded_cameras: Vec<String>,
    pub active_camera_id: Option<String>,
    pub current_frame: u32,
    pub playing: bool,
    pub loop_play: bool,
    pub timeline_open: bool,
    pub timeline_selected_only: bool,
    pub hide_static_tracks: bool,
    pub show_seconds: bool,
    pub use_shot_cuts: bool,
    pub pip_open: bool,
    pub pip_large: bool,
    pub pip_size: [f32; 2],
    pub split_preview: bool,
    pub history_open: bool,
    pub shortcuts_open: bool,
    pub roam_mode: bool,
    pub roam: RoamKeys,
    pub include_depth: bool,
    pub capture_all_cameras: bool,
    pub show_grid: bool,
    pub show_trajectories: bool,
    pub show_height_guide: bool,
    pub show_camera_mask: bool,
    pub show_orientation_gizmo: bool,
    pub show_labels: bool,
    pub show_cameras: bool,
    pub show_skeleton: bool,
    pub drawing_trajectory: Vec<[f32; 3]>,
    pub trajectory_walks: bool,
    pub trajectory_for_target: bool,
    pub notice: Option<String>,
}

impl Default for StageEditorState {
    fn default() -> Self {
        Self {
            open_node_id: None,
            mode: StageMode::Static,
            view_mode: ViewMode::Director3D,
            tool: GizmoTool::Move,
            left_tab: LeftTab::Actors,
            asset_subfilter: 0,
            actor_tab: ActorInspectorTab::Object,
            pose_groups_open: [true, true, true, false, false, false, false],
            pose_presets_open: false,
            pose_modal_open: false,
            pose_modal_tab: 0,
            pose_modal_actor: None,
            outliner_groups_open: [true, true, true, true],
            inspector_collapsed: false,
            env_preset_menu_open: false,
            aspect_menu_open: false,
            color_picker_open: None,
            left_collapsed: false,
            right_collapsed: false,
            view_menu_open: false,
            display_menu_open: false,
            pip_cam_menu_open: false,
            timeline_menu: None,
            timeline_zoom: 1.0,
            timeline_expanded: Vec::new(),
            fps_menu_open: false,
            shot_tray_open: false,
            shot_tray_collapsed: false,
            shot_tray: Vec::new(),
            selected_history_id: None,
            pending_placement: None,
            selected_entity: None,
            selected_bone: None,
            expanded_cameras: Vec::new(),
            active_camera_id: None,
            current_frame: 0,
            playing: false,
            loop_play: true,
            timeline_open: false,
            timeline_selected_only: false,
            hide_static_tracks: false,
            show_seconds: true,
            use_shot_cuts: false,
            pip_open: true,
            pip_large: false,
            pip_size: [248.0, 144.0],
            split_preview: false,
            history_open: false,
            shortcuts_open: false,
            roam_mode: false,
            roam: RoamKeys::default(),
            include_depth: false,
            capture_all_cameras: false,
            show_grid: true,
            show_trajectories: true,
            show_height_guide: true,
            show_camera_mask: true,
            show_orientation_gizmo: true,
            show_labels: true,
            show_cameras: true,
            show_skeleton: false,
            drawing_trajectory: Vec::new(),
            trajectory_walks: true,
            trajectory_for_target: false,
            notice: None,
        }
    }
}

impl StageEditorState {
    pub fn is_open(&self) -> bool {
        self.open_node_id.is_some()
    }

    pub fn open(&mut self, node_id: u64, active_camera: Option<String>) {
        self.open_node_id = Some(node_id);
        self.active_camera_id = active_camera;
        self.mode = StageMode::Static;
        self.view_mode = ViewMode::Director3D;
        self.tool = GizmoTool::Move;
        self.actor_tab = ActorInspectorTab::Object;
        self.pose_presets_open = false;
        self.timeline_open = false;
        self.pending_placement = None;
        self.shot_tray_open = false;
        self.history_open = false;
        self.shortcuts_open = false;
        self.close_popups();
        self.playing = false;
        self.roam.clear();
        self.drawing_trajectory.clear();
        self.notice = None;
    }

    pub fn set_mode(&mut self, mode: StageMode) {
        self.mode = mode;
        self.close_popups();
        match mode {
            StageMode::Static => {
                self.playing = false;
                self.timeline_open = false;
            }
            StageMode::Dynamic => {
                self.timeline_open = true;
                self.actor_tab = ActorInspectorTab::Object;
            }
        }
    }

    pub fn close_popups(&mut self) {
        self.view_menu_open = false;
        self.display_menu_open = false;
        self.pip_cam_menu_open = false;
        self.timeline_menu = None;
        self.fps_menu_open = false;
        self.env_preset_menu_open = false;
        self.aspect_menu_open = false;
        self.color_picker_open = None;
    }

    pub fn close(&mut self) {
        self.open_node_id = None;
        self.playing = false;
        self.roam.clear();
        self.drawing_trajectory.clear();
        self.pending_placement = None;
        self.history_open = false;
        self.shortcuts_open = false;
        self.shot_tray_open = false;
        self.pose_presets_open = false;
        self.pose_modal_open = false;
        self.close_popups();
    }

    pub fn toggle_timeline_expanded(&mut self, eid: &str) {
        if let Some(pos) = self.timeline_expanded.iter().position(|x| x == eid) {
            self.timeline_expanded.remove(pos);
        } else {
            self.timeline_expanded.push(eid.to_owned());
        }
    }

    pub fn needs_continuous_frames(&self) -> bool {
        self.is_open() && (self.playing || self.roam.any())
    }

    pub fn select_entity(&mut self, id: Option<String>) {
        if self.selected_entity != id {
            self.selected_entity = id;
            self.selected_bone = None;
            if self.selected_entity.is_none() {
                self.actor_tab = ActorInspectorTab::Object;
            }
        }
    }

    pub fn is_pose_mode(&self) -> bool {
        self.mode == StageMode::Static
            && self.actor_tab == ActorInspectorTab::Pose
            && self.selected_entity.is_some()
    }

    pub fn toggle_camera_expanded(&mut self, cam_id: &str) {
        if let Some(pos) = self.expanded_cameras.iter().position(|x| x == cam_id) {
            self.expanded_cameras.remove(pos);
        } else {
            self.expanded_cameras.push(cam_id.to_owned());
        }
    }

    pub fn set_frame(&mut self, frame: u32, start: u32, end: u32) {
        self.current_frame = frame.clamp(start, end.max(start));
    }

    pub fn advance_frame(&mut self, start: u32, end: u32) {
        let end = end.max(start);
        if self.current_frame >= end {
            if self.loop_play {
                self.current_frame = start;
            } else {
                self.playing = false;
            }
        } else {
            self.current_frame += 1;
        }
    }

    /// Handles a key press while the 3D Director Stage owns keyboard focus.
    /// Aligns with Jimeng 3D Director shortcuts (`0/1/2/3`, `G` drop-to-ground,
    /// `↑↓←→` XZ nudge, `Q/W/E/R`, `WASD+QE`, `X/F/H/L/I/Space`, `-/=`).
    pub fn handle_key_down(&mut self, key: &Key, cmd: bool, shift: bool) -> Option<StageAction> {
        if !self.is_open() {
            return None;
        }
        if cmd || matches!(key, Key::Command(_)) {
            // Native shortcuts arrive as Command. Some event replays retain
            // the text key with the platform's primary modifier separately.
            let ch = match key {
                Key::Command(ch) => *ch,
                Key::Text(text) if text.len() == 1 => text.chars().next()?,
                _ => return None,
            };
            return match ch.to_ascii_lowercase() {
                'z' if shift => Some(StageAction::Redo),
                'z' => Some(StageAction::Undo),
                'y' => Some(StageAction::Redo),
                _ => None,
            };
        }

        if self.roam_mode
            && let Key::Text(text) = key
            && let Some(ch) = text.chars().next()
            && text.chars().count() == 1
        {
            match ch.to_ascii_lowercase() {
                'w' => {
                    self.roam.forward = true;
                    return Some(StageAction::RoamUpdated);
                }
                's' => {
                    self.roam.back = true;
                    return Some(StageAction::RoamUpdated);
                }
                'a' => {
                    self.roam.left = true;
                    return Some(StageAction::RoamUpdated);
                }
                'd' => {
                    self.roam.right = true;
                    return Some(StageAction::RoamUpdated);
                }
                'e' => {
                    self.roam.up = true;
                    return Some(StageAction::RoamUpdated);
                }
                'q' => {
                    self.roam.down = true;
                    return Some(StageAction::RoamUpdated);
                }
                _ => {}
            }
        }

        match key {
            Key::Escape => {
                if self.pending_placement.is_some() {
                    self.pending_placement = None;
                    return None;
                }
                if self.view_menu_open
                    || self.display_menu_open
                    || self.pip_cam_menu_open
                    || self.timeline_menu.is_some()
                {
                    self.close_popups();
                    return None;
                }
                if self.pose_modal_open {
                    self.pose_modal_open = false;
                    return None;
                }
                if self.pose_presets_open {
                    self.pose_presets_open = false;
                    return None;
                }
                if self.shortcuts_open {
                    self.shortcuts_open = false;
                    return None;
                }
                if self.shot_tray_open {
                    self.shot_tray_open = false;
                    return None;
                }
                if self.history_open {
                    self.history_open = false;
                    return None;
                }
                if self.tool == GizmoTool::Trajectory || self.tool == GizmoTool::PoseIk {
                    self.drawing_trajectory.clear();
                    self.tool = GizmoTool::Move;
                    return Some(StageAction::ToolChanged(GizmoTool::Move));
                }
                if self.roam_mode {
                    self.roam_mode = false;
                    self.roam.clear();
                    return Some(StageAction::RoamUpdated);
                }
                Some(StageAction::CloseStage)
            }
            Key::Text(t) if t == " " => {
                self.playing = !self.playing;
                if self.playing {
                    self.mode = StageMode::Dynamic;
                    self.timeline_open = true;
                }
                Some(StageAction::TogglePlay)
            }
            Key::Delete | Key::Backspace => Some(StageAction::DeleteSelected),
            // Jimeng: Arrow keys nudge selected object along X/Z; Shift+Left/Right steps frames
            Key::Up if self.selected_entity.is_some() => Some(StageAction::NudgeSelected([
                0.0,
                if shift { -0.5 } else { -0.1 },
            ])),
            Key::Down if self.selected_entity.is_some() => Some(StageAction::NudgeSelected([
                0.0,
                if shift { 0.5 } else { 0.1 },
            ])),
            Key::Left
                if self.selected_entity.is_some() && !shift && self.mode == StageMode::Static =>
            {
                Some(StageAction::NudgeSelected([-0.1, 0.0]))
            }
            Key::Right
                if self.selected_entity.is_some() && !shift && self.mode == StageMode::Static =>
            {
                Some(StageAction::NudgeSelected([0.1, 0.0]))
            }
            Key::Left => Some(StageAction::StepFrame(if shift { -10 } else { -1 })),
            Key::Right => Some(StageAction::StepFrame(if shift { 10 } else { 1 })),
            Key::Text(text) if text.chars().count() == 1 => {
                let ch = text.chars().next().unwrap();
                match ch.to_ascii_lowercase() {
                    '0' | 'q' => {
                        self.tool = GizmoTool::Select;
                        Some(StageAction::ToolChanged(GizmoTool::Select))
                    }
                    '1' | 'w' => {
                        self.tool = GizmoTool::Move;
                        Some(StageAction::ToolChanged(GizmoTool::Move))
                    }
                    '2' | 'e' => {
                        self.tool = GizmoTool::Rotate;
                        Some(StageAction::ToolChanged(GizmoTool::Rotate))
                    }
                    '3' | 'r' => {
                        self.tool = GizmoTool::Scale;
                        Some(StageAction::ToolChanged(GizmoTool::Scale))
                    }
                    'x' => Some(StageAction::ToggleGroundSnap),
                    'g' => {
                        if self.selected_entity.is_some() {
                            Some(StageAction::DropToGround)
                        } else {
                            self.show_grid = !self.show_grid;
                            Some(StageAction::ToggleGrid)
                        }
                    }
                    '-' => Some(StageAction::AdjustFov(4.0)),
                    '=' | '+' => Some(StageAction::AdjustFov(-4.0)),
                    'f' => Some(StageAction::FocusSelected),
                    'h' => Some(StageAction::ToggleVisibility),
                    'i' if shift => {
                        self.mode = StageMode::Dynamic;
                        self.timeline_open = true;
                        Some(StageAction::InsertKeyframe)
                    }
                    'l' if shift => Some(StageAction::ToggleLock),
                    // Jimeng `I / J / K / L` camera view rotation (`jm_deep_16_shortcuts.png`)
                    'i' => Some(StageAction::OrbitStep([0.0, 6.0])),
                    'k' => Some(StageAction::OrbitStep([0.0, -6.0])),
                    'j' => Some(StageAction::OrbitStep([8.0, 0.0])),
                    'l' => Some(StageAction::OrbitStep([-8.0, 0.0])),
                    'p' => {
                        self.pip_open = !self.pip_open;
                        Some(StageAction::TogglePip)
                    }
                    '[' => Some(StageAction::StepFrame(-1)),
                    ']' => Some(StageAction::StepFrame(1)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    pub fn handle_key_up(&mut self, ch: char) -> bool {
        let mut changed = false;
        match ch.to_ascii_lowercase() {
            'w' if self.roam.forward => {
                self.roam.forward = false;
                changed = true;
            }
            's' if self.roam.back => {
                self.roam.back = false;
                changed = true;
            }
            'a' if self.roam.left => {
                self.roam.left = false;
                changed = true;
            }
            'd' if self.roam.right => {
                self.roam.right = false;
                changed = true;
            }
            'e' if self.roam.up => {
                self.roam.up = false;
                changed = true;
            }
            'q' if self.roam.down => {
                self.roam.down = false;
                changed = true;
            }
            _ => {}
        }
        changed
    }
}

pub fn format_timecode(frame: u32, fps: u32, show_seconds: bool) -> String {
    let fps = fps.max(1);
    if show_seconds {
        let secs = frame as f32 / fps as f32;
        format!("{secs:.2}s")
    } else {
        let total_s = frame / fps;
        let rem_f = frame % fps;
        let mins = total_s / 60;
        let secs = total_s % 60;
        format!("{mins:02}:{secs:02}:{rem_f:02} ({frame}F)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_and_replayed_undo_redo_use_the_same_history() {
        let mut st = StageEditorState::default();
        assert_eq!(st.handle_key_down(&Key::Command('z'), true, false), None);
        st.open(42, None);
        for (key, cmd) in [
            (Key::Command('z'), false),
            (Key::Command('z'), true),
            (Key::Text("Z".into()), true),
        ] {
            assert_eq!(
                st.handle_key_down(&key, cmd, false),
                Some(StageAction::Undo)
            );
            assert_eq!(st.handle_key_down(&key, cmd, true), Some(StageAction::Redo));
        }
        assert_eq!(
            st.handle_key_down(&Key::Command('y'), true, false),
            Some(StageAction::Redo)
        );
        assert_eq!(
            st.handle_key_down(&Key::Text("z".into()), false, false),
            None
        );
    }

    #[test]
    fn shortcuts_follow_jimeng_mapping_and_roam_axes() {
        let mut st = StageEditorState::default();
        assert!(
            st.handle_key_down(&Key::Text("w".into()), false, false)
                .is_none()
        );

        st.open(42, Some("cam-1".into()));
        assert_eq!(
            st.handle_key_down(&Key::Text("1".into()), false, false),
            Some(StageAction::ToolChanged(GizmoTool::Move))
        );
        assert_eq!(
            st.handle_key_down(&Key::Text("2".into()), false, false),
            Some(StageAction::ToolChanged(GizmoTool::Rotate))
        );
        assert_eq!(
            st.handle_key_down(&Key::Text("3".into()), false, false),
            Some(StageAction::ToolChanged(GizmoTool::Scale))
        );
        assert_eq!(
            st.handle_key_down(&Key::Text("x".into()), false, false),
            Some(StageAction::ToggleGroundSnap)
        );
        st.select_entity(Some("actor-1".into()));
        assert_eq!(
            st.handle_key_down(&Key::Text("g".into()), false, false),
            Some(StageAction::DropToGround)
        );
        assert_eq!(
            st.handle_key_down(&Key::Up, false, false),
            Some(StageAction::NudgeSelected([0.0, -0.1]))
        );
        assert_eq!(
            st.handle_key_down(&Key::Text("i".into()), false, false),
            Some(StageAction::OrbitStep([0.0, 6.0]))
        );
        assert_eq!(
            st.handle_key_down(&Key::Text("j".into()), false, false),
            Some(StageAction::OrbitStep([8.0, 0.0]))
        );
        assert_eq!(
            st.handle_key_down(&Key::Text("k".into()), false, false),
            Some(StageAction::OrbitStep([0.0, -6.0]))
        );
        assert_eq!(
            st.handle_key_down(&Key::Text("l".into()), false, false),
            Some(StageAction::OrbitStep([-8.0, 0.0]))
        );
        assert_eq!(
            st.handle_key_down(&Key::Text("i".into()), false, true),
            Some(StageAction::InsertKeyframe)
        );
        assert!(st.timeline_open);

        st.roam_mode = true;
        st.handle_key_down(&Key::Text("w".into()), false, false);
        st.handle_key_down(&Key::Text("d".into()), false, false);
        st.handle_key_down(&Key::Text("e".into()), false, false);
        assert_eq!(st.roam.axes(), [1.0, 1.0, 1.0]);
        assert!(st.needs_continuous_frames());
        assert!(st.handle_key_up('w'));
        assert_eq!(st.roam.axes(), [1.0, 1.0, 0.0]);
    }

    #[test]
    fn timecode_formats_frames_and_seconds() {
        assert_eq!(format_timecode(45, 30, false), "00:01:15 (45F)");
        assert_eq!(format_timecode(45, 30, true), "1.50s");
    }
}
