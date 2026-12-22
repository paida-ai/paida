//! Pointer-anchored menus share the same node factory as shortcuts and the left toolbar.
use super::*;
use graph::{Eye, Kind};
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Panel {
    Create,
    Add,
    Director,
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
    trail: [Option<Panel>; 2],
    cursor: [Option<usize>; 3],
    focus: usize,
    pending: Option<(usize, usize, Option<f64>)>,
    branch_start: [Option<f64>; 2],
}
#[derive(Clone, Copy)]
enum Cmd {
    Make(Kind),
    Open(Panel),
    Director(usize),
    Sheet,
    Layer,
    Model,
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
            cursor: [None; 3],
            trail: [None; 2],
            focus: 0,
            pending: None,
            branch_start: [None; 2],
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
            P::Create | P::Add => {
                let mut list = vec![
                    row("text", "文本", Make(Kind::Text)),
                    row("image", "图片", Make(Kind::Image)),
                    row("video", "视频", Make(Kind::Video)),
                    row("sound", "音频", Make(Kind::Audio)),
                    row("filmstrip", "时间线", Timeline),
                    row("table", "表格", Sheet),
                    row("person", "主体", Make(Kind::Actor)),
                    row("cubes", "3D 模型", Model),
                    row("palette", "导演工具箱", Open(P::Director)),
                    row("cube", "导演台", Camera),
                    row("layers", "图层编辑", Layer),
                    row("note", "便签", Make(Kind::Note)),
                ];
                if menu.panel == P::Create {
                    list.extend([
                        row("canvas", "工作流模板", Templates),
                        row("folder", "从资产库选择", Assets),
                        row("export", "本地上传", Import),
                    ]);
                }
                list
            }
            P::Director => ["相机", "配色", "风格", "运镜"]
                .into_iter()
                .enumerate()
                .map(|(k, name)| row(["camera", "palette", "brush", "film"][k], name, Director(k)))
                .collect(),
            P::Empty => {
                let mut list = vec![
                    row("add", "新建节点", Open(P::Add)),
                    row("folder", "从资产库选择", Assets),
                    row("export", "本地上传", Import),
                    row("canvas", "工作流模板", Templates),
                    row("person", "角色造型室", Make(Kind::Actor)),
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
                    row("table", "表格", Sheet),
                    row("palette", "导演工具箱", Open(P::Director)),
                    row("layers", "图层编辑", Layer),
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
                self.providers
                    .capable(n.kind == Kind::Video)
                    .map(|i| {
                        Line::new(
                            if i < 2 { n.kind.glyph() } else { "cube" },
                            self.providers.name(i),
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
            Sheet => self.add_table(tx),
            Model => {
                let mut n = self.draft(Kind::Place, "3D 模型参考".into());
                n.prompt = TextEdit::new("以参考图为准，描述主体形体、材质、朝向和空间尺度。");
                let id = self.insert(n);
                tx.focus(format!("node-prompt-{id}"), false);
            }
            Layer => self.dialog = Dialog::Layers,
            Director(k) => {
                let text = [
                    "相机  ·  焦距与景别\n35 mm，平视中景，人物位于画面右侧三分之一。",
                    "配色  ·  画面基调\n冷色环境，窗边留一束暖光，控制亮部饱和度。",
                    "风格  ·  质感设计\n低反差胶片，保留皮肤纹理与自然颗粒。",
                    "运镜  ·  运动轨迹\n从中景缓慢前推至近景，镜头保持平视。",
                ][k];
                let mut n = self.draft(Kind::Text, ["相机", "配色", "风格", "运镜"][k].into());
                n.prompt = TextEdit::new(text).with_return_inserts_newline(true);
                let index = self.insert(n);
                tx.focus(format!("edit-text-{index}"), false);
            }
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
            Tone => self.theme(
                if self.render_dark.get() {
                    Appearance::Day
                } else {
                    Appearance::Night
                },
                tx,
            ),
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
}

#[path = "menu_stack.rs"]
mod stack;
pub use stack::view;
