//! UI is anchored to the selected object. Changing a view never changes a take.
use super::controls::icon;
use super::*;
use crate::canvas::{Id, Node};
use paida_feature_audio::AudioCapabilityKind;
use paida_ui::appearance::Elevation;
use rune::{FileDialogOptions, TextEdit, row};
use std::collections::HashMap;

mod actions;
pub(in crate::studio) mod composer;
mod drama;
mod duration;
mod media;
mod media_tools;
mod persist;
pub(in crate::studio) use duration::key as duration_key;
mod multi;
mod placement;
pub(in crate::studio) use placement::room_for_editor;
mod params_popover;
mod popovers;
mod text_card;
mod text_review;
mod writing;
pub(super) use writing::paper;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NodePopover {
    Model,
    Drama(drama::Menu),
    Character,
    AssetCard,
    Dialogue,
    Params,
    VideoMode,
    FrameSlot(bool),
    Duration,
    RefPicker,
    AddReference,
    InputPort,
    LinkedInputs,
    TextReference(Id),
    Paper,
}

#[derive(Clone, Debug, Default)]
pub(in crate::studio) struct NodePrefs {
    pub service_id: Option<String>,
    pub model_id: Option<String>,
    pub reasoning_level: Option<String>,
    pub video_mode: paida_core::render::VideoMode,
    pub alternate: Option<paida_core::render::AlternateShot>,
    pub seed: Option<u32>,
    /// Links do not by themselves grant permission to upload video or audio.
    pub image_reference_ids: Option<Vec<Id>>,
    pub video_reference_ids: Vec<Id>,
    pub audio_reference_ids: Vec<Id>,
    pub keyframes: Option<(Option<Id>, Option<Id>)>,
    /// Local order on a result created by the director. Never grants access
    /// to an asset that's no longer an input on the current canvas.
    pub director_sources: Vec<Id>,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub seconds: Option<u32>,
    pub generate_audio: Option<bool>,
    pub count: u32,
    pub continuity_pack_id: Option<Id>,
    pub anchor_strength: Option<paida_generation::AnchorStrength>,
    pub motion_guidance: Option<paida_generation::MotionGuidance>,
    pub negative_prompt: Option<String>,
    pub no_onscreen_text: Option<bool>,
    pub shot_scale: Option<String>,
    pub performance_mode: Option<paida_generation::PerformanceMode>,
    pub lip_sync_window: Option<paida_generation::LipSyncWindow>,
    pub audio_cap: Option<AudioCapabilityKind>,
    pub audio_voice: Option<String>,
    pub audio_seconds: Option<u32>,
    /// Tab-local 3D writing guidance. Never persisted as generation settings.
    stage_cast: Option<&'static str>,
    stage_ratio: Option<&'static str>,
}

pub(super) struct Draft {
    pub owner: Option<Id>,
    pub expanded: bool,
    // None follows the current asset. A manual choice lives only for this selection.
    media_prompt: Option<bool>,
    preview: bool,
    pub input: TextEdit,
    body_base: String,
    card: text_card::Card,
    group: Option<u64>,
    pub(super) popover: Option<NodePopover>,
    pub(super) model_search: TextEdit,
    duration_edit: Option<TextEdit>,
    video_references_only: bool,
    drama_origin: Option<drama::Menu>,
    character: drama::CharacterEditor,
    asset_card: drama::AssetCardEditor,
    pub(in crate::studio::panel) dialogue: drama::DialogueEditor,
    pub(in crate::studio) negative_prompt_edit: TextEdit,
    pub(in crate::studio) lip_sync_start_edit: TextEdit,
    pub(in crate::studio) lip_sync_end_edit: TextEdit,
    pub(super) strength_open: bool,
    saved_prefs: HashMap<Id, NodePrefs>,
    changed_prefs: std::collections::BTreeSet<Id>,
    checked_shot: Option<(u64, Option<Id>)>,
}
/// Keep media tags atomic after an edit, a canvas switch or a project reopen.
/// Text cards, scripts and audio prompts always retain plain text.
pub(in crate::studio) fn media_editor(text: &str) -> TextEdit {
    let mut editor = TextEdit::new(text);
    use paida_core::render;
    let mut marks: Vec<_> = render::image_mentions(text)
        .map(|(range, id)| (range, format!("picture-{id}")))
        .chain(render::video_mentions(text).map(|(range, id)| (range, format!("video-{id}"))))
        .chain(render::audio_mentions(text).map(|(range, id)| (range, format!("audio-{id}"))))
        .collect();
    marks.sort_by_key(|(range, _)| range.start);
    if !marks.is_empty() {
        editor.set_marks(
            marks
                .into_iter()
                .map(|(range, name)| rune::MarkRange::new(range, rune::Mark::Pill(name)))
                .collect(),
        );
    }
    editor
}
fn editor_for(board: &Board, id: Option<Id>, text: &str) -> TextEdit {
    if id
        .and_then(|id| board.get(id))
        .is_some_and(|n| matches!(n.kind, Kind::Image | Kind::Video))
    {
        media_editor(text)
    } else {
        TextEdit::new(text)
    }
}

impl Draft {
    pub fn new(board: &Board, id: Option<Id>) -> Self {
        let text = id
            .and_then(|v| board.get(v))
            .map(|n| n.prompt.as_str())
            .unwrap_or("");
        Self {
            owner: id,
            expanded: false,
            media_prompt: None,
            preview: false,
            body_base: text.to_owned(),
            card: text_card::Card::default(),
            input: editor_for(board, id, text),
            group: None,
            popover: None,
            model_search: TextEdit::new(""),
            duration_edit: None,
            video_references_only: false,
            drama_origin: None,
            character: Default::default(),
            asset_card: Default::default(),
            dialogue: Default::default(),
            negative_prompt_edit: TextEdit::new(
                id.and_then(|v| board.get(v))
                    .and_then(|n| n.shot.as_deref())
                    .and_then(|sh| sh.negative_prompt.as_deref())
                    .unwrap_or(""),
            ),
            lip_sync_start_edit: TextEdit::new(
                id.and_then(|v| board.get(v))
                    .and_then(|n| n.shot.as_deref())
                    .and_then(|sh| sh.lip_sync_window)
                    .map(|w| w.start_ms.to_string())
                    .unwrap_or_default(),
            ),
            lip_sync_end_edit: TextEdit::new(
                id.and_then(|v| board.get(v))
                    .and_then(|n| n.shot.as_deref())
                    .and_then(|sh| sh.lip_sync_window)
                    .map(|w| w.end_ms.to_string())
                    .unwrap_or_default(),
            ),
            strength_open: false,
            saved_prefs: persist::load(board),
            changed_prefs: Default::default(),
            checked_shot: None,
        }
    }
    pub fn rebind(&mut self, board: &Board, id: Option<Id>) {
        self.load_selected_shot(board, id);
        if self.owner != id {
            self.expanded = false;
            self.preview = false;
            self.media_prompt = None;
            self.card = text_card::Card::default();
            self.close_popover();
        }
        let neg = id
            .and_then(|v| self.saved_prefs.get(&v))
            .and_then(|p| p.negative_prompt.as_deref())
            .unwrap_or("");
        self.negative_prompt_edit = TextEdit::new(neg);
        let win = id
            .and_then(|v| self.saved_prefs.get(&v))
            .and_then(|p| p.lip_sync_window);
        self.lip_sync_start_edit =
            TextEdit::new(win.map(|w| w.start_ms.to_string()).unwrap_or_default());
        self.lip_sync_end_edit =
            TextEdit::new(win.map(|w| w.end_ms.to_string()).unwrap_or_default());
        let text = id
            .and_then(|v| board.get(v))
            .map(|n| n.prompt.as_str())
            .unwrap_or("");
        self.owner = id;
        self.body_base = text.to_owned();
        self.input = editor_for(board, id, text);
        self.group = None;
    }
    pub fn prefs_for(&self, id: Id) -> Option<&NodePrefs> {
        self.saved_prefs.get(&id)
    }
    pub fn prefs_mut(&mut self, id: Id) -> &mut NodePrefs {
        self.changed_prefs.insert(id);
        self.saved_prefs.entry(id).or_default()
    }
    pub fn order_director_sources(&self, id: Id, sources: &mut [Id]) -> bool {
        let Some(order) = self.prefs_for(id).map(|p| &p.director_sources) else {
            return false;
        };
        if order.is_empty() || !sources.iter().any(|s| order.contains(s)) {
            return false;
        }
        sources.sort_by_key(|s| order.iter().position(|n| n == s).unwrap_or(usize::MAX));
        true
    }
    pub fn popover_open(&self) -> bool {
        self.popover.is_some()
    }
    pub fn close_popover(&mut self) {
        self.strength_open = false;
        self.drama_origin = None;
        self.character = Default::default();
        self.asset_card = Default::default();
        self.dialogue = Default::default();
        self.popover = None;
        self.model_search = TextEdit::new("");
        self.duration_edit = None;
        self.video_references_only = false;
    }
    pub fn toggle_popover(&mut self, which: NodePopover) {
        if self.popover == Some(which) {
            self.close_popover();
        } else {
            self.strength_open = false;
            self.drama_origin = None;
            self.popover = Some(which);
            self.model_search = TextEdit::new("");
            self.duration_edit = None;
            self.video_references_only = false;
        }
    }
}

pub(super) fn panel_backing(w: f32, h: f32) -> El {
    el().size(w, h)
        .absolute(0., 0.)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
}

impl Studio {
    pub(super) fn sync_text(&mut self) -> bool {
        let mut dirty = self.sync_shot_settings();
        dirty |= self.sync_story_prompt();
        // A completed job or a command can change the card between polls.
        // A stale editor must never overwrite a new, undoable document.
        if let Some(id) = self.draft.owner
            && let Some(node) = self.board.get(id)
            && node.kind == Kind::Text
            && node.prompt != self.draft.body_base
        {
            let value = node.prompt.clone();
            self.draft.body_base = value.clone();
            self.draft.input = TextEdit::new(value);
            self.draft.group = None;
            dirty = true;
        }
        if let Some(id) = self.draft.owner
            && self
                .session
                .board
                .get(id)
                .is_some_and(|n| n.prompt != self.draft.input.text)
        {
            match self
                .session
                .type_prompt(id, self.draft.input.text.clone(), self.draft.group)
            {
                Ok(revision) => {
                    // Clearing the last character must not hide a prompt under the caret.
                    if self.board.get(id).is_some_and(|n| self.ordinary_media(n)) {
                        self.draft.media_prompt = Some(true);
                    }
                    self.draft.body_base = self.draft.input.text.clone();
                    self.draft.group = Some(revision);
                    dirty = true;
                }
                Err(e) => {
                    self.session.jobs.note(e);
                    // Reject only the invalid edit, preserving the model, focus and modal.
                    let focused = self.draft.input.focused;
                    self.draft.input =
                        editor_for(&self.session.board, Some(id), &self.draft.body_base);
                    self.draft.input.focused = focused;
                    self.draft.input.set_caret(self.draft.input.text.len());
                    self.draft.group = None;
                    dirty = true;
                }
            }
        }
        if !self.draft.input.focused {
            self.draft.group = None;
        }
        let selection = self.current();
        if self.draft.owner != selection {
            self.draft.rebind(&self.session.board, selection);
            dirty = true;
        }
        if let Some(NodePopover::TextReference(source)) = self.draft.popover
            && selection.is_none_or(|id| !self.session.linked_texts(id).contains(&source))
        {
            self.draft.close_popover();
            dirty = true;
        }
        self.configure_prompt_input();
        dirty
    }

    pub(in crate::studio) fn configure_prompt_input(&mut self) {
        let multiline = self.draft.card.inline
            || self.draft.card.fullscreen
            || self.shell.work.stage == shell::Stage::Script
            || (self.shell.work.stage == shell::Stage::Shots && self.shell.work.storyboards)
            || self
                .draft
                .owner
                .and_then(|id| self.board.get(id))
                .is_some_and(|n| self.ordinary_media(n));
        self.draft.input.set_return_inserts_newline(multiline);
    }
    fn current(&self) -> Option<Id> {
        if self.session.selected.len() != 1 {
            return None;
        }
        self.session.selected.first().copied()
    }
    fn duplicate(&mut self, source: Id) {
        self.edit(paida_service::Operation::Duplicate(
            paida_service::operations::One { node_id: source },
        ));
    }
    /// A native picker may finish after cmd-tab, a file-open event, or a
    /// project switch. Node IDs have no meaning outside the initiating tab.
    fn accepts_picker(&mut self, source: &std::path::Path) -> bool {
        if self.session.root == source && !self.project_transition_pending() {
            return true;
        }
        self.session.jobs.note("项目已切换，本次未导入素材");
        false
    }
    pub(super) fn pick(&mut self, node: Option<Id>, tx: &mut Tx) {
        let source = self.session.root.clone();
        let options = FileDialogOptions {
            title: "将素材放入拍嗒画布".into(),
            ..Default::default()
        };
        tx.open_files(options, move |s: &mut Studio, result, tx| {
            if !s.accepts_picker(&source) {
                return;
            }
            match result {
                Ok(Some(files)) => {
                    s.import_paths(node, &files);
                    tx.wake_after(Duration::from_millis(50));
                }
                Ok(None) => {}
                Err(e) => s.session.jobs.note(format!("选择文件失败：{e}")),
            }
        });
    }
    pub(super) fn import_paths(&mut self, node: Option<Id>, paths: &[PathBuf]) {
        for file in paths {
            if let Err(err) = self.import_media(node, file.to_owned()) {
                self.session.jobs.note(err);
                break;
            }
        }
    }
    pub(super) fn download(&mut self, id: Id, tx: &mut Tx) {
        let Some(node) = self.session.board.get(id) else {
            return;
        };
        if node.kind == Kind::Audio {
            self.export_audio_file(id, tx);
            return;
        }
        let Some(source) = self
            .visible_clip(node)
            .map(|c| &c.file)
            .or(node.image.as_ref())
        else {
            return;
        };
        self.save_media_copy(self.session.root.join(source), tx);
    }

    pub(in crate::studio) fn download_main_take(&mut self, id: Id, tx: &mut Tx) {
        let Some(take) = self.board.get(id).and_then(|n| n.roll.main()) else {
            return;
        };
        self.save_media_copy(self.session.root.join(&take.file), tx);
    }

    fn save_media_copy(&self, source: std::path::PathBuf, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "导出当前素材".into(),
            ..Default::default()
        };
        tx.save_file(options, move |s: &mut Studio, result, _| {
            if let Ok(Some(mut path)) = result {
                if path.extension().is_none()
                    && let Some(ext) = source.extension()
                {
                    path.set_extension(ext);
                }
                if source == path || path.exists() {
                    s.session.jobs.note("目标已存在，请选择新的文件名");
                    return;
                }
                match std::fs::copy(&source, &path) {
                    Ok(_) => s.session.jobs.note("已导出当前版本"),
                    Err(e) => s.session.jobs.note(format!("导出未完成：{e}")),
                }
            }
        })
    }
}

/// Minimum lower edge to keep available for the selected shot on a short
/// canvas. Card actions use this same budget to avoid the attached editor.
pub(in crate::studio) fn drama_composer_reserve(kind: Kind) -> f32 {
    drama::FRAME_BOTTOM + if kind == Kind::Audio { 120. } else { 116. }
}

pub(super) fn inspector(s: &Studio, w: f32, h: f32, mut stage: El, headers: &[[f32; 4]]) -> El {
    // An incoming project edit can select a new node while a wire still owns
    // the gesture. A prompt above it must not cover the reconnect handles.
    if s.moving_nodes()
        || s.editor.marquee.is_some()
        || s.editor.selected_link.is_some()
        || s.editor.wire.is_some()
    {
        return stage;
    }
    if matches!(
        s.draft.popover,
        Some(NodePopover::AssetCard | NodePopover::Dialogue)
    ) {
        let top_safe = if s.shell.enabled { 96. } else { 12. };
        let left_safe = if s.shell.enabled {
            s.shell.left(w) + 16.
        } else {
            12.
        };
        let bounds = [left_safe, top_safe, w - 12., h - 12.];
        let sheet = if s.draft.popover == Some(NodePopover::Dialogue) {
            drama::dialogue_sheet(s, bounds)
        } else {
            drama::asset_card_sheet(s, bounds)
        };
        return stage.child(popovers::dismiss(w, h)).child(sheet);
    }
    if s.session.selected.len() >= 2 {
        return multi::toolbar(s, w, h, stage);
    }
    let Some(id) = s.current() else {
        return stage;
    };
    let Some(n) = s.session.board.get(id) else {
        return stage;
    };
    let storyboard = s.drama_canvas() && n.role() == crate::canvas::AssetRole::Storyboard;
    let empty_script = s.drama_canvas()
        && n.role() == crate::canvas::AssetRole::Script
        && n.prompt.trim().is_empty()
        && s.draft.media_prompt != Some(true);
    if (n.kind == Kind::Timeline || storyboard || empty_script)
        && s.draft.popover == Some(NodePopover::InputPort)
    {
        let [x, y] = s.location(id);
        return popovers::overlay(
            s,
            n,
            x,
            y,
            [x, y],
            n.size[1] * s.board.view.zoom,
            w,
            h,
            stage,
        );
    }
    if storyboard {
        return s.storyboard_inspector(n, w, h, stage);
    }
    if empty_script {
        return stage;
    }
    if n.kind == Kind::Timeline || (n.kind == Kind::Stage3D && !s.drama_canvas()) {
        return stage;
    }
    let drama_panel = drama::panel_enabled(s, n);
    let [x, y] = s.location(id);
    let zoom = s.session.board.view.zoom;
    let nw = n.size[0] * zoom;
    let nh = n.size[1] * zoom;
    let header = if s.shell.enabled {
        tone::metrics::TITLE_BAR + tone::metrics::ROW + tone::space::SM
    } else {
        0.
    };
    if x + nw <= s.shell.left(w) || x > w || y + nh < header || y > h || nw < 14. {
        return stage;
    }
    let cx = x + nw / 2.;
    let pending_count = s.session.jobs.pending_count(id);
    let recoverable_count = s.session.jobs.recoverable_for(id).len();
    let show_video_takes =
        n.kind == Kind::Video && (!n.roll.is_empty() || pending_count > 0 || recoverable_count > 0);
    let media = s.ordinary_media(n);
    let open = !media || s.media_prompt_open(n);
    let media_bar =
        media.then(|| media_tools::MediaBar::for_node(n, open, pending_count, recoverable_count));
    let natural_width = if let Some(bar) = &media_bar {
        bar.width(false)
    } else if n.camera().is_some() {
        266.
    } else if n.image.is_some() {
        464.
    } else if n.kind == Kind::Text {
        tone::metrics::WRITING_BAR
    } else if n.kind == Kind::Audio {
        let base = if n.audio.is_some() { 362. } else { 228. };
        if pending_count > 0 { base + 96. } else { base }
    } else if n.roll.is_empty() && n.image.is_none() {
        if show_video_takes { 332. } else { 228. }
    } else if show_video_takes {
        436.
    } else {
        298.
    };
    let left = s.shell.left(w);
    let lane = placement::Lane::for_node(s, w, h, cx);
    // Keep a short-window toolbar out of the floating asset library button.
    let toolbar_lane = if s.drama_canvas() && y < 228. && lane.width() > 410. {
        placement::Lane {
            left: lane.left + 84.,
            ..lane
        }
    } else {
        lane
    };
    let video_outline = if drama_panel && n.kind == Kind::Video {
        drama::VIDEO_OUTLINE
    } else {
        0.
    };
    let toolbar_clearance = tone::metrics::COMMAND + drama::BAR_GAP + video_outline;
    let top_limited = s.drama_canvas() && y < toolbar_clearance + 104.;
    let drama_tools =
        (s.drama_canvas() && n.camera().is_none() && n.kind != Kind::Text).then(|| {
            drama::Toolbar::new(
                n,
                open,
                pending_count > 0 || recoverable_count > 0,
                if top_limited {
                    (nw - 132.).clamp(260., 348.).min(toolbar_lane.width())
                } else {
                    toolbar_lane.width()
                },
            )
        });
    let compact_tools = lane.width() < natural_width;
    let drama_text = drama_panel && n.kind == Kind::Text;
    let tools_width = if drama_text {
        drama::writing_width(toolbar_lane.width())
    } else if let Some(bar) = &drama_tools {
        bar.width()
    } else if let Some(bar) = &media_bar {
        bar.width(compact_tools)
    } else if compact_tools {
        natural_width.min(304.).min(lane.width())
    } else {
        natural_width
    };
    let bar_max = lane.right - tools_width;
    let bar_min = toolbar_lane.left.min(bar_max);
    let bar_left = (cx - tools_width * 0.5).clamp(bar_min, bar_max);
    let production = s.shell.work.stage == shell::Stage::Assets;
    let [vx, vy, vw, _] = super::controls::view_controls_rect(left, h);
    let [dock_w, dock_h] = tone::metrics::DOCK;
    let [ideal_w, ideal_h] = if drama_panel && n.role() == crate::canvas::AssetRole::Character {
        [752., drama::PROMPT_HEIGHT + 52.]
    } else if drama_panel {
        match n.kind {
            Kind::Text | Kind::Audio => [800., 142.],
            Kind::Stage3D => [800., 230.],
            _ => [drama::PROMPT_WIDTH, drama::PROMPT_HEIGHT],
        }
    } else if s.shell.enabled {
        tone::metrics::NODE_PROMPT
    } else {
        [nw.clamp(436., 620.), 164.]
    };
    let top = if s.shell.enabled { 100. } else { 12. };
    let base_left = lane.left;
    let safe_right = lane.right;
    let width = lane.width();
    let pw = ideal_w.min(width);
    let px = (cx - 0.5 * pw).clamp(base_left, (safe_right - pw).max(base_left));
    let mut floor = h - tone::space::XS;
    if drama_panel {
        floor = h - drama::FRAME_BOTTOM;
    } else if production {
        floor = h - 68.;
    } else {
        if px < vx + vw + tone::space::XS {
            floor = floor.min(vy - tone::space::XS);
        }
        if s.shell.enabled && !s.shell.work.assistant && px + pw > w - dock_w - tone::space::XL {
            floor = floor.min(h - dock_h - tone::space::XL);
        }
    }
    let (minimum, desired) = match n.kind {
        Kind::Audio => (120., if drama_panel { ideal_h } else { 136. }),
        _ if drama_panel => (124., ideal_h),
        _ if production => (138., 164.),
        _ => (108., ideal_h),
    };
    let plain_writing = s.shell.enabled && !drama_panel && n.kind == Kind::Text;
    let mut lower_edge = y + nh + video_outline;
    let mut playback_height = 64.;
    let mut toolbar_height = tone::metrics::COMMAND;
    let (bar_x, bar_y) = if top_limited && drama_panel && y >= 140. {
        // A short canvas cannot reserve 80pt for tools. Keep the controls
        // above the title and the corner actions, with a smaller vertical
        // inset when necessary. Width still considers the assets shortcut.
        let title = (tone::space::LG + tone::space::XS) * zoom.clamp(0.65, 1.18);
        let bottom = y - title - tone::space::HAIR;
        toolbar_height = (bottom - 96.).clamp(tone::space::LG, tone::metrics::COMMAND);
        (bar_left, (bottom - toolbar_height).max(94.))
    } else if (drama_panel || drama_tools.is_some()) && y >= toolbar_clearance + 104. {
        (bar_left, y - toolbar_clearance)
    } else if media {
        let mut overlays = if n.kind == Kind::Video && !n.roll.is_empty() {
            super::movie::card_overlays(nw, nh, n.roll.len())
        } else {
            (None, 0.)
        };
        if nw > 154.
            && (s.session.jobs.waiting(n.id)
                || s.session.jobs.latest_failed_generation(n.id).is_some()
                || !s.session.jobs.recoverable_for(n.id).is_empty())
        {
            let bw = (nw - 20.).clamp(124., 188.);
            overlays.0 = Some(match overlays.0 {
                Some([dx, dy, ow, oh]) => [dx.min(10.), dy.min(10.), ow.max(bw), oh.max(28.)],
                None => [10., 10., bw, 28.],
            });
        }
        playback_height = overlays.1;
        let pos = lane.media_tools([x, y, nw, nh], bar_left, tools_width, overlays);
        lower_edge = lower_edge.max(pos[1] + tone::metrics::COMMAND);
        (pos[0], pos[1])
    } else if plain_writing {
        // A text card is editable edge to edge. Never float controls on top
        // of its first line. If the director takes up both sides, reserve
        // space for the bar just before the lower instruction editor.
        let [bx, by] = lane
            .above_or_beside([x, y, nw, nh], bar_left, tools_width)
            .unwrap_or_else(|| {
                let latest = floor - minimum - tone::space::SM - tone::metrics::COMMAND;
                [
                    bar_left,
                    (lower_edge + tone::space::SM).min(latest).max(top),
                ]
            });
        lower_edge = lower_edge.max(by + tone::metrics::COMMAND);
        (bx, by)
    } else if s.shell.enabled && y < 164. {
        edge_tools(n, [x, y, nw, nh], tools_width, bar_left, bar_min, bar_max)
    } else if y >= 140. || (bar_left >= 321. && y > 84.) {
        (bar_left, y - 72.)
    } else {
        (bar_left.max(321.).min(w - tools_width - 12.), 14.)
    };
    let [bar_x, bar_y] = if drama_panel {
        toolbar_lane.clear_drama_titles(s, id, [bar_x, bar_y], tools_width, [x, y, nw, nh], headers)
    } else {
        toolbar_lane.clear_titles([bar_x, bar_y], tools_width, [x, y, nw, nh], headers)
    };
    if popovers::keep_tools_live(s, n) {
        stage = stage.child(popovers::dismiss(w, h));
    }
    if !s.draft.expanded
        && s.session.jobs.text_task(n.id).is_none()
        && (drama_panel
            || drama_tools.is_some()
            || !s.draft.popover_open()
            || s.draft.popover == Some(NodePopover::Paper))
    {
        let bar = if drama_text {
            drama::writing_toolbar(s, n, bar_x, bar_y, tools_width, toolbar_height)
        } else if let Some(tools) = &drama_tools {
            tools.render(s, id, bar_x, bar_y, toolbar_height)
        } else if n.kind == Kind::Text {
            writing::toolbar(s, n, bar_x, bar_y)
        } else if let Some(bar) = &media_bar {
            bar.build(compact_tools, bar_x, bar_y)
        } else {
            el().size(tools_width, tone::metrics::COMMAND)
                .center()
                .absolute(bar_x, bar_y)
                .child(actions::tools(
                    compact_tools,
                    n,
                    pending_count,
                    recoverable_count,
                ))
        };
        stage = stage.child(bar);
    }
    if n.camera().is_some() || !open {
        if matches!(
            s.draft.popover,
            Some(NodePopover::InputPort | NodePopover::Drama(_))
        ) {
            return popovers::overlay(s, n, x, y, [bar_x, bar_y], nh, w, h, stage);
        }
        return stage;
    }
    // Follow the Studio 05 placement rule. Use the space above the tools
    // when a bottom-clamped editor would cover the selected card's controls.
    let below = floor - lower_edge;
    let upper_edge = bar_y.min(floor);
    let above = upper_edge - top;
    // Even when a video is viewed without the desktop shell, the composer
    // must not cover the playback target on a partly offscreen portrait.
    let protect_video = n.kind == Kind::Video && !n.roll.is_empty();
    let normal_gap = if drama_panel { drama::CARD_GAP } else { 18. };
    let place_above = (s.shell.enabled || protect_video)
        && (!plain_writing || bar_y < y)
        && below < desired + normal_gap
        && above >= minimum + 10.
        && above > below;
    let room = if place_above { above } else { below };
    let compact = room < desired + normal_gap;
    let min_drama_height = drama_composer_reserve(n.kind) - drama::FRAME_BOTTOM;
    let ph = match n.kind {
        Kind::Audio if drama_panel => (room - normal_gap).floor().clamp(min_drama_height, ideal_h),
        Kind::Audio if compact => 120.,
        Kind::Audio => 136.,
        _ if drama_panel => (room - normal_gap).floor().clamp(min_drama_height, ideal_h),
        _ if production && compact => 138.,
        _ if production => 164.,
        _ if compact => (room - 10.).floor().clamp(108., 164.),
        _ if media => media::prompt_height(&s.draft.input.text, pw, room - 18.),
        _ => ideal_h,
    };
    let gap = if compact { 10. } else { normal_gap };
    let mut py = if place_above {
        upper_edge - ph - gap
    } else {
        (lower_edge + gap).min(floor - ph).max(top)
    };
    if s.shell.enabled
        && n.kind == Kind::Video
        && !n.roll.is_empty()
        && py < y + nh
        && py + ph > y + nh - playback_height
    {
        // In a short window, both margins can be too small. Keep the
        // playback strip reachable when the card itself has enough room.
        let inside = y + nh - playback_height - tone::space::XXS - ph;
        if inside >= (y + 48.).max(top) {
            py = inside;
        }
    }
    let (px, py, pw, ph, compact) = if s.draft.expanded {
        let pw = width.min(if drama_panel {
            drama::PROMPT_WIDTH
        } else {
            824.
        });
        let ph = (vy - top - tone::space::XL).clamp(186., 540.);
        let bx = base_left + (width - pw) * 0.5;
        let by = top + (vy - top - ph) * 0.5;
        stage = stage.child(
            el().key("dismiss-expanded-prompt")
                .size(w, h)
                .absolute(0., 0.)
                .fill(c(tone::SCRIM).alpha(0.36))
                .on_wheel_any(|_, _| true)
                .on_magnify(|_: &mut Studio, _, _| true)
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.draft.expanded = false;
                    tx.blur();
                    tx.instant();
                }),
        );
        (bx, by, pw, ph, false)
    } else {
        (px, py, pw, ph, compact)
    };
    // If the writing instruction cannot fit above or below a regular text
    // card, keep the active document readable down to its last line. The
    // separate prompt (and its draft) returns on blur without moving the view.
    if plain_writing
        && s.draft.card.inline
        && !s.draft.expanded
        && !s.draft.popover_open()
        && px < x + nw
        && px + pw > x
        && py < y + nh
        && py + ph > y
    {
        return stage;
    }
    let composer = [px, py, pw, ph];
    let mut stop_in_panel = false;
    if s.separate_instruction(n)
        && let Some(task) = s.session.jobs.text_task(id)
    {
        // Place only one active stop action. Keep it reachable after panning,
        // expanding the editor or docking the assistant over the selected card.
        let safe = [lane.left, top, lane.right, floor];
        if !s.draft.expanded
            && let Some(button) = text_card::selected_stop(s, task, [x, y, nw, nh], composer, safe)
        {
            stage = stage.child(button);
        } else {
            stop_in_panel = true;
        }
    }
    let panel = composer::build_panel(s, n, composer, compact, stop_in_panel);
    let stage = stage.child(panel);
    popovers::overlay(s, n, px, py, [bar_x, bar_y], ph, w, h, stage)
}

/// Below the top rail the tools may share a row with the movie's version
/// button. Reserve its full hit target, even when the panel is pinned.
fn edge_tools(
    n: &Node,
    [x, y, w, h]: [f32; 4],
    width: f32,
    left: f32,
    min: f32,
    max: f32,
) -> (f32, f32) {
    use tone::{metrics, space};
    let top = if y < 156. {
        (y + space::XS).max(96.)
    } else {
        96.
    };
    if n.kind != Kind::Video || n.roll.len() < 2 || w < 135. || h < 84. {
        return (left, top);
    }
    let right = x + w - metrics::VIDEO_TAKES_INSET;
    let button_left = right - metrics::VIDEO_TAKES_WIDTH;
    let button_top = y + metrics::VIDEO_TAKES_INSET;
    let below = button_top + metrics::HIT + space::XS;
    if top + metrics::COMMAND <= button_top
        || top >= below
        || left + width <= button_left
        || left >= right
    {
        return (left, top);
    }
    let before = button_left - width - space::XS;
    let after = right + space::XS;
    if before >= min {
        (before, top)
    } else if after <= max {
        (after, top)
    } else {
        (left, below)
    }
}

pub(super) fn notice(s: &Studio, w: f32, h: f32, root: El) -> El {
    let msg = if let Some(ref error) = s.session.storage.error {
        error.as_str()
    } else if s.session.jobs.has_work_outside_canvas_generation()
        || s.session.jobs.changed.elapsed() < Duration::from_secs(6)
    {
        &s.session.jobs.message
    } else {
        ""
    };
    if msg.is_empty() {
        return root;
    }
    let in_assets = s.shell.enabled
        && s.shell.work.stage.in_assets()
        && !s.shell.home_visible
        && s.gen_ui.page().is_none();
    let left = if in_assets { s.shell.left(w) } else { 0. };
    let xroom = (w - left).max(240.);
    let max = (msg.chars().count() as f32 * tone::font::CONTROL + 68.).clamp(
        228.,
        (xroom - 48.)
            .clamp(232., 620.)
            .min((w - 420.).clamp(320., 620.)),
    );
    let y = if in_assets { h - 112. } else { h - 68. };
    root.child(
        row()
            .key("toast")
            .absolute((w + left - max) * 0.5, y)
            .size(max, 40.)
            .center()
            .fill(c(tone::MENU))
            .border(tone::space::HAIR, c(tone::EDGE_STRONG))
            .radius(tone::radius::MENU)
            .padding(10.)
            .child(label(msg, tone::font::BODY, tone::LABEL.active).truncate()),
    )
}
