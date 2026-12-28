//! Legacy projects keep their flat shape until a second canvas is created.
//! A book replaces the single graph in the same atomic file. Old builds that
//! require top-level nodes fail to open it instead of silently discarding pages.
use super::*;
use serde::de::Error;
use serde::ser::SerializeMap;
use std::ops::{Deref, DerefMut};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectKind {
    #[default]
    Canvas,
    Drama,
}

const FORMAT: &str = "paida.canvases.v1";
// Older clients sort by ID and ignore deletion flags. Rejecting the new
// envelope there keeps a round trip from silently resurrecting a canvas.
const ORGANIZED: &str = "paida.canvases.v2";
const MAIN_NAME: &str = "主画布";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CanvasInfo {
    pub id: Id,
    pub name: String,
    pub active: bool,
    pub node_count: usize,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}

pub fn validate_canvas_name(raw: &str) -> Result<&str, String> {
    crate::project::validate_title(raw).map_err(|s| s.replace("项目", "画布"))
}

impl Default for Board {
    fn default() -> Self {
        Self {
            project_title: None,
            kind: None,
            next: 0,
            current: Canvas {
                name: MAIN_NAME.into(),
                ..Default::default()
            },
            parked: BTreeMap::new(),
            page_order: vec![0],
            cut: Vec::new(),
            continuity_packs: BTreeMap::new(),
        }
    }
}

impl Deref for Board {
    type Target = Canvas;
    fn deref(&self) -> &Canvas {
        &self.current
    }
}
impl DerefMut for Board {
    fn deref_mut(&mut self) -> &mut Canvas {
        &mut self.current
    }
}

impl Board {
    pub fn project_kind(&self) -> ProjectKind {
        self.kind.unwrap_or_default()
    }

    pub fn stored_kind(&self) -> Option<ProjectKind> {
        self.kind
    }

    pub fn active_canvas_id(&self) -> Id {
        self.current.id
    }

    pub fn active_canvas_name(&self) -> &str {
        &self.current.name
    }

    /// Include archived pages when validating and copying project files.
    pub fn stored_nodes(&self) -> impl Iterator<Item = &Node> {
        self.ordered_pages()
            .flat_map(|page| page.nodes.values().rev())
    }

    pub fn check_canvas_name<'a>(
        &self,
        raw: &'a str,
        except: Option<Id>,
    ) -> Result<&'a str, String> {
        let name = validate_canvas_name(raw)?;
        if let Some(page) = self
            .ordered_pages()
            .find(|p| Some(p.id) != except && p.name == name)
        {
            return Err(if page.removed {
                "已删除的画布中有同名项，可以先还原或换个名称".into()
            } else {
                "当前项目已有同名画布".into()
            });
        }
        Ok(name)
    }

    pub fn suggested_canvas_name(&self) -> String {
        for n in 1..=self.parked.len() + 2 {
            let name = format!("画布 {n}");
            if self.check_canvas_name(&name, None).is_ok() {
                return name;
            }
        }
        unreachable!("more candidates than canvases")
    }

    pub(crate) fn insert_canvas(&mut self, raw: &str) -> Result<Id, String> {
        let name = self.check_canvas_name(raw, None)?.to_owned();
        let id = self
            .page_order
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .filter(|&id| id <= (1 << 53) - 2)
            .ok_or("画布编号已用尽")?;
        self.page_order.push(id);
        self.parked.insert(
            id,
            Canvas {
                id,
                name,
                ..Default::default()
            },
        );
        Ok(id)
    }

    pub(crate) fn change_canvas_name(&mut self, name: String) -> String {
        std::mem::replace(&mut self.current.name, name)
    }

    pub(crate) fn activate_canvas(&mut self, id: Id) -> Result<(), String> {
        if self.current.id == id {
            return Ok(());
        }
        self.require_live_page(id)?;
        let next = self.parked.remove(&id).ok_or("当前项目中没有这张画布")?;
        let previous = std::mem::replace(&mut self.current, next);
        self.parked.insert(previous.id, previous);
        Ok(())
    }
}

impl Serialize for Board {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut out = s.serialize_map(None)?;
        if let Some(title) = &self.project_title {
            out.serialize_entry("project_title", title)?;
        }
        if let Some(kind) = self.kind {
            out.serialize_entry("project_kind", &kind)?;
        }
        let cut = self.stored_cut();
        let organized = !cut.is_empty()
            || !self.page_order.is_sorted()
            || self.ordered_pages().any(|page| page.pinned || page.removed);
        if self.parked.is_empty() && !organized {
            if self.current.name != MAIN_NAME {
                out.serialize_entry("canvas_name", &self.current.name)?;
            }
            out.serialize_entry("view", &self.view)?;
            out.serialize_entry("next", &self.next)?;
            out.serialize_entry("nodes", &self.nodes)?;
            if !self.groups.is_empty() {
                out.serialize_entry("groups", &self.groups)?;
            }
            out.serialize_entry("links", &self.links)?;
            if !self.continuity_packs.is_empty() {
                out.serialize_entry("continuity_packs", &self.continuity_packs)?;
            }
        } else {
            out.serialize_entry("canvas_format", if organized { ORGANIZED } else { FORMAT })?;
            if !cut.is_empty() {
                out.serialize_entry("cut", &cut)?;
            }
            out.serialize_entry("next", &self.next)?;
            out.serialize_entry("active_canvas", &self.current.id)?;
            out.serialize_entry("canvases", &self.ordered_pages().collect::<Vec<_>>())?;
            if !self.continuity_packs.is_empty() {
                out.serialize_entry("continuity_packs", &self.continuity_packs)?;
            }
        }
        out.end()
    }
}

// Both representations are read directly from serde. In particular there is
// no unbounded nesting of canvases and no round trip through JSON strings.
#[derive(Deserialize)]
struct Document {
    project_kind: Option<ProjectKind>,
    project_title: Option<String>,
    next: Id,
    canvas_name: Option<String>,
    view: Option<Viewport>,
    nodes: Option<BTreeMap<Id, Node>>,
    groups: Option<BTreeMap<Id, Group>>,
    links: Option<BTreeSet<(Id, Id)>>,
    canvas_format: Option<String>,
    active_canvas: Option<Id>,
    canvases: Option<Vec<Canvas>>,
    cut: Option<Vec<Id>>,
    continuity_packs: Option<BTreeMap<Id, crate::continuity::ContinuityPack>>,
}

impl<'de> Deserialize<'de> for Board {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let doc = Document::deserialize(d)?;
        let title = doc
            .project_title
            .as_deref()
            .map(crate::project::validate_title)
            .transpose()
            .map_err(D::Error::custom)?
            .map(str::to_owned);
        let organized = doc.canvas_format.as_deref() == Some(ORGANIZED);
        if doc.cut.is_some() && !organized {
            return Err(D::Error::custom("剪辑序列需要新版短剧项目"));
        }
        let (pages, active) = match (
            doc.canvas_format.as_deref(),
            doc.active_canvas,
            doc.canvases,
        ) {
            (None, None, None) => {
                let page = Canvas {
                    id: 0,
                    name: doc.canvas_name.unwrap_or_else(|| MAIN_NAME.into()),
                    view: doc.view.ok_or_else(|| D::Error::missing_field("view"))?,
                    nodes: doc.nodes.ok_or_else(|| D::Error::missing_field("nodes"))?,
                    groups: doc.groups.unwrap_or_default(),
                    links: doc.links.ok_or_else(|| D::Error::missing_field("links"))?,
                    ..Default::default()
                };
                (vec![page], 0)
            }
            (Some(FORMAT | ORGANIZED), Some(active), Some(pages))
                if (pages.len() > 1 || (organized && !pages.is_empty()))
                    && doc.project_kind == Some(ProjectKind::Drama)
                    && doc.canvas_name.is_none()
                    && doc.nodes.is_none()
                    && doc.groups.is_none()
                    && doc.view.is_none()
                    && doc.links.is_none() =>
            {
                (pages, active)
            }
            _ => return Err(D::Error::custom("无效或不支持的项目画布格式")),
        };
        let mut board = Self {
            project_title: title,
            kind: doc.project_kind,
            next: doc.next,
            page_order: Vec::with_capacity(pages.len()),
            ..Default::default()
        };
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut canvases = BTreeMap::new();
        let mut normal_seen = false;
        for mut page in pages {
            if (page.removed || page.pinned) && !organized
                || page.pinned && (normal_seen || page.removed)
                || page.removed && page.id == active
            {
                return Err(D::Error::custom("无效的画布置顶、删除或选中状态"));
            }
            normal_seen |= !page.pinned;
            board.page_order.push(page.id);
            page.name = validate_canvas_name(&page.name)
                .map_err(D::Error::custom)?
                .to_owned();
            if page.id > (1 << 53) - 2
                || !names.insert(page.name.clone())
                || canvases.contains_key(&page.id)
            {
                return Err(D::Error::custom("画布名称或编号无效"));
            }
            if page
                .nodes
                .keys()
                .chain(page.groups.keys())
                .any(|&id| !ids.insert(id))
            {
                return Err(D::Error::custom("项目内的节点或编组编号重复"));
            }
            board.current = page;
            board.index_canvas().map_err(D::Error::custom)?;
            canvases.insert(board.current.id, std::mem::take(&mut board.current));
        }
        if !canvases.contains_key(&0) {
            return Err(D::Error::custom("项目缺少主画布"));
        }
        board.current = canvases
            .remove(&active)
            .ok_or_else(|| D::Error::custom("当前画布不存在"))?;
        board.parked = canvases;
        if !organized {
            board.page_order.sort_unstable();
        }
        if let Some(sequence) = doc.cut {
            board
                .validate_cut(&sequence, true)
                .map_err(D::Error::custom)?;
            board.cut = sequence;
        }
        if let Some(packs) = doc.continuity_packs {
            for (&id, pack) in &packs {
                if id != pack.id || id > board.next || !ids.insert(id) {
                    return Err(D::Error::custom("一致性锁定包编号无效或重复"));
                }
                pack.validate().map_err(D::Error::custom)?;
            }
            board.continuity_packs = packs;
        }
        Ok(board)
    }
}
