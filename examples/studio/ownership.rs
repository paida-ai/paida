//! A loose board is a document. It only gains an owning film when the user explicitly
//! enters production, and it can never take over a different film's working canvas.
use super::*;
impl Desk {
    pub fn new_board(&mut self, owner: Option<usize>) -> usize {
        let stem = if owner.is_none() {
            "未命名项目"
        } else {
            "未命名画布"
        };
        let mut number = 1;
        let title = loop {
            let v = if number == 1 {
                stem.to_owned()
            } else {
                format!("{stem} {number}")
            };
            if !self.boards.iter().any(|b| b.title == v) {
                break v;
            }
            number += 1;
        };
        let i = self.boards.len();
        let mut board = graph::Board::empty(title);
        board.owner = owner;
        self.boards.push(board);
        i
    }
    pub fn start(&mut self) {
        let id = self.new_board(None);
        self.visit(Page::Canvas(id));
        self.intro = 0.01;
        self.cue = Timer::default();
    }
    pub fn start_in_project(&mut self) {
        if let Page::Drama(p) = self.tabs.active {
            let id = self.new_board(Some(p));
            self.show_board(p, id);
        } else {
            self.start()
        }
    }
    pub fn show_board(&mut self, p: usize, b: usize) {
        if self.boards[b].owner != Some(p) {
            self.alert("这张画布属于另一部作品");
            return;
        }
        let last = self.projects[p].board;
        self.visit(Page::Drama(p));
        if last != b {
            // Each canvas in the production view keeps its own camera.
            let view = self.view_snapshot();
            self.boards[last].stored_view = Some(view);
            let saved = self.boards[b].stored_view;
            self.projects[p].board = b;
            self.reset_board();
            if let Some((scale, pan, frame)) = saved {
                let a = self.active();
                a.zoom = scale;
                a.pan = pan;
                a.frame = frame;
            }
        }
        self.change_stage(Stage::Graph);
    }
    fn view_snapshot(&self) -> graph::SavedView {
        let st = self.state();
        (st.zoom, st.pan, st.frame)
    }
    pub fn reset_board(&mut self) {
        self.fit();
        self.active().selected = None;
        self.active().canvas = Default::default();
    }
    pub fn join_drama(&mut self) {
        let b = self.board_id();
        let owner = self.boards[b].owner.unwrap_or_else(|| {
            let p = self.projects.len();
            let assets = self.boards[b].materials();
            self.projects.push(Drama {
                memory: TextEdit::new(""),
                title: self.boards[b].title.clone(),
                episodes: vec![Sequence::empty("第一集", "")],
                episode: 0,
                board: b,
                assets,
            });
            self.boards[b].owner = Some(p);
            p
        });
        self.sync_assets(b);
        self.show_board(owner, b);
        self.active().agent = !self.board().is_empty();
    }
    pub fn sync_assets(&mut self, b: usize) {
        if let Some(p) = self.boards[b].owner {
            let assets = &mut self.projects[p].assets;
            for art in self.boards[b].materials() {
                if !assets.contains(&art) {
                    assets.push(art)
                }
            }
        }
    }
    pub fn linked_folder(&self) -> Option<&std::path::PathBuf> {
        if self.is_canvas() {
            self.board().folder.as_ref()
        } else {
            self.home.folders.last()
        }
    }
    pub fn connect_folder(&mut self, tx: &mut Tx) {
        let id = self.is_canvas().then(|| self.board_id());
        tx.open_folder(
            rune::FileDialogOptions {
                title: "选择素材所在的文件夹".into(),
                directory: self.linked_folder().cloned(),
                add_to_recent: false,
                ..Default::default()
            },
            move |s: &mut Desk, result, tx| {
                match result {
                    Ok(Some(path)) => {
                        if let Some(id) = id {
                            s.boards[id].folder = Some(path.clone())
                        }
                        s.home.folders.retain(|p| p != &path);
                        s.home.folders.push(path);
                        s.dialog = Dialog::Folder;
                    }
                    Err(_) => s.alert("暂时无法打开文件夹选择器"),
                    _ => {}
                }
                tx.instant();
            },
        )
    }
    pub fn is_canvas(&self) -> bool {
        matches!(self.tabs.active, Page::Canvas(_))
            || matches!(self.tabs.active, Page::Drama(_)) && self.stage() == Stage::Graph
    }
    pub fn rename_board(&mut self) {
        self.paper = TextEdit::new(&self.board().title);
        self.dialog = Dialog::BoardName;
    }
    pub fn commit_board_name(&mut self) {
        let name = trim(self.paper.text.trim(), 54);
        if name.is_empty() {
            self.alert("请输入一个项目名");
            return;
        }
        let key = self.board_id();
        let old = self.boards[key].title.clone();
        if let Some(p) = self.boards[key].owner
            && self.projects[p].title == old
        {
            self.projects[p].title = name.clone()
        }
        self.boards[key].title = name;
        self.paper = TextEdit::default();
        self.dismiss()
    }
}
