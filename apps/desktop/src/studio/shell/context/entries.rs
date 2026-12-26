//! Entry tables for the five canvas context menus and their submenus.
use super::super::*;
use crate::canvas::{AssetRole, Id, Kind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Blank,
    Create,
    Downstream { source: Id, at_drop: bool },
    Single(Id),
    Multi,
    Group(Id),
    Link(Id, Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SubKind {
    Create,
    Upstream(Id),
    Downstream(Id),
    GroupColor(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Entry {
    SubmenuCreate,
    Asset(AssetRole),
    Text,
    Image,
    Video,
    Audio,
    Stage3D,
    Sound,
    Timeline,
    Subject,
    Scene,
    Note,
    Assets,
    Import,
    Template,
    Paste,
    Fit,
    Redo,
    Undo,
    Copy,
    Clone,
    PreviewMedia(Id),
    InspectPrompt(Id),
    ExportMedia(Id),
    Group,
    Ungroup(Id),
    Mention(Id),
    SubmenuRefs(Id),
    SubmenuDeps(Id),
    JumpNode(Id),
    EmptyHint(bool),
    AlignLeft,
    AlignTop,
    TidyGrid,
    RenameGroup(Id),
    SubmenuGroupColor(Id),
    SetGroupColor(Id, Option<u8>),
    CloneGroup(Id),
    DeleteGroup(Id),
    DeleteSelection,
    DisconnectLink(Id, Id),
    LocateNode(Id, bool),
}

pub(super) const PRODUCTION: &[Entry] = &[
    Entry::Asset(AssetRole::Script),
    Entry::Asset(AssetRole::Storyboard),
    Entry::Asset(AssetRole::Character),
    Entry::Asset(AssetRole::Scene),
    Entry::Asset(AssetRole::Prop),
    Entry::Text,
    Entry::Image,
    Entry::Video,
    Entry::Audio,
    Entry::Stage3D,
    Entry::Asset(AssetRole::Dialogue),
    Entry::Timeline,
];
pub(super) const BLANK: &[Entry] = &[
    Entry::SubmenuCreate,
    Entry::Assets,
    Entry::Import,
    Entry::Template,
    Entry::Paste,
    Entry::Fit,
    Entry::Redo,
    Entry::Undo,
];
pub(super) const CREATE: &[Entry] = &[
    Entry::Text,
    Entry::Image,
    Entry::Video,
    Entry::Audio,
    Entry::Stage3D,
    Entry::Sound,
    Entry::Timeline,
    Entry::Subject,
    Entry::Scene,
    Entry::Note,
];
pub(super) const DIRECT: &[Entry] = &[
    Entry::Text,
    Entry::Image,
    Entry::Video,
    Entry::Audio,
    Entry::Stage3D,
    Entry::Sound,
    Entry::Timeline,
    Entry::Subject,
    Entry::Scene,
    Entry::Note,
    Entry::Template,
    Entry::Assets,
    Entry::Import,
];
pub(super) const MULTI: &[Entry] = &[
    Entry::Group,
    Entry::Clone,
    Entry::Copy,
    Entry::AlignLeft,
    Entry::AlignTop,
    Entry::TidyGrid,
    Entry::DeleteSelection,
];

pub(super) fn is_canvas_media_single(s: &Studio, id: Id) -> bool {
    s.board.get(id).is_some_and(|n| s.ordinary_media(n))
}

fn is_single_selected(s: &Studio, id: Id) -> bool {
    s.session.selected.as_slice() == [id] && is_canvas_media_single(s, id)
}

fn has_ready_media(s: &Studio, id: Id) -> bool {
    s.board.get(id).is_some_and(|n| match n.kind {
        Kind::Image => n.image.is_some(),
        Kind::Video => n.roll.main().is_some(),
        _ => false,
    })
}

fn has_selected_asset(s: &Studio, id: Id) -> bool {
    is_single_selected(s, id) && has_ready_media(s, id)
}

pub(super) fn single_entries(s: &Studio, id: Id) -> Vec<Entry> {
    if is_canvas_media_single(s, id) {
        let group_entry = match s.board.group_of(id) {
            Some(gid) => Entry::Ungroup(gid),
            None => Entry::Group,
        };
        return vec![
            Entry::Copy,
            Entry::Clone,
            Entry::Paste,
            Entry::PreviewMedia(id),
            Entry::InspectPrompt(id),
            Entry::ExportMedia(id),
            Entry::SubmenuRefs(id),
            Entry::SubmenuDeps(id),
            Entry::Mention(id),
            group_entry,
            Entry::Redo,
            Entry::Undo,
            Entry::DeleteSelection,
        ];
    }
    let mut rows = vec![
        Entry::Copy,
        Entry::Clone,
        Entry::Group,
        Entry::SubmenuRefs(id),
        Entry::SubmenuDeps(id),
        Entry::Mention(id),
    ];
    if let Some(gid) = s.board.group_of(id) {
        rows.push(Entry::Ungroup(gid));
    }
    rows.push(Entry::DeleteSelection);
    rows
}

pub(super) fn multi_entries(s: &Studio) -> Vec<Entry> {
    let mut rows = MULTI.to_vec();
    if let Some(&first) = s.session.selected.first()
        && let Some(gid) = s.board.group_of(first)
        && s.session
            .selected
            .iter()
            .all(|&id| s.board.group_of(id) == Some(gid))
    {
        rows.insert(6, Entry::Ungroup(gid));
    }
    rows
}

pub(super) fn group_entries(gid: Id) -> Vec<Entry> {
    vec![
        Entry::RenameGroup(gid),
        Entry::SubmenuGroupColor(gid),
        Entry::Ungroup(gid),
        Entry::CloneGroup(gid),
        Entry::DeleteGroup(gid),
    ]
}

pub(super) fn link_entries(from: Id, to: Id) -> Vec<Entry> {
    vec![
        Entry::DisconnectLink(from, to),
        Entry::LocateNode(from, true),
        Entry::LocateNode(to, false),
    ]
}

pub(super) fn submenu_entries(s: &Studio, sub: SubKind) -> Vec<Entry> {
    match sub {
        SubKind::Create if s.shell.work.stage == Stage::Assets => PRODUCTION.to_vec(),
        SubKind::Create => CREATE.to_vec(),
        SubKind::Upstream(id) => {
            let list: Vec<Id> = s.board.inputs(id);
            if list.is_empty() {
                vec![Entry::EmptyHint(true)]
            } else {
                list.into_iter().map(Entry::JumpNode).collect()
            }
        }
        SubKind::Downstream(id) => {
            let list: Vec<Id> = s.board.outputs(id);
            if list.is_empty() {
                vec![Entry::EmptyHint(false)]
            } else {
                list.into_iter().map(Entry::JumpNode).collect()
            }
        }
        SubKind::GroupColor(gid) => vec![
            Entry::SetGroupColor(gid, None),
            Entry::SetGroupColor(gid, Some(0)),
            Entry::SetGroupColor(gid, Some(1)),
            Entry::SetGroupColor(gid, Some(2)),
            Entry::SetGroupColor(gid, Some(3)),
            Entry::SetGroupColor(gid, Some(4)),
        ],
    }
}

pub(super) fn section_before(s: &Studio, target: Target, level: usize, index: usize) -> bool {
    if level > 0 {
        return false;
    }
    match target {
        Target::Blank => matches!(index, 1 | 3 | 4),
        Target::Create => index == CREATE.len(),
        Target::Downstream { .. } => false,
        Target::Single(id) if is_canvas_media_single(s, id) => matches!(index, 3 | 6 | 10 | 12),
        Target::Single(_) => matches!(index, 3 | 5),
        Target::Multi => matches!(index, 3 | 6),
        Target::Group(_) => matches!(index, 2 | 4),
        Target::Link(_, _) => index == 1,
    }
}

pub(super) fn panel_label(
    s: &Studio,
    target: Target,
    sub: Option<SubKind>,
    level: usize,
) -> &'static str {
    if level == 1 {
        return match sub {
            Some(SubKind::Create) => "添加节点子菜单",
            Some(SubKind::Upstream(_)) => "本节点引用了谁",
            Some(SubKind::Downstream(_)) => "谁引用了本节点",
            Some(SubKind::GroupColor(_)) => "标记颜色子菜单",
            None => "子菜单",
        };
    }
    match target {
        Target::Single(id) => match s.board.get(id).map(|n| n.kind) {
            Some(Kind::Image) => "图片节点菜单",
            Some(Kind::Video) => "视频节点菜单",
            _ => "节点菜单",
        },
        Target::Multi => "多选节点菜单",
        Target::Group(_) => "编组菜单",
        Target::Link(_, _) => "连线菜单",
        Target::Create => "新建节点菜单",
        Target::Downstream { .. } => "创建下游节点菜单",
        Target::Blank => "画布菜单",
    }
}

impl Entry {
    pub(super) fn submenu(self) -> Option<SubKind> {
        match self {
            Self::SubmenuCreate => Some(SubKind::Create),
            Self::SubmenuRefs(id) => Some(SubKind::Upstream(id)),
            Self::SubmenuDeps(id) => Some(SubKind::Downstream(id)),
            Self::SubmenuGroupColor(gid) => Some(SubKind::GroupColor(gid)),
            _ => None,
        }
    }

    pub(super) fn spec(self, s: &Studio) -> (String, String, &'static str, &'static str) {
        let cmd = |mac: &'static str, other: &'static str| {
            if cfg!(target_os = "macos") {
                mac
            } else {
                other
            }
        };
        match self {
            Self::Asset(role) => {
                let (name, glyph) = match role {
                    AssetRole::Character => ("角色", "person"),
                    AssetRole::Scene => ("场景", "panels"),
                    AssetRole::Prop => ("道具", "cube"),
                    AssetRole::Script => ("剧本", "book"),
                    AssetRole::Dialogue => ("对白与声音", "microphone"),
                    AssetRole::Storyboard => ("分镜大纲", "board"),
                    _ => ("文本", "text"),
                };
                (
                    format!("drama-create-{role:?}").to_lowercase(),
                    name.into(),
                    glyph,
                    "",
                )
            }
            Self::SubmenuCreate => (
                "submenu-create".into(),
                if s.shell.work.stage == Stage::Assets {
                    "添加节点"
                } else {
                    "新建节点"
                }
                .into(),
                "",
                "",
            ),
            Self::Text => ("create-text".into(), "文本".into(), "text", "T"),
            Self::Image => ("create-image".into(), "图片".into(), "image", "I"),
            Self::Video => ("create-video".into(), "视频".into(), "video", "N"),
            Self::Audio => ("create-audio".into(), "音频".into(), "wave", ""),
            Self::Stage3D => ("create-stage3d".into(), "3D 导演台".into(), "stage3d", ""),
            Self::Sound => ("create-sound".into(), "对白与声音".into(), "microphone", ""),
            Self::Timeline => ("create-timeline".into(), "时间线".into(), "filmstrip", ""),
            Self::Subject => ("create-subject".into(), "主体".into(), "person", ""),
            Self::Scene => ("create-scene".into(), "图片转场景".into(), "cube", ""),
            Self::Note => ("create-note".into(), "便签".into(), "book", ""),
            Self::Assets => ("menu-assets".into(), "从资产库选择".into(), "folder", ""),
            Self::Import => ("menu-import".into(), "本地上传".into(), "import", ""),
            Self::Template => ("menu-template".into(), "从模板开始".into(), "template", ""),
            Self::Paste => (
                "menu-paste".into(),
                "粘贴".into(),
                "copy",
                cmd("⌘ V", "Ctrl V"),
            ),
            Self::Fit => ("menu-fit".into(), "适应全部".into(), "fit", "⇧ 1"),
            Self::Redo => (
                "menu-redo".into(),
                "重做".into(),
                "redo",
                cmd("⇧ ⌘ Z", "Ctrl ⇧ Z"),
            ),
            Self::Undo => (
                "menu-undo".into(),
                "撤销".into(),
                "undo",
                cmd("⌘ Z", "Ctrl Z"),
            ),
            Self::Mention(_) => ("menu-mention".into(), "添加到对话".into(), "at", ""),
            Self::Copy => (
                "menu-copy".into(),
                "复制".into(),
                "copy",
                cmd("⌘ C", "Ctrl C"),
            ),
            Self::Clone => (
                "menu-clone".into(),
                "创建副本".into(),
                "copy",
                cmd("⌘ D", "Ctrl D"),
            ),
            Self::PreviewMedia(_) => ("menu-preview".into(), "放大预览".into(), "expand", ""),
            Self::InspectPrompt(_) => (
                "menu-inspect-prompt".into(),
                "编辑提示词".into(),
                "pencil",
                "",
            ),
            Self::ExportMedia(_) => ("menu-export".into(), "导出".into(), "export", ""),
            Self::Group => (
                "menu-group".into(),
                "编组".into(),
                "group",
                cmd("⌘ G", "Ctrl G"),
            ),
            Self::Ungroup(_) => (
                "menu-ungroup".into(),
                "解组".into(),
                "ungroup",
                cmd("⇧ ⌘ G", "Ctrl ⇧ G"),
            ),
            Self::SubmenuRefs(_) => (
                "submenu-refs".into(),
                "本节点引用了谁".into(),
                "connections",
                "",
            ),
            Self::SubmenuDeps(_) => (
                "submenu-deps".into(),
                "谁引用了本节点".into(),
                "connections",
                "",
            ),
            Self::JumpNode(id) => {
                let title = s.board.get(id).map(|n| n.title.as_str()).unwrap_or("节点");
                (
                    format!("menu-jump-{id}"),
                    format!("{} (#{id})", title),
                    "focus",
                    "",
                )
            }
            Self::EmptyHint(upstream) => (
                "menu-empty-rel".into(),
                if upstream {
                    "暂无上游引用"
                } else {
                    "暂无下游引用"
                }
                .into(),
                "",
                "",
            ),
            Self::AlignLeft => ("menu-align-left".into(), "左对齐".into(), "align-left", ""),
            Self::AlignTop => ("menu-align-top".into(), "顶对齐".into(), "align-top", ""),
            Self::TidyGrid => (
                "menu-tidy".into(),
                "整理网格".into(),
                "tidy",
                cmd("⌥ ⇧ F", "Alt ⇧ F"),
            ),
            Self::RenameGroup(_) => (
                "menu-group-rename".into(),
                "重命名编组".into(),
                "pencil",
                "",
            ),
            Self::SubmenuGroupColor(_) => (
                "submenu-group-color".into(),
                "标记颜色".into(),
                "palette",
                "",
            ),
            Self::SetGroupColor(_, None) => {
                ("menu-group-color-none".into(), "无颜色".into(), "", "")
            }
            Self::SetGroupColor(_, Some(i)) => (
                format!("menu-group-color-{i}"),
                format!("色标 {}", i + 1),
                "",
                "",
            ),
            Self::CloneGroup(_) => ("menu-group-clone".into(), "克隆整组".into(), "copy", ""),
            Self::DeleteGroup(_) => ("menu-group-delete".into(), "删除整组".into(), "trash", ""),
            Self::DeleteSelection => ("menu-delete".into(), "删除".into(), "trash", "⌫"),
            Self::DisconnectLink(_, _) => ("menu-unlink".into(), "断开连线".into(), "unlink", "⌫"),
            Self::LocateNode(_, src) => (
                if src {
                    "menu-locate-from"
                } else {
                    "menu-locate-to"
                }
                .into(),
                if src {
                    "定位源节点"
                } else {
                    "定位目标节点"
                }
                .into(),
                "focus",
                "",
            ),
        }
    }

    pub(super) fn a11y_label(self, s: &Studio) -> String {
        let (_, title, _, shortcut) = self.spec(s);
        if !self.allowed(s) {
            return match self {
                Self::PreviewMedia(_) | Self::ExportMedia(_) => format!("{title}，暂无素材"),
                Self::InspectPrompt(_) => format!("{title}，当前节点不可用"),
                Self::Paste => format!("{title}，剪贴板为空"),
                Self::Undo | Self::Redo => format!("{title}，不可用"),
                _ => title,
            };
        }
        if self.submenu().is_some() {
            format!("{title}，子菜单")
        } else if !shortcut.is_empty() {
            format!("{title}，{shortcut}")
        } else {
            title
        }
    }

    pub(super) fn allowed(self, s: &Studio) -> bool {
        match self {
            Self::PreviewMedia(id) | Self::ExportMedia(id) => has_selected_asset(s, id),
            Self::InspectPrompt(id) => is_single_selected(s, id),
            Self::Copy | Self::Clone | Self::Group | Self::DeleteSelection => {
                !s.session.selected.is_empty()
            }
            Self::Ungroup(gid) => s.board.groups.contains_key(&gid),
            Self::Mention(id) | Self::JumpNode(id) => s.board.get(id).is_some(),
            Self::Undo => s.can_undo(),
            Self::Redo => s.can_redo(),
            Self::Fit => !s.board.nodes.is_empty(),
            Self::Paste => s.copied_stage().is_some() || s
                .editor
                .clipboard
                .iter()
                .any(|id| s.board.get(*id).is_some()),
            Self::EmptyHint(_) => false,
            _ => true,
        }
    }
}
