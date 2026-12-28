//! The editor and external tools commit the same short transactions here.
//! Gestures stay local to their view until commit. History contains deltas,
//! never decoded frames or full project snapshots.
use crate::{
    canvas::{AssetRole, Board, Frame, Group, Id, Kind, Node, NodeTag, Point, TextPaper},
    jobs::Jobs,
    project::{self, Project},
    storage::Storage,
};
use std::{collections::BTreeMap, io, path::PathBuf, sync::Arc};

mod canvases;
mod copy;
pub use copy::CanvasCopy;
mod history;
mod ops;
pub use ops::CloneResult;

pub type Wake = Arc<dyn Fn() + Send + Sync>;
pub type Result<T> = std::result::Result<T, String>;

pub struct Session {
    pub board: Board,
    pub root: PathBuf,
    /// Supplied by the host. Never serialized or set by a command.
    pub copy_library: Option<PathBuf>,
    pub selected: Vec<Id>,
    pub storage: Storage,
    pub jobs: Jobs,
    pub services: crate::generation::Catalogue,
    pub(crate) reference_cache: crate::render::probe::ReferenceCache,
    pub(crate) uploads: BTreeMap<Id, crate::transfer::Upload>,
    pub(crate) upload_positions: BTreeMap<Id, Point>,
    pub revision: u64,
    pub dirty: bool,
    pub wake: Option<Wake>,
    pub viewport: Frame,
    pub(crate) director: crate::director::Director,
    histories: BTreeMap<Id, canvases::CanvasHistory>,
    collecting: bool,
    undo: Vec<Change>,
    redo: Vec<Change>,
}

pub(crate) enum Change {
    Title(Option<String>),
    CanvasName(String),
    Cut(Vec<Id>),
    Move(Vec<(Id, Point)>),
    Resize(Id, Point, Point),
    Restore(Vec<Node>, Vec<(Id, Id)>),
    Remove(Vec<Id>),
    Link(Id, Id, bool),
    Main(Id, u64),
    Replace(Box<Node>),
    StageScene(
        Id,
        Box<paida_stage3d::StageScene>,
        Box<crate::stage::StageRef>,
    ),
    Text(Id, NodeFields),
    GroupState(Vec<(Id, Option<Group>)>),
    ContinuityPack(Id, Option<Box<crate::continuity::ContinuityPack>>),
    Dialogue(Id, Option<Box<crate::dialogue::DialogueTrack>>),
    Group(Vec<Change>),
}

pub(crate) struct NodeFields {
    title: String,
    prompt: String,
    asset_role: Option<AssetRole>,
    asset_card: Option<Box<crate::continuity::AssetCard>>,
    paper: TextPaper,
    tag: NodeTag,
    shot: Option<Box<crate::render::ShotSettings>>,
}

impl Default for Session {
    fn default() -> Self {
        Self::empty(Board::default(), PathBuf::new())
    }
}

impl Session {
    pub fn preview(board: Board, root: PathBuf) -> Self {
        let mut session = Self::empty(board, root);
        session.services = crate::generation::Catalogue::read();
        session
    }

    fn empty(board: Board, root: PathBuf) -> Self {
        Self {
            jobs: Jobs::new(board.active_canvas_id()),
            board,
            root,
            copy_library: None,
            selected: vec![],
            storage: Storage::default(),
            histories: BTreeMap::new(),
            services: Default::default(),
            reference_cache: Default::default(),
            uploads: Default::default(),
            upload_positions: Default::default(),
            revision: project::uid(),
            dirty: false,
            wake: None,
            viewport: Frame::full([1360., 850.]),
            director: Default::default(),
            collecting: false,
            undo: vec![],
            redo: vec![],
        }
    }
    pub fn open(dir: PathBuf) -> io::Result<Self> {
        let project = Project::open(dir)?;
        let board = project.load()?.unwrap_or_default();
        let mut session = Self::preview(board, project.root.clone());
        session.storage.project = Some(Arc::new(project));
        session.load_journal_for_project();
        Ok(session)
    }
    /// Reserve a fresh directory without touching an existing project, file
    /// or symlink. The empty canvas is durable even before the first edit.
    pub fn create_in(parent: &std::path::Path) -> io::Result<Self> {
        Self::create_project(parent, crate::canvas::ProjectKind::Canvas)
    }

    pub fn create_project(
        parent: &std::path::Path,
        kind: crate::canvas::ProjectKind,
    ) -> io::Result<Self> {
        std::fs::create_dir_all(parent)?;
        for index in 1..=10000 {
            let dir = parent.join(if index == 1 {
                "未命名项目".to_owned()
            } else {
                format!("未命名项目 {index}")
            });
            match std::fs::create_dir(&dir) {
                Ok(()) => {
                    let mut session = Self::open(dir)?;
                    session.board.kind = Some(kind);
                    session.flush()?;
                    return Ok(session);
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "请另选一个项目目录",
        ))
    }

    pub fn rename_project(&mut self, name: &str) -> Result<()> {
        let title = project::validate_title(name)?;
        if self.board.project_title.as_deref() != Some(title) {
            self.discard_inactive_project_titles();
            let previous = self.board.project_title.replace(title.to_owned());
            self.record(Change::Title(previous));
        }
        Ok(())
    }

    pub fn changed(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub(crate) fn record(&mut self, change: Change) {
        // A failed graph transaction must leave other canvases' histories
        // untouched. Invalidate old project-wide orders only at commit.
        if !self.collecting && change.contains_cut() {
            self.invalidate_other_cuts();
        }
        if !self.collecting && change.contains_continuity_pack() {
            self.invalidate_other_continuity_packs();
        }
        self.changed();
        self.redo.clear();
        self.undo.push(change);
        if !self.collecting && self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }
    pub(super) fn apply(&mut self, change: Change) -> Change {
        match change {
            Change::CanvasName(name) => Change::CanvasName(self.board.change_canvas_name(name)),
            Change::Cut(order) => Change::Cut(std::mem::replace(&mut self.board.cut, order)),
            Change::Title(name) => {
                Change::Title(std::mem::replace(&mut self.board.project_title, name))
            }
            Change::Move(mut entries) => {
                for (id, point) in &mut entries {
                    if let Some(node) = self.board.get(*id) {
                        let mut moved = node.clone();
                        std::mem::swap(&mut moved.pos, point);
                        self.board.put(moved);
                    }
                }
                Change::Move(entries)
            }
            Change::Resize(id, mut position, mut size) => {
                if let Some(node) = self.board.get(id) {
                    let mut changed = node.clone();
                    std::mem::swap(&mut changed.pos, &mut position);
                    std::mem::swap(&mut changed.size, &mut size);
                    self.board.put(changed);
                }
                Change::Resize(id, position, size)
            }
            Change::Remove(ids) => {
                let wires = self
                    .board
                    .stored_touching(&ids.iter().copied().collect())
                    .collect();
                let nodes = ids.iter().filter_map(|id| self.board.remove(*id)).collect();
                self.selected.retain(|id| !ids.contains(id));
                Change::Restore(nodes, wires)
            }
            Change::Restore(nodes, wires) => {
                let mut ids = Vec::new();
                for node in nodes {
                    ids.push(node.id);
                    self.board.put(node);
                }
                for (a, b) in wires {
                    self.board.connect(a, b);
                }
                self.selected = ids.clone();
                Change::Remove(ids)
            }
            Change::Link(a, b, on) => {
                if on {
                    self.board.connect(a, b);
                } else {
                    self.board.disconnect(a, b);
                }
                Change::Link(a, b, !on)
            }
            Change::Main(id, take) => {
                let old = self
                    .board
                    .nodes
                    .get_mut(&id)
                    .and_then(|n| {
                        let before = n.roll.main()?.id;
                        n.roll.choose(take);
                        Some(before)
                    })
                    .unwrap_or(take);
                Change::Main(id, old)
            }
            Change::Replace(mut before) => {
                if let Some(now) = self.board.get(before.id).cloned() {
                    self.board.put(*before);
                    before = Box::new(now);
                }
                Change::Replace(before)
            }
            Change::StageScene(id, scene, mut stage_ref) => {
                // The corresponding file was exchanged before replay began.
                if let Some(node) = self.board.nodes.get_mut(&id)
                    && let Some(current) = &mut node.stage
                {
                    std::mem::swap(current, &mut stage_ref);
                }
                Change::StageScene(id, scene, stage_ref)
            }
            Change::Text(id, mut fields) => {
                if let Some(n) = self.board.nodes.get_mut(&id) {
                    std::mem::swap(&mut n.title, &mut fields.title);
                    std::mem::swap(&mut n.prompt, &mut fields.prompt);
                    std::mem::swap(&mut n.asset_role, &mut fields.asset_role);
                    std::mem::swap(&mut n.asset_card, &mut fields.asset_card);
                    std::mem::swap(&mut n.paper, &mut fields.paper);
                    std::mem::swap(&mut n.tag, &mut fields.tag);
                    std::mem::swap(&mut n.shot, &mut fields.shot);
                }
                Change::Text(id, fields)
            }
            Change::ContinuityPack(id, mut state) => {
                let prev = match state.take() {
                    Some(pack) => self.board.continuity_packs.insert(id, *pack).map(Box::new),
                    None => self.board.continuity_packs.remove(&id).map(Box::new),
                };
                Change::ContinuityPack(id, prev)
            }
            Change::Dialogue(id, mut state) => {
                if let Some(n) = self.board.nodes.get_mut(&id) {
                    std::mem::swap(&mut n.dialogue, &mut state);
                }
                Change::Dialogue(id, state)
            }
            Change::GroupState(mut entries) => {
                for (gid, state) in &mut entries {
                    let prev = match state.take() {
                        Some(group) => self.board.groups.insert(*gid, group),
                        None => self.board.groups.remove(gid),
                    };
                    *state = prev;
                }
                entries.reverse();
                Change::GroupState(entries)
            }
            Change::Group(group) => {
                Change::Group(group.into_iter().rev().map(|c| self.apply(c)).collect())
            }
        }
    }
    /// Roll back invalid commands in reverse order without cloning the graph.
    /// Only synchronous, reversible graph operations are accepted here.
    pub fn transaction<T>(&mut self, edit: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let (history, redo, selection, revision, dirty) = (
            std::mem::take(&mut self.undo),
            std::mem::take(&mut self.redo),
            self.selected.clone(),
            self.revision,
            self.dirty,
        );
        let cursor = self.board.cursor();
        let collecting = std::mem::replace(&mut self.collecting, true);
        let result = edit(self);
        self.collecting = collecting;
        let changes = std::mem::replace(&mut self.undo, history);
        self.redo = redo;
        self.revision = revision;
        self.dirty = dirty;
        if result.is_ok() {
            if !changes.is_empty() {
                self.record(Change::Group(changes));
            }
        } else {
            let mut rollback = Change::Group(changes);
            if let Err(err) = rollback.exchange_scenes(&self.root) {
                self.record(rollback);
                return Err(err);
            }
            self.apply(rollback);
            self.selected = selection;
            self.board.restore_cursor(cursor);
        }
        result
    }
    pub fn node(&self, id: Id) -> Result<&Node> {
        self.board.get(id).ok_or_else(|| format!("找不到节点 {id}"))
    }
    /// Initial card size on a short-drama canvas. Imported media and existing
    /// layouts keep their stored size. Use this for placement and persistence.
    pub fn creative_size(&self, kind: Kind, role: Option<AssetRole>) -> Point {
        if self.board.project_kind() != crate::canvas::ProjectKind::Drama {
            return kind.default_size();
        }
        match (kind, role) {
            (Kind::Image, Some(AssetRole::Character)) => [472., 406.],
            (Kind::Image, Some(AssetRole::Prop)) | (Kind::Audio, _) => [360., 360.],
            (Kind::Image, Some(AssetRole::Scene)) => [392., 456.],
            (Kind::Video | Kind::Image, _) => [568., 320.],
            (Kind::Stage3D, _) => [420., 320.],
            (Kind::Text, Some(AssetRole::Script)) => [480., 320.],
            (Kind::Text, Some(AssetRole::Storyboard)) => [1200., 680.],
            (Kind::Text, _) => [360., 270.],
            _ => kind.default_size(),
        }
    }
    /// In a drama, the role card has a stable header/footer and a media
    /// viewport. Only regular-canvas cards resize to the media dimensions.
    pub(crate) fn keep_drama_card_size(&self) -> bool {
        self.board.project_kind() == crate::canvas::ProjectKind::Drama
    }
    pub fn centered_placement(&self, kind: Kind, p: Point, name: &str) -> (Point, String) {
        let id = self.board.cursor() + 1;
        (
            self.centered_slot(self.creative_size(kind, None), p),
            format!("{name} {id:02}"),
        )
    }
    pub fn blank_placement(&self, kind: Kind, p: Point, name: &str) -> (Point, String) {
        let id = self.board.cursor() + 1;
        (
            self.centered_slot(
                if self.board.project_kind() == crate::canvas::ProjectKind::Drama {
                    self.creative_size(kind, None)
                } else {
                    kind.blank_size()
                },
                p,
            ),
            if kind == Kind::Timeline {
                name.into()
            } else {
                format!("{name} {id}")
            },
        )
    }
    pub fn centered_slot(&self, [width, height]: Point, p: Point) -> Point {
        let base = [p[0] - width * 0.5, p[1] - height * 0.5];
        self.non_overlapping_slot(base, [width, height])
    }
    fn non_overlapping_slot(&self, base: Point, size: Point) -> Point {
        // Reserve clear space for node header above, ports on left/right, and
        // visual breathing room between adjacent cards.
        const PAD_X: f32 = 44.;
        const PAD_Y: f32 = 72.;
        let collides = |cand: Point| -> bool {
            self.board.nodes.values().any(|n| {
                cand[0] < n.pos[0] + n.size[0] + PAD_X
                    && cand[0] + size[0] + PAD_X > n.pos[0]
                    && cand[1] < n.pos[1] + n.size[1] + PAD_Y
                    && cand[1] + size[1] + PAD_Y > n.pos[1]
            })
        };
        if !collides(base) {
            return base;
        }
        let step_x = (size[0] + PAD_X).max(280.);
        let step_y = (size[1] + PAD_Y).max(220.);
        // Search outward rings in reading order (right, down, left, up) so
        // newly created nodes fan out cleanly inside or near the viewport.
        for ring in 1..=8_i32 {
            let mut offsets = Vec::new();
            for dx in -ring..=ring {
                for dy in -ring..=ring {
                    if dx.abs().max(dy.abs()) == ring {
                        offsets.push((dx, dy));
                    }
                }
            }
            offsets.sort_by_key(|&(dx, dy)| {
                let dir_bias = if dx > 0 && dy == 0 {
                    0
                } else if dx == 0 && dy > 0 {
                    1
                } else if dx > 0 && dy > 0 {
                    2
                } else if dx < 0 && dy == 0 {
                    3
                } else if dx == 0 && dy < 0 {
                    4
                } else {
                    5
                };
                (dir_bias, dy.abs() * 2 + dx.abs())
            });
            for (dx, dy) in offsets {
                let cand = [base[0] + dx as f32 * step_x, base[1] + dy as f32 * step_y];
                if !collides(cand) {
                    return cand;
                }
            }
        }
        // Fallback: place cleanly to the right of the rightmost existing node.
        let right = self
            .board
            .nodes
            .values()
            .map(|n| n.pos[0] + n.size[0])
            .fold(base[0], f32::max);
        [right + PAD_X, base[1]]
    }
    pub fn create_centered(&mut self, kind: Kind, p: Point, name: &str) -> Result<Id> {
        let (pos, title) = self.centered_placement(kind, p, name);
        self.create(kind, pos, &title, "")
    }
    pub fn create(&mut self, kind: Kind, pos: Point, title: &str, prompt: &str) -> Result<Id> {
        self.create_with_role(kind, pos, title, prompt, None)
    }
    pub fn create_with_role(
        &mut self,
        kind: Kind,
        pos: Point,
        title: &str,
        prompt: &str,
        asset_role: Option<AssetRole>,
    ) -> Result<Id> {
        if kind == Kind::Stage3D {
            if let Some(role) = asset_role {
                role.validate(kind)?;
            }
            return self.stage_create(pos, Some(title), None);
        }
        if kind == Kind::Timeline && self.board.project_kind() != crate::canvas::ProjectKind::Drama
        {
            return Err("多轨剪辑器仅用于短剧项目".into());
        }
        self.create_sized(
            kind,
            pos,
            title,
            prompt,
            asset_role,
            self.creative_size(kind, asset_role),
        )
    }
    pub fn create_writing_card(
        &mut self,
        pos: Point,
        title: &str,
        prompt: &str,
        asset_role: Option<AssetRole>,
    ) -> Result<Id> {
        self.create_sized(
            Kind::Text,
            pos,
            title,
            prompt,
            asset_role,
            if self.board.project_kind() == crate::canvas::ProjectKind::Drama {
                self.creative_size(Kind::Text, asset_role)
            } else {
                Kind::Text.blank_size()
            },
        )
    }
    pub(crate) fn create_sized(
        &mut self,
        kind: Kind,
        pos: Point,
        title: &str,
        prompt: &str,
        asset_role: Option<AssetRole>,
        size: Point,
    ) -> Result<Id> {
        if !valid(pos) || title.len() > 512 || prompt.len() > 32768 {
            return Err("节点位置或文字超出范围".into());
        }
        if let Some(role) = asset_role {
            role.validate(kind)?;
        }
        let id = self.board.add_sized(kind, pos, title, size);
        let node = self.board.nodes.get_mut(&id).unwrap();
        node.prompt = prompt.to_owned();
        node.asset_role = asset_role;
        self.selected = vec![id];
        self.record(Change::Remove(vec![id]));
        Ok(id)
    }
    pub fn edit_text(
        &mut self,
        id: Id,
        title: Option<String>,
        prompt: Option<String>,
    ) -> Result<()> {
        self.edit_text_with_role(id, title, prompt, None)
    }
    pub fn edit_text_with_role(
        &mut self,
        id: Id,
        title: Option<String>,
        prompt: Option<String>,
        asset_role: Option<AssetRole>,
    ) -> Result<()> {
        self.update_node(id, title, prompt, asset_role, None, None)
    }
    pub fn update_node(
        &mut self,
        id: Id,
        title: Option<String>,
        prompt: Option<String>,
        asset_role: Option<AssetRole>,
        paper: Option<TextPaper>,
        tag: Option<NodeTag>,
    ) -> Result<()> {
        self.update_node_with_shot(id, title, prompt, asset_role, paper, tag, None)
    }

    /// The desktop and node_update both use this single undoable edit.
    /// None leaves a draft untouched. An empty draft removes the selection.
    #[allow(clippy::too_many_arguments)]
    pub fn update_node_with_shot(
        &mut self,
        id: Id,
        title: Option<String>,
        prompt: Option<String>,
        asset_role: Option<AssetRole>,
        paper: Option<TextPaper>,
        tag: Option<NodeTag>,
        shot: Option<crate::render::ShotSettings>,
    ) -> Result<()> {
        self.update_node_full(id, title, prompt, asset_role, paper, tag, shot, None)
    }

    /// Extended single undoable node edit supporting `asset_card` (`None` keeps
    /// existing, `Some(None)` clears, `Some(Some(card))` replaces after checks).
    #[allow(clippy::too_many_arguments)]
    pub fn update_node_full(
        &mut self,
        id: Id,
        title: Option<String>,
        prompt: Option<String>,
        asset_role: Option<AssetRole>,
        paper: Option<TextPaper>,
        tag: Option<NodeTag>,
        shot: Option<crate::render::ShotSettings>,
        asset_card: Option<Option<crate::continuity::AssetCard>>,
    ) -> Result<()> {
        if let Some(draft) = &shot {
            draft.validate(self.node(id)?.kind)?;
        }
        if title.as_ref().is_some_and(|v| v.len() > 512)
            || prompt.as_ref().is_some_and(|v| v.len() > 32768)
        {
            return Err("文字过长".into());
        }
        let n = self.node(id)?;
        if paper.is_some() && n.kind != Kind::Text {
            return Err("背景色仅适用于文本节点".into());
        }
        if let Some(role) = asset_role {
            role.validate(n.kind)?;
        }
        let next_role = match (asset_role, &title, n.asset_role) {
            (Some(role), _, _) => Some(role),
            (None, Some(next), None) if *next != n.title => {
                let current = n.role();
                (current != AssetRole::Plain).then_some(current)
            }
            (None, _, existing) => existing,
        };
        let effective_role =
            AssetRole::effective(n.kind, next_role, title.as_deref().unwrap_or(&n.title));
        match &asset_card {
            Some(Some(card)) => {
                card.validate(n.kind, effective_role, id)?;
                self.validate_asset_card_links(card)?;
            }
            None => {
                if let Some(existing) = n.asset_card.as_deref() {
                    existing.validate(n.kind, effective_role, id)?;
                }
            }
            Some(None) => {}
        }
        let change = Change::Text(
            id,
            NodeFields {
                title: n.title.clone(),
                prompt: n.prompt.clone(),
                asset_role: n.asset_role,
                asset_card: n.asset_card.clone(),
                paper: n.paper,
                tag: n.tag,
                shot: n.shot.clone(),
            },
        );
        let node = self.board.nodes.get_mut(&id).unwrap();
        if let Some(t) = title {
            node.title = t;
        }
        if let Some(p) = prompt {
            node.prompt = p;
        }
        node.asset_role = next_role;
        if let Some(next_card) = asset_card {
            node.asset_card = next_card.map(Box::new);
        }
        if let Some(draft) = shot {
            node.shot = (draft != crate::render::ShotSettings::default()).then(|| Box::new(draft));
        }
        if let Some(color) = paper {
            node.paper = color;
        }
        if let Some(tag) = tag {
            node.tag = tag;
        }
        self.record(change);
        Ok(())
    }
    /// Consecutive typing belongs to one undo step. Concurrent commands
    /// break the group by advancing the project revision.
    pub fn type_prompt(&mut self, id: Id, prompt: String, prior: Option<u64>) -> Result<u64> {
        if prompt.len() > 32768 {
            return Err("描述超过长度限制".into());
        }
        if prior == Some(self.revision)
            && matches!(self.undo.last(),Some(Change::Text(previous,..))if *previous==id)
        {
            self.board.nodes.get_mut(&id).ok_or("节点已删除")?.prompt = prompt;
            self.changed();
        } else {
            self.edit_text(id, None, Some(prompt))?;
        }
        Ok(self.revision)
    }
    pub fn duplicate(&mut self, source: Id) -> Result<Id> {
        let mut node = self.node(source)?.clone();
        if let Some(ref stage) = node.stage {
            node.stage = Some(self.stage_clone_ref(stage)?);
        }
        node.pos = self.beside(source, node.size)?;
        node.id = self.board.add(node.kind, node.pos, "");
        let id = node.id;
        node.title.push_str(" · 副本");
        self.board.put(node);
        for from in self.board.inputs(source) {
            self.board.connect(from, id);
        }
        self.record(Change::Remove(vec![id]));
        self.selected = vec![id];
        Ok(id)
    }
    /// A corner drag commits position and extent together in world units.
    /// Recording only geometry keeps later text and linked assets intact.
    pub fn resize_node(&mut self, id: Id, position: Option<Point>, size: Point) -> Result<()> {
        let node = self.node(id)?;
        let position = position.unwrap_or(node.pos);
        if !self.keep_drama_card_size() {
            return Err("当前只支持调整短剧画布中的卡片尺寸".into());
        }
        match node.kind {
            Kind::Text if node.role() == AssetRole::Plain => {
                if !(120.0..=8192.).contains(&size[0]) || !(80.0..=8192.).contains(&size[1]) {
                    return Err("文本卡宽度应为 120 至 8192，高度应为 80 至 8192".into());
                }
            }
            Kind::Timeline => {
                if !(840.0..=8192.).contains(&size[0])
                    || size[1] != node.size[1]
                    || position[1] != node.pos[1]
                {
                    return Err("多轨剪辑器只能水平调整，宽度应为 840 至 8192".into());
                }
            }
            _ => return Err("当前只支持调整普通文本卡和多轨剪辑器".into()),
        }
        if !valid(position) || !valid([position[0] + size[0], position[1] + size[1]]) {
            return Err("调整后的节点超出画布范围".into());
        }
        if node.pos == position && node.size == size {
            return Ok(());
        }
        let inverse = self.apply(Change::Resize(id, position, size));
        self.record(inverse);
        Ok(())
    }
    pub fn move_nodes(&mut self, ids: &[Id], delta: Point) -> Result<()> {
        let mut old = Vec::new();
        for &id in ids {
            let p = self.node(id)?.pos;
            if !valid([p[0] + delta[0], p[1] + delta[1]]) {
                return Err("移动距离超出画布范围".into());
            }
            old.push((id, p));
        }
        if old.is_empty() {
            return Err("未指定节点".into());
        }
        old.sort_unstable_by_key(|n| n.0);
        old.dedup_by_key(|n| n.0);
        for &(id, p) in &old {
            let mut moved = self.node(id)?.clone();
            moved.pos = [p[0] + delta[0], p[1] + delta[1]];
            self.board.put(moved);
        }
        self.record(Change::Move(old));
        Ok(())
    }
    pub fn delete(&mut self, ids: &[Id]) -> Result<()> {
        if ids.is_empty() {
            return Err("未指定节点".into());
        }
        let unique: std::collections::BTreeSet<Id> = ids.iter().copied().collect();
        for &id in &unique {
            self.node(id)?;
        }
        let ordered: Vec<Id> = unique.iter().copied().collect();
        self.transaction(|s| {
            let group_delta = s.detach_members_delta(&unique);
            if !group_delta.is_empty() {
                s.record(Change::GroupState(group_delta));
            }
            let inverse = s.apply(Change::Remove(ordered));
            s.record(inverse);
            Ok(())
        })
    }
    pub fn link(&mut self, a: Id, b: Id, connect: bool) -> Result<()> {
        let from = self.node(a)?.kind;
        let to = self.node(b)?.kind;
        if from == Kind::Timeline {
            return Err("剪辑器不能作为素材来源".into());
        }
        if to == Kind::Timeline {
            match from {
                Kind::Video => {
                    let mut order = self.board.cut_ids();
                    if order.contains(&a) == connect {
                        return Err(if connect {
                            "该视频已在剪辑序列中"
                        } else {
                            "剪辑序列中没有该视频"
                        }
                        .into());
                    }
                    if connect {
                        order.push(a);
                    } else {
                        order.retain(|&id| id != a);
                    }
                    return self.replace_project_cut(order);
                }
                Kind::Audio => {
                    if connect
                        && self
                            .board
                            .timeline(b)
                            .is_some_and(|t| t.audio.len() >= crate::canvas::TIMELINE_AUDIO_TRACKS)
                    {
                        return Err("剪辑器已有两条声音轨，请先移除一条".into());
                    }
                }
                _ => return Err("剪辑器只接收视频或音频节点".into()),
            }
        }
        if connect {
            if !self.board.connect(a, b) {
                return Err("连线重复或形成循环".into());
            }
        } else if !self.board.disconnect(a, b) {
            return Err("连线不存在".into());
        }
        self.record(Change::Link(a, b, !connect));
        Ok(())
    }
    pub fn choose(&mut self, id: Id, take: Id) -> bool {
        let Some(_) = self.board.get(id).and_then(|n| n.roll.clip(take)) else {
            return false;
        };
        let inverse = self.apply(Change::Main(id, take));
        self.record(inverse);
        true
    }
    pub fn beside(&self, source: Id, size: Point) -> Result<Point> {
        let p = self.node(source)?;
        let x = p.pos[0] + p.size[0] + 88.;
        let y = p.pos[1] + (p.size[1] - size[1]) * 0.5;
        for col in 0..self.board.nodes.len().min(1024) + 2 {
            for row in [0., 1., -1., 2., -2.] {
                let left = x + col as f32 * (size[0] + 86.);
                let top = y + row * (size[1] + 95.);
                if valid([left, top])
                    && self
                        .board
                        .in_rect(
                            [left - 26., top - 52.],
                            [left + size[0] + 26., top + size[1] + 20.],
                        )
                        .is_empty()
                {
                    return Ok([left, top]);
                }
            }
        }
        Err("右侧画布空间不足，请先移动原节点".into())
    }
}
pub(super) fn valid(p: Point) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() <= 10_000_000.)
}

#[cfg(test)]
mod placement_tests {
    use super::*;

    #[test]
    fn centered_placement_avoids_overlapping_existing_nodes() {
        let mut session = Session::default();
        let kinds = [
            Kind::Video,
            Kind::Text,
            Kind::Image,
            Kind::Audio,
            Kind::Image,
            Kind::Text,
        ];
        for (idx, kind) in kinds.into_iter().enumerate() {
            session
                .create_centered(kind, [400., 300.], &format!("节点{idx}"))
                .unwrap();
        }
        let nodes: Vec<_> = session.board.nodes.values().collect();
        assert_eq!(nodes.len(), 6);
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                let a = nodes[i];
                let b = nodes[j];
                let overlaps = a.pos[0] < b.pos[0] + b.size[0]
                    && a.pos[0] + a.size[0] > b.pos[0]
                    && a.pos[1] < b.pos[1] + b.size[1]
                    && a.pos[1] + a.size[1] > b.pos[1];
                assert!(
                    !overlaps,
                    "nodes {} ({:?} {:?}) and {} ({:?} {:?}) overlapped",
                    a.id, a.pos, a.size, b.id, b.pos, b.size
                );
            }
        }
    }
}
