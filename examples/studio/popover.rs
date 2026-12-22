//! Pointer-anchored menus share the same node factory as shortcuts and the left toolbar.
use super::*;
use graph::{Eye, Kind};
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Panel {
    Create,
    Empty,
    Subject,
    Scene,
    More,
    Pointer,
    Project,
    Node,
    Zoom,
    Provider,
    Options,
    Reference,
}
#[derive(Clone, Copy)]
pub struct Menu {
    pub panel: Panel,
    pub at: [f32; 2],
    pub cursor: usize,
}
#[derive(Clone, Copy)]
enum Cmd {
    Make(Kind),
    Open(Panel),
    Import,
    Assets,
    Templates,
    Undo,
    Redo,
    Paste,
    Copy,
    Duplicate,
    Remove,
    Rename,
    Fit,
    Scale(f32),
    Editor,
    Folder,
    Gallery,
    Timeline,
    Drama,
    Full,
    Connect,
    Chat,
    Select,
    Hand,
    Tone,
    FromBoard,
    Camera,
    UploadRef,
    Supplier(usize),
    Guide,
}
#[derive(Clone)]
struct Line {
    icon: &'static str,
    label: String,
    code: Cmd,
    allowed: bool,
    active: bool,
}
impl Line {
    fn new(icon: &'static str, label: impl Into<String>, code: Cmd) -> Self {
        Self {
            icon,
            label: label.into(),
            code,
            allowed: true,
            active: false,
        }
    }
    fn enabled(mut self, enabled: bool) -> Self {
        self.allowed = enabled;
        self
    }
    fn selected(mut self, on: bool) -> Self {
        self.active = on;
        self
    }
}
impl Desk {
    pub fn popup(&mut self, panel: Panel, at: [f32; 2]) {
        self.edit_ui().menu = Some(Menu {
            panel,
            at,
            cursor: 0,
        });
        self.toast = None;
    }
    pub fn new_at(&mut self, eye: Eye, at: [f32; 2]) {
        self.edit_ui().placement = Some(eye.world(at));
        self.popup(Panel::Create, at);
    }
    pub fn choose_reference(&mut self, i: usize) {
        self.edit_ui().menu = None;
        self.edit_ui().pending_ref = Some(i);
        self.dialog = Dialog::Reference;
    }
    fn lines(&self, menu: Menu) -> Vec<Line> {
        use Cmd::*;
        use Panel as P;
        let board = self.board();
        let row = Line::new;
        let selected = self.state().selected.and_then(|i| board.nodes.get(i));
        let has = selected.is_some_and(|n| n.filled());
        let can_paste = self.paste.is_some();
        let controls = [
            Line::new("redo", "重做", Redo).enabled(board.history.can_redo()),
            Line::new("undo", "撤销", Undo).enabled(board.history.can_undo()),
        ];
        match menu.panel {
            P::Create => vec![
                row("text", "文本", Make(Kind::Text)),
                row("image", "图片", Make(Kind::Image)),
                row("video", "视频", Make(Kind::Video)),
                row("sound", "音频", Make(Kind::Audio)),
                row("filmstrip", "时间线", Timeline),
                row("person", "主体", Open(P::Subject)),
                row("cube", "场景与取景", Open(P::Scene)),
                row("note", "便签", Make(Kind::Note)),
                row("canvas", "工作流模板", Templates),
                row("folder", "从资产库选择", Assets),
                row("export", "本地上传", Import),
            ],
            P::Empty => {
                let mut list = vec![
                    row("add", "新建节点", Open(P::Create)),
                    row("folder", "从资产库选择", Assets),
                    row("export", "本地上传", Import),
                    row("canvas", "工作流模板", Templates),
                    row("person", "创建角色", Make(Kind::Actor)),
                    row("copy", "粘贴", Paste).enabled(can_paste),
                ];
                list.extend(controls);
                list
            }
            P::Subject => vec![
                row("person", "创建角色", Make(Kind::Actor)),
                row("globe", "创建场景", Make(Kind::Place)),
                row("folder", "从资产库选择", Assets),
            ],
            P::Scene => vec![
                row("cube", "新建场景节点", Make(Kind::Place)),
                row("globe", "全景取景", Camera),
            ],
            P::More => {
                let mut items = vec![
                    row("note", "便签", Make(Kind::Note)),
                    row("clip", "短剧工作室", Drama),
                    row("palette", "切换画布配色", Tone),
                    row("keyboard", "快捷键", Guide),
                ];
                items.extend(controls);
                items
            }
            P::Project => vec![
                row("pencil", "重命名项目", Rename),
                row("folder", "连接本地文件夹", Folder),
                row("frame", "切换画布", Gallery),
                row("clip", "进入短剧工作室", Drama),
                row("fit", "适应视野", Fit),
            ],
            P::Node => vec![
                row("at", "添加到对话", Chat),
                row("pencil", "重命名节点", Rename),
                row("expand", "查看素材", Full).enabled(has),
                row("board", "作为分镜候选", Editor).enabled(has),
                row("link", "连接到其他节点", Connect),
                row("copy", "复制", Copy),
                row("layers", "创建副本", Duplicate),
                row("trash", "删除", Remove),
            ],
            P::Pointer => vec![
                row("select", "选择与框选", Select).selected(!self.stage_ui().hand),
                row("hand", "平移画布", Hand).selected(self.stage_ui().hand),
                row("fit", "适应视野", Fit),
                row("palette", "切换明暗", Tone),
                row("keyboard", "快捷键", Guide),
            ],
            P::Zoom => vec![
                row("fit", "适应视野", Fit),
                row("add", "放大", Scale(1.2)),
                row("minus", "缩小", Scale(1. / 1.2)),
                row("reset", "实际大小 100%", Scale(0.)),
            ],
            P::Provider => {
                let Some(n) = selected else { return vec![] };
                panels::PROVIDERS
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i >= 2 || (*i == 1) == (n.kind == Kind::Video))
                    .map(|(i, (name, _))| {
                        Line::new(
                            if i < 2 { n.kind.glyph() } else { "cube" },
                            *name,
                            Supplier(i),
                        )
                        .selected(n.provider == i)
                    })
                    .collect()
            }
            P::Options => vec![],
            P::Reference => vec![
                row("select", "从画布选择", FromBoard).enabled(board.count() > 1),
                row("assets", "从资产库选择", Assets),
                row("export", "本机图片", UploadRef),
            ],
        }
    }
    fn handle_line(&mut self, menu: Menu, k: usize, tx: &mut Tx) {
        use Cmd::*;
        let Some(line) = self.lines(menu).get(k).cloned() else {
            return;
        };
        if !line.allowed {
            return;
        }
        self.edit_ui().menu = None;
        let index = self.state().selected;
        let is_node = menu.panel == Panel::Node;
        match line.code {
            Make(kind) => self.make_node(kind, tx),
            Open(panel) => self.popup(panel, menu.at),
            Import => local::choose(tx, self.linked_folder().cloned()),
            Assets => {
                if menu.panel == Panel::Reference
                    && let Some(i) = index
                {
                    self.choose_reference(i)
                } else {
                    self.dialog = Dialog::Reference
                }
            }
            UploadRef => {
                self.edit_ui().pending_ref = index;
                local::choose(tx, self.linked_folder().cloned());
            }
            Templates => self.dialog = Dialog::Templates,
            Undo | Redo => self.undo_board(matches!(line.code, Redo)),
            Copy => {
                self.copy_nodes();
                self.alert("已复制，可在画布上粘贴")
            }
            Paste => self.paste_nodes(),
            Duplicate => {
                self.copy_nodes();
                self.paste_nodes()
            }
            Remove => self.delete_nodes(),
            Rename if is_node => {
                if let Some(i) = index {
                    self.node_name(i, tx)
                }
            }
            Rename => {
                self.rename_board();
                tx.focus("board-name", false)
            }
            Fit => self.fit(),
            Scale(v) => {
                if v == 0. {
                    self.set_zoom(1.)
                } else {
                    self.zoom(v, 0., 0.)
                }
            }
            Tone => self.light_canvas = !self.light_canvas,
            Editor => {
                if let Some(i) = index {
                    self.put_shot(self.board().nodes[i].art, false)
                }
            }
            Folder => self.connect_folder(tx),
            Gallery => self.dialog = Dialog::BoardList,
            Timeline => self.change_stage(Stage::Cut),
            Drama => self.join_drama(),
            Full => self.dialog = Dialog::Zoom,
            Chat => {
                if let Some(i) = index {
                    self.node_ref(i)
                }
            }
            Connect => self.edit_ui().source = index,
            FromBoard => {
                self.edit_ui().target = index;
                self.alert("点选画布中的参考节点，Esc 取消")
            }
            Camera => self.dialog = Dialog::Panorama,
            Select => self.edit_ui().hand = false,
            Hand => self.edit_ui().hand = true,
            Guide => self.dialog = Dialog::Help,
            Supplier(provider) => {
                if let Some(i) = index {
                    self.board_mut().nodes[i].provider = provider;
                }
            }
        }
        tx.instant()
    }
    pub fn popup_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(mut m) = self.stage_ui().menu else {
            return false;
        };
        if m.panel == Panel::Options {
            if matches!(e.key, Key::Escape | Key::Enter) {
                self.edit_ui().menu = None;
                return true;
            }
            return false;
        }
        let lines = self.lines(m);
        if lines.is_empty() {
            self.cancel_board_action();
            return true;
        }
        match &e.key {
            Key::Escape => self.cancel_board_action(),
            Key::Enter => self.handle_line(m, m.cursor, tx),
            Key::Down | Key::Up => {
                let dir = if e.key == Key::Up { lines.len() - 1 } else { 1 };
                for _ in 0..lines.len() {
                    m.cursor = (m.cursor + dir) % lines.len();
                    if lines[m.cursor].allowed {
                        break;
                    }
                }
                self.edit_ui().menu = Some(m);
            }
            _ => return false,
        }
        true
    }
}
pub fn view(s: &Desk, menu: Menu, w: f32, h: f32) -> El {
    if menu.panel == Panel::Options
        && let Some(i) = s.state().selected
    {
        return composer::settings(s, menu.at, w, h, i);
    }
    let list = s.lines(menu);
    let create = menu.panel == Panel::Create;
    let title = if create { 31. } else { 0. };
    let tw = if menu.panel == Panel::Provider {
        235.
    } else {
        200.
    };
    let gap = if create { 10. } else { 0. };
    let each = ((h - title - gap - 106.) / list.len().max(1) as f32).clamp(28., 39.);
    let th = list.len() as f32 * each + 14. + title + gap;
    let [px, py] = menu.at;
    let left = if px + tw + 12. > w { px - tw } else { px };
    let top = if py + th > h - 7. {
        (py - th).max(h - th - 8.)
    } else {
        py
    };
    let x = left.clamp(8., w - tw - 8.);
    let y = top.clamp(61., (h - th - 8.).max(61.));
    let mut root = overlay::popup(x, y, tw, th)
        .key("canvas-popover")
        .role("dialog")
        .modal(true, |s: &mut Desk| s.cancel_board_action())
        .fill(c(0x222223));
    if create {
        root = root.child(txt("新建节点", 12., MUTED, 16., 11.));
    }
    for (i, l) in list.into_iter().enumerate() {
        let top = 7. + title + each * i as f32 + if create && i >= 8 { gap } else { 0. };
        if create && i == 8 {
            root = root.child(border(14., top - 5., tw - 28., 1.).fill(c(0x353535)))
        }
        let hue = if l.allowed { INK } else { 0x69696b };
        let mut option = action(
            format!("menu-item-{i}"),
            &l.label,
            tw - 12.,
            each - 1.,
            move |s, tx| s.handle_line(menu, i, tx),
        )
        .radius(7.)
        .hover(c(0x353536))
        .child(icon(l.icon, 16., hue).absolute(10., (each - 16.) / 2.))
        .child(txt(&l.label, 13., hue, 34., (each - 19.) / 2.));
        if menu.cursor == i && menu.cursor != 0 {
            option = option.fill(c(0x323234))
        }
        if matches!(l.code, Cmd::Open(_)) || l.active {
            option = option.child(
                icon(
                    if l.active { "check" } else { "right" },
                    15.,
                    if l.active { BLUE } else { MUTED },
                )
                .absolute(tw - 38., (each - 16.) / 2.),
            );
        }
        if !l.allowed {
            option = option.inert()
        }
        root = root.child(option.absolute(6., top));
    }
    root
}
