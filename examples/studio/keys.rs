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
pub fn editing(tx: &Tx) -> bool {
    tx.focused().is_some_and(|v| {
        [
            "idea",
            "ask",
            "filter",
            "library-search",
            "creation-brief",
            "provider-",
            "pref-search",
            "drama-idea",
            "scene-text",
            "brief-",
            "edit-text-",
            "edit-cell-",
            "node-prompt-",
            "editing-title",
        ]
        .iter()
        .any(|kind| v.contains(kind))
    })
}
pub fn key(s: &mut Desk, e: &KeyEvent, tx: &mut Tx) -> bool {
    tx.instant();
    if s.dialog != Dialog::None {
        if e.key == Key::Escape {
            if matches!(s.dialog, Dialog::Settings(_)) && s.providers.sheet.take().is_some() {
                return true;
            }
            s.dismiss();
            return true;
        }
        if s.dialog == Dialog::Zoom && matches!(&e.key,Key::Text(v) if v==" ") {
            s.play_key();
            return true;
        }
        return false;
    }
    if let Some(mode) = s.creation() {
        if e.key == Key::Escape {
            let g = s.generator_mut(mode);
            if g.popup.take().is_some() {
                return true;
            }
            if g.expanded {
                g.expanded = false;
                return true;
            }
        }
        if (e.mods.ctrl || e.mods.cmd) && e.key == Key::Enter {
            s.plan_creation(mode);
            return true;
        }
    }
    if s.is_canvas() && e.key == Key::Escape && s.state().library.menu.is_some() {
        s.active().library.menu = None;
        return true;
    }
    if s.is_canvas() && s.popup_key(e, tx) {
        return true;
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
    if editing(tx) {
        if e.key == Key::Escape && s.is_canvas() && s.stage_ui().focus_name.is_some() {
            s.edit_ui().focus_name = None;
            return true;
        }
        return false;
    }
    let board = matches!(s.tabs.active, Page::Canvas(_)) || s.stage() == Stage::Graph;
    if board && e.is_command('z') {
        s.undo_board(e.mods.shift);
        return true;
    }
    if board && e.is_command('c') {
        s.copy_nodes();
        return true;
    }
    if board && e.is_command('v') && s.paste.is_some() {
        s.paste_nodes();
        return true;
    }
    if board && e.is_command('d') {
        if !s.selected_nodes().is_empty() {
            s.copy_nodes();
            s.paste_nodes()
        }
        return true;
    }
    if board && e.is_command('a') {
        s.set_selection(
            (0..s.board().nodes.len())
                .filter(|i| s.board().alive(*i))
                .collect(),
        );
        return true;
    }
    if board && e.is_command('y') {
        s.undo_board(true);
        return true;
    }
    if e.mods.cmd || e.mods.ctrl {
        return false;
    }
    match &e.key {
        Key::Escape if board => {
            if s.stage_ui().source.is_some() || s.stage_ui().target.is_some() || s.stage_ui().drag {
                s.cancel_board_action();
            } else {
                s.clear_selection();
                s.stop_media();
            }
        }
        Key::Escape if s.stage() == Stage::Shot => s.change_stage(Stage::Board),
        Key::Text(k) if k == " " && (board || s.playing_view()) => {
            if !s.space {
                s.play_key()
            }
        }
        Key::Text(k) if k == "m" && (board || s.playing_view()) => s.tv.silence(),
        Key::Text(k) if k == "f" && board => s.fit(),
        Key::Text(k) if k == "f" && s.playing_view() => s.dialog = Dialog::Zoom,
        Key::Text(k) if k == "t" && board => s.make_node(graph::Kind::Text, tx),
        Key::Text(k) if k == "i" && board => s.make_node(graph::Kind::Image, tx),
        Key::Text(k) if k == "n" && board => s.make_node(graph::Kind::Video, tx),
        Key::Text(k) if k == "h" && board => s.edit_ui().hand = true,
        Key::Text(k) if k == "v" && board => s.edit_ui().hand = false,
        Key::Text(k) if k == "-" && board => s.zoom(1. / 1.2, 0., 0.),
        Key::Text(k) if (k == "=" || k == "+") && board => s.zoom(1.2, 0., 0.),
        Key::Backspace | Key::Delete if board => s.delete_nodes(),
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
