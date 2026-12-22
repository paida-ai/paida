//! A menu stores the original world coordinate, independent of where its
//! columns end up after clamping, scrolling or a narrow-window flip.
use super::*;
use crate::canvas::{Kind, Point};
use paida_ui::menu;
const WIDTH: f32 = 200.;

#[derive(Clone, Copy, PartialEq)]
enum Entry {
    Submenu,
    New,
    Open,
    Save,
    Close,
    Text,
    Image,
    Video,
    Import,
    Fit,
    Redo,
    Undo,
}
use Entry::*;

#[derive(Clone, Copy, PartialEq, Default)]
enum Origin {
    #[default]
    Context,
    Create,
    Project,
}
const PROJECT: &[Entry] = &[New, Open, Save, Close];
const CONTEXT: &[Entry] = &[Submenu, Import, Fit, Redo, Undo];
const NODES: &[Entry] = &[Text, Image, Video];
const DIRECT: &[Entry] = &[Text, Image, Video, Import];

impl Entry {
    fn spec(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            New => ("project-new", "新建画布", "add", ""),
            Open => ("project-open", "打开项目", "folder", ""),
            Save => ("project-save", "保存项目", "check", ""),
            Close => ("project-close", "关闭项目", "close", ""),
            Submenu => ("submenu-create", "新建节点", "", ""),
            Text => ("create-text", "文本", "text", "T"),
            Image => ("create-image", "图片", "image", "I"),
            Video => ("create-video", "视频", "video", "N"),
            Import => ("menu-import", "本地上传", "import", ""),
            Fit => ("menu-fit", "适应全部", "fit", "F"),
            Redo => (
                "menu-redo",
                "重做",
                "redo",
                if cfg!(target_os = "macos") {
                    "⇧ ⌘ Z"
                } else {
                    "Ctrl ⇧ Z"
                },
            ),
            Undo => (
                "menu-undo",
                "撤销",
                "undo",
                if cfg!(target_os = "macos") {
                    "⌘ Z"
                } else {
                    "Ctrl Z"
                },
            ),
        }
    }
    fn allowed(self, s: &Studio) -> bool {
        match self {
            Undo => s.can_undo(),
            Redo => s.can_redo(),
            Fit => !s.board.nodes.is_empty(),
            _ => true,
        }
    }
}
#[derive(Clone, Copy, Default)]
pub(super) struct Popup {
    at: Point,
    world: Point,
    origin: Origin,
    sub: bool,
    level: usize,
    hot: [Option<usize>; 2],
    pending: Option<(usize, Option<f64>)>,
    slide: [Slide; 2],
}

impl Popup {
    pub(super) fn hide_intro(self) -> bool {
        self.origin != Origin::Project
    }
    fn entries(self, level: usize) -> &'static [Entry] {
        if self.origin == Origin::Project {
            PROJECT
        } else if self.origin == Origin::Create {
            DIRECT
        } else if level == 0 {
            CONTEXT
        } else {
            NODES
        }
    }
    fn select(&mut self, level: usize, index: usize) {
        self.hot[level] = Some(index);
        self.level = level;
        self.pending = None;
        if level == 0 {
            self.sub = self.origin == Origin::Context && index == 0;
            self.hot[1] = None;
            if !self.sub {
                self.slide[1].snap(0.);
            }
        }
    }
    fn hover(&mut self, level: usize, index: usize) {
        if level == 1 || self.origin != Origin::Context {
            self.select(level, index);
        } else if (index == 0) != self.sub {
            if self.pending.is_none_or(|(k, _)| k != index) {
                self.pending = Some((index, None));
            }
        } else {
            self.select(0, index);
        }
    }
    pub(super) fn poll(&mut self, clock: f64, reduce: bool) -> bool {
        let mut changed = false;
        if let Some((k, stamp)) = &mut self.pending {
            let elapsed = clock - *stamp.get_or_insert(clock);
            let delay = if self.sub {
                duration::HANDOFF
            } else {
                duration::SUBMENU
            };
            if reduce || elapsed >= delay {
                let index = *k;
                self.select(0, index);
            }
            changed = true;
        }
        changed |= self.slide[0].step(clock, true, duration::MENU, reduce);
        changed |= self.slide[1].step(clock, self.sub, duration::MENU, reduce);
        changed
    }
}
impl Studio {
    pub(crate) fn project_menu(&mut self) {
        self.sync_text();
        self.shell.reset_hover();
        let mut popup = Popup {
            at: [48., 96.],
            origin: Origin::Project,
            ..Default::default()
        };
        popup.slide[0].snap(0.);
        self.shell.popup = Some(popup);
    }
    pub(crate) fn open_popup(&mut self, at: Point, direct: bool) {
        self.sync_text();
        self.session.selected.clear();
        self.after_edit();
        self.shell.reset_hover();
        let mut popup = Popup {
            at,
            world: self.board.view.world(at),
            origin: if direct {
                Origin::Create
            } else {
                Origin::Context
            },
            ..Default::default()
        };
        for slide in &mut popup.slide {
            slide.snap(0.);
        }
        self.shell.popup = Some(popup);
    }
    fn menu_entry(&mut self, level: usize, i: usize, tx: &mut Tx) {
        let Some(menu) = self.shell.popup.as_mut() else {
            return;
        };
        let Some(&action) = menu.entries(level).get(i) else {
            return;
        };
        if action == Submenu {
            menu.select(0, i);
            menu.level = 1;
            menu.hot[1] = Some(0);
            tx.instant();
            return;
        }
        let p = menu.world;
        if !action.allowed(self) {
            return;
        }
        self.shell.popup = None;
        match action {
            Text | Image | Video => {
                let kind = match action {
                    Text => Kind::Text,
                    Image => Kind::Image,
                    _ => Kind::Video,
                };
                let [w, h] = kind.default_size();
                self.create_node(
                    kind,
                    [p[0] - w * 0.5, p[1] - h * 0.5],
                    action.spec().1.into(),
                );
            }
            Fit => self.fit(),
            Undo => self.undo(),
            Redo => self.redo(),
            Import => self.pick(None, tx),
            New => self.create_workspace(),
            Open => self.choose_folder(tx),
            Save => {
                if self.edit(paida_service::Operation::Save(
                    paida_service::operations::Empty {},
                )) {
                    self.session.jobs.note("项目已保存");
                }
            }
            Close => {
                if let Err(e) = self.close_project() {
                    self.session.jobs.note(e)
                }
            }
            Submenu => unreachable!(),
        }
        tx.instant();
    }
    fn back(&mut self) {
        if let Some(menu) = &mut self.shell.popup
            && menu.sub
        {
            menu.sub = false;
            menu.level = 0;
            menu.pending = None;
            menu.hot[1] = None;
            menu.slide[1].snap(0.);
        } else {
            self.shell.popup = None;
        }
    }
    pub(super) fn popup_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(mut menu) = self.shell.popup else {
            return false;
        };
        let level = menu.level;
        let entries = menu.entries(level);
        match event.key {
            Key::Escape | Key::Left => self.back(),
            Key::Up | Key::Down => {
                if let Some(i) =
                    menu::advance(menu.hot[level], entries.len(), event.key == Key::Up, |i| {
                        entries[i].allowed(self)
                    })
                {
                    menu.select(level, i);
                    if level == 0 {
                        menu.sub = false;
                    }
                    self.shell.popup = Some(menu);
                }
            }
            Key::Right | Key::Enter => {
                let index = menu.hot[level].unwrap_or(0);
                if event.key == Key::Enter || entries[index] == Submenu {
                    self.menu_entry(level, index, tx)
                }
            }
            _ => {}
        }
        tx.instant();
        true
    }
}

fn section(menu: Popup, level: usize, index: usize) -> bool {
    if level > 0 {
        false
    } else if menu.origin != Origin::Context {
        index == 3
    } else {
        matches!(index, 1 | 3)
    }
}

pub(super) fn overlay(s: &Studio, menu: Popup, w: f32, h: f32) -> El {
    let [px, py] = menu.at;
    let count = 1 + usize::from(menu.sub);
    let (base, step) = menu::columns(px, w, WIDTH, count);
    let mut layer =
        box_at(0., 0., w, h)
            .key("canvas-popover")
            .role("dialog")
            .modal_tx(true, |s: &mut Studio, tx| {
                s.back();
                tx.instant();
            })
            .key_layer(Studio::popup_key)
            .child(box_at(0., 0., w, h).key("dismiss-menu").on_press(
                |s: &mut Studio, tx: &mut Tx| {
                    s.shell.popup = None;
                    tx.instant();
                },
            ));
    let mut top = py;
    for level in 0..count {
        let entries = menu.entries(level);
        let headed = level == 1 || menu.origin == Origin::Create;
        let mut y = space::XXS + if headed { space::XXL } else { 0. };
        let separators = (0..entries.len())
            .filter(|&i| section(menu, level, i))
            .count();
        let height = y + entries.len() as f32 * metrics::COMMAND + separators as f32 * space::XS;
        let x = base + step * level as f32;
        top = top.clamp(52., (h - height - space::XS).max(52.));
        let mut panel = menu::panel(
            format!("menu-panel-{level}"),
            [x, top, WIDTH, height],
            menu.slide[level].at(),
        );
        if headed {
            let title = if menu.origin == Origin::Create {
                "新建节点"
            } else {
                "添加节点"
            };
            panel = panel.child(txt(title, font::CAPTION, SUBTLE, space::MD, 11.));
        }
        for (i, &entry) in entries.iter().enumerate() {
            if section(menu, level, i) {
                panel = panel.child(border(space::MD, y + 2., WIDTH - space::XXL, 1.));
                y += space::XS;
            }
            let (id, title, drawing, shortcut) = entry.spec();
            let enabled = entry.allowed(s);
            let tone = if enabled { INK } else { LABEL.disabled };
            let mut row = menu::item(
                id,
                title,
                [WIDTH - space::XS, metrics::ROW],
                enabled,
                menu.hot[level] == Some(i),
                move |s: &mut Studio, tx| s.menu_entry(level, i, tx),
            )
            .on_pointer_move_local(move |s: &mut Studio, _, tx| {
                if let Some(menu) = &mut s.shell.popup {
                    menu.hover(level, i);
                }
                tx.instant();
            })
            .child(txt(
                title,
                font::BODY,
                tone,
                if headed { 36. } else { space::SM },
                9.,
            ));
            if headed && !drawing.is_empty() {
                row = row.child(icon(drawing, 16., tone).absolute(space::SM, 10.));
            }
            if entry == Submenu {
                row = row.child(icon("right", 14., LESS).absolute(WIDTH - 35., 11.));
            } else if !shortcut.is_empty() {
                row = row.child(txt(
                    shortcut,
                    font::CAPTION,
                    if enabled { LESS } else { LABEL.disabled },
                    WIDTH - 25. - shortcut.chars().count() as f32 * 7.,
                    9.,
                ));
            }
            panel = panel.child(row.absolute(space::XXS, y));
            y += metrics::COMMAND;
        }
        layer = layer.child(panel);
    }
    layer
}
