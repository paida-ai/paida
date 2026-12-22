//! Desktop commands. Reserve typing, composition and text-editing chords for Rune's native fields.
use super::*;
use rune::MenuItem;

pub fn menu() -> Vec<MenuItem<Desk>> {
    vec![
        MenuItem::about("关于拍嗒设计预览", |s: &mut Desk, _| {
            s.dialog = Dialog::Settings(3)
        })
        .id("review-info"),
        MenuItem::new("新建画布项目", |s: &mut Desk, _| s.start())
            .menu("文件")
            .id("start-board"),
        MenuItem::new("新建对话创作", |s: &mut Desk, _| s.new_chat(""))
            .menu("文件")
            .id("start-chat"),
        MenuItem::new("打开项目…", |s: &mut Desk, _| {
            s.dialog = Dialog::Project
        })
        .menu("文件")
        .id("open-book"),
        MenuItem::new("关联本地文件夹…", |s: &mut Desk, _| {
            s.dialog = Dialog::Folder
        })
        .menu("文件")
        .id("choose-dir"),
        MenuItem::new("返回首页", |s: &mut Desk, _| s.visit(Page::Home))
            .menu("视图")
            .id("show-home"),
        MenuItem::new("上一个标签页", |s: &mut Desk, _| {
            s.visit(s.tabs.cycle(-1))
        })
        .menu("视图")
        .id("back-tab"),
        MenuItem::new("下一个标签页", |s: &mut Desk, _| {
            s.visit(s.tabs.cycle(1))
        })
        .menu("视图")
        .id("next-tab"),
        MenuItem::new("重新打开关闭的标签页", |s: &mut Desk, _| {
            s.reopen()
        })
        .menu("视图")
        .id("undo-close"),
        MenuItem::new("任务中心", |s: &mut Desk, _| s.dialog = Dialog::Tasks)
            .menu("视图")
            .id("queue"),
        MenuItem::new("偏好设置…", |s: &mut Desk, _| {
            s.dialog = Dialog::Settings(0)
        })
        .menu("视图")
        .id("preferences"),
        MenuItem::new("帮助与快捷键", |s: &mut Desk, _| {
            s.dialog = Dialog::Help
        })
        .menu("帮助")
        .id("shortcuts"),
    ]
}
impl Desk {
    fn reopen(&mut self) {
        if let Some(key) = self.tabs.last_closed() {
            self.visit(key)
        } else {
            self.alert("没有刚关闭的标签页")
        }
    }
    pub fn playing_view(&self) -> bool {
        matches!(self.tabs.active, Page::Drama(_))
            && matches!(self.stage(), Stage::Shot | Stage::Cut)
            && !self.sequence().shots.is_empty()
    }
    fn play_key(&mut self) {
        if self.playing_view() {
            self.toggle_screen()
        } else if let Some(n) = self.state().selected
            && self.board().nodes.get(n).is_some()
        {
            self.toggle_node(n)
        }
    }
}
pub fn key(s: &mut Desk, e: &KeyEvent, tx: &mut Tx) -> bool {
    tx.instant();
    if s.dialog != Dialog::None {
        if e.key == Key::Escape {
            s.dismiss();
            return true;
        }
        if s.dialog == Dialog::Zoom && matches!(&e.key,Key::Text(v) if v==" ") {
            s.play_key();
            return true;
        }
        return false;
    }
    if e.mods.ctrl && e.key == Key::Tab {
        s.visit(s.tabs.cycle(if e.mods.shift { -1 } else { 1 }));
        return true;
    }
    if e.is_command('0') {
        s.visit(Page::Home);
        return true;
    }
    if e.is_command('w') && s.tabs.active != Page::Home {
        s.close_page(s.tabs.active);
        return true;
    }
    if e.is_command('k') {
        s.dialog = Dialog::Search;
        tx.focus("search", false);
        return true;
    }
    if e.is_command('o') {
        s.dialog = Dialog::Project;
        return true;
    }
    if e.is_command('t') {
        if e.mods.shift {
            s.reopen()
        } else {
            s.start()
        }
        return true;
    }
    if e.is_command('n') {
        s.new_chat("");
        return true;
    }
    if e.is_command(',') {
        s.dialog = Dialog::Settings(0);
        return true;
    }
    if tx.focused().is_some_and(|key| {
        [
            "idea",
            "ask",
            "filter",
            "drama-idea",
            "scene-text",
            "brief-",
        ]
        .iter()
        .any(|kind| key.contains(kind))
    }) {
        return false;
    }
    let board = matches!(s.tabs.active, Page::Canvas(_)) || s.stage() == Stage::Graph;
    if board && e.is_command('z') {
        let b = s.board_id();
        s.boards[b].undo_drag();
        return true;
    }
    if e.mods.cmd || e.mods.ctrl {
        return false;
    }
    match &e.key {
        Key::Escape if board => {
            let b = s.board_id();
            s.boards[b].from = None;
            s.active().selected = None;
            s.stop_media();
        }
        Key::Escape if s.stage() == Stage::Shot => s.change_stage(Stage::Board),
        Key::Text(k) if k == " " && (board || s.playing_view()) => s.play_key(),
        Key::Text(k) if k == "m" && (board || s.playing_view()) => s.tv.silence(),
        Key::Text(k) if k == "f" && board => s.fit(),
        Key::Text(k) if k == "f" && s.playing_view() => s.dialog = Dialog::Zoom,
        Key::Text(k) if k == "t" && board => {
            s.paper = TextEdit::new("");
            s.dialog = Dialog::Note
        }
        Key::Text(k) if k == "i" && board => s.add_node(graph::EMPTY, "图片节点"),
        Key::Text(k) if k == "n" && board => s.add_node(graph::EMPTY, "视频节点"),
        Key::Left | Key::Right if s.playing_view() => {
            let (now, total) = s.time_display();
            s.locate_time(
                (now + if e.key == Key::Right {
                    1. / 24.
                } else {
                    -1. / 24.
                })
                .clamp(0., total),
            );
        }
        _ => return false,
    }
    true
}
