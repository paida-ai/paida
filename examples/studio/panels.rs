//! Home and project menus. Mock provider choices never read credentials or make network requests.
use super::*;
use Dialog as D;
use overlay::option;

pub fn view(s: &Desk, w: f32, h: f32) -> El {
    let mut pane = el().size(w, h);
    match s.dialog {
        D::Skills => {
            for (i, t) in SKILLS.into_iter().enumerate() {
                pane = pane.child(
                    option(t, "prompt", w, move |s| s.set_draft(&format!("/ {t}  ")))
                        .absolute(0., i as f32 * 44.),
                );
            }
        }
        D::Help => {
            for (i, (name, keys)) in [
                ("回到首页", "⌘ 0"),
                ("快速查找", "⌘ K"),
                ("打开画布", "⌘ T"),
                ("切换标签", "Ctrl Tab"),
                ("恢复上次关闭的标签", "⌘ ⇧ T"),
                ("适应画布", "F"),
                ("播放或暂停", "空格"),
                ("退出当前预览", "Esc"),
            ]
            .into_iter()
            .enumerate()
            {
                let y = i as f32 * 37.;
                pane = pane
                    .child(txt(name, font::BODY, INK, 5., y + 5.))
                    .child(txt(keys, 13., LESS, w - 114., y + 5.));
            }
            pane = pane.child(txt(
                "Windows 与 Linux 使用 Ctrl。所有更改只保留到退出样板。",
                12.,
                MUTED,
                5.,
                h - 30.,
            ));
        }
        D::Project | D::BoardList | D::Search => return jump(s, w, h),
        D::ChatReference | D::Reference | D::AddShot => return picker(s, w, h),
        D::Folder => return folder(s, w, h),
        D::Memory => {
            pane = pane
                .child(txt(
                    "写下整部作品要保持一致的要求",
                    font::BODY,
                    LESS,
                    0.,
                    0.,
                ))
                .child(
                    rect(0., 35., w, h - 102., 11., BG).child(
                        edit(
                            "memory",
                            &s.book().memory,
                            |s| {
                                let p = s.book_id();
                                &mut s.projects[p].memory
                            },
                            "例如，所有站台夜景都用低饱和冷光",
                            w - 28.,
                            h - 131.,
                            14.,
                        )
                        .return_inserts_newline(true)
                        .absolute(14., 14.),
                    ),
                )
                .child(
                    btn("close-memory", "完成", 98., 34., true, |s| s.dismiss())
                        .absolute(w - 98., h - 41.),
                );
        }
        D::BoardName => {
            return pane
                .child(
                    rect(0., 0., w, 43., 9., BG).child(
                        edit(
                            "board-name",
                            &s.paper,
                            |s| &mut s.paper,
                            "项目名称",
                            w - 26.,
                            27.,
                            14.,
                        )
                        .single_line()
                        .on_submit(|s: &mut Desk, _| s.commit_board_name())
                        .absolute(13., 11.),
                    ),
                )
                .child(
                    btn("rename-confirm", "确定", 96., 34., true, |s| {
                        s.commit_board_name()
                    })
                    .absolute(w - 96., h - 40.),
                );
        }
        D::Scene => {
            let hint = "剧集名称";
            pane = pane
                .child(
                    rect(0., 2., w, h - 66., 10., BG).child(
                        edit(
                            "paper",
                            &s.paper,
                            |s| &mut s.paper,
                            hint,
                            w - 24.,
                            h - 89.,
                            14.,
                        )
                        .single_line()
                        .on_submit(|s: &mut Desk, _| s.finish_note())
                        .absolute(12., 12.),
                    ),
                )
                .child(
                    btn("save-paper", "确定", 93., 35., true, |s| s.finish_note())
                        .absolute(w - 93., h - 41.),
                );
        }
        _ => {}
    }
    pane
}
impl Desk {
    fn finish_note(&mut self) {
        let value = self.paper.text.trim().to_owned();
        if value.is_empty() {
            return self.alert("请先填写内容");
        }
        self.paper = TextEdit::new("");
        {
            let id = self.book_id();
            let n = self.projects[id].episodes.len();
            self.projects[id].episodes.push(Sequence::empty(&value, ""));
            self.open_episode(n, Stage::Script);
        }
    }
    pub fn pick_art(&mut self, art: usize) {
        if self.dialog == D::ChatReference {
            return self.quote(art);
        }
        if self.is_canvas()
            && let Some(i) = self.edit_ui().pending_ref.take()
        {
            self.dismiss();
            self.attach_ref(i, art);
            return;
        }
        let adding = self.dialog == D::AddShot;
        self.dialog = D::None;
        if adding {
            return self.put_shot(art, true);
        }
        match self.tabs.active {
            Page::Home => {
                self.home.reference = Some(art);
                if self.home.section != Section::Studio {
                    self.section(Section::Create)
                }
            }
            Page::Canvas(_) => self.place_art(art),
            Page::Generate(mode) => self.material(mode, art),
            Page::Drama(_) if self.stage() == Stage::Graph => self.place_art(art),
            Page::Drama(id) if self.stage() == Stage::Assets => {
                let art_list = &mut self.projects[id].assets;
                if !art_list.contains(&art) {
                    art_list.push(art)
                }
                self.active().library_filter = 0;
                self.alert("已加入本剧资产");
            }
            Page::Drama(_) if self.stage() == Stage::Board && !self.sequence().shots.is_empty() => {
                let refs = &mut self.shot_mut().reference;
                if !refs.contains(&art) {
                    refs.push(art);
                }
                self.alert("已加入当前片段参考");
            }
            _ => self.quote(art),
        }
    }
    pub fn place_art(&mut self, art: usize) {
        let title = self.display_name(art).to_owned();
        let b = self.board_id();
        if self.stage_ui().placement.is_none()
            && self.stage_ui().source.is_none()
            && let Some(i) = self.state().selected
            && self.boards[b].alive(i)
            && self.boards[b].nodes[i].art == graph::EMPTY
        {
            if self.boards[b].nodes[i].kind != graph::Kind::media(art) {
                self.attach_ref(i, art);
            } else {
                self.boards[b].fill_empty(i, art, title);
                self.sync_assets(b);
            }
        } else {
            self.add_node(art, &title);
        }
    }
}

fn jump(s: &Desk, w: f32, h: f32) -> El {
    let search = s.dialog == D::Search;
    let canvas = s.dialog == D::BoardList;
    let mut body = el().size(w, h);
    let mut y = 0.;
    if search {
        body = body.child(
            rect(0., 0., w, 42., 9., BG).child(
                edit(
                    "search",
                    &s.search,
                    |s| &mut s.search,
                    "输入短剧、画布或素材名称",
                    w - 32.,
                    28.,
                    14.,
                )
                .absolute(16., 11.),
            ),
        );
        y += 57.;
    }
    let term = if search {
        s.search.text.trim().to_lowercase()
    } else {
        String::new()
    };
    let items = s.recents(false);
    for (i, (art, name, page)) in items.into_iter().enumerate() {
        if !name.to_lowercase().contains(&term)
            || canvas && !matches!(page, Page::Canvas(_))
            || y + 55. > h - 61.
        {
            continue;
        }
        if canvas
            && let (Page::Drama(owner), Page::Canvas(board)) = (s.tabs.active, page)
            && s.boards[board].owner != Some(owner)
        {
            continue;
        }
        let tag = match page {
            Page::Drama(_) => "短剧",
            _ => "画布",
        };
        body = body.child(
            hit(format!("switch-doc-{i}"), &name, w, 49., move |s| {
                if canvas
                    && let Page::Canvas(b) = page
                    && let Page::Drama(p) = s.tabs.active
                {
                    s.show_board(p, b);
                } else {
                    s.visit(page)
                }
            })
            .hover(c(PAPER))
            .radius(7.)
            .child(s.img(art, 4., 5., 61., 37., 6.))
            .child(txt(trim(&name, 19), 14., INK, 81., 12.))
            .child(txt(tag, font::CAPTION, MUTED, w - 51., 13.))
            .absolute(0., y),
        );
        y += 52.;
    }
    if search {
        for (name, art, kind) in IMAGES {
            if !name.contains(&term) || y + 40. > h - 52. {
                continue;
            }
            body = body.child(
                option(&format!("{name}    ·    {kind}"), "image", w, move |s| {
                    s.dialog = D::Asset(art)
                })
                .absolute(0., y),
            );
            y += 42.;
        }
        if y <= 57. {
            body = body.child(txt("未找到匹配内容", font::CONTROL, MUTED, 12., 98.));
        }
    }
    body.child(
        btn("make-canvas", "新建画布", 110., 35., true, |s| {
            s.start_in_project()
        })
        .absolute(w - 110., h - 41.),
    )
    .child(btn("show-all", "全部画布", 100., 35., false, |s| s.shelf(1)).absolute(0., h - 41.))
    .child(
        btn("show-drama", "全部短剧", 100., 35., false, |s| {
            s.shelf(2)
        })
        .absolute(109., h - 41.),
    )
}
fn picker(s: &Desk, w: f32, h: f32) -> El {
    let mut body = el().size(w, h);
    let cw = (w - 40.) / 5.;
    let ch = (h - 68.) / 3.;
    for (i, (name, pic, kind)) in s
        .assets()
        .into_iter()
        .filter(|(_, art, _)| s.creation().is_none() || !TAKES.contains(art))
        .take(15)
        .enumerate()
    {
        body = body.child(
            hit(format!("pick-media-{i}"), name, cw, ch, move |s| {
                s.pick_art(pic)
            })
            .hover(c(PAPER))
            .radius(9.)
            .child(s.img(pic, 0., 0., cw, cw * 0.5625, 8.))
            .child(txt(trim(name, 9), 12., INK, 4., cw * 0.5625 + 5.))
            .child(txt(kind, font::MICRO, MUTED, 4., cw * 0.5625 + 25.))
            .absolute((i % 5) as f32 * (cw + 10.), (i / 5) as f32 * ch),
        );
    }
    body.child(
        action("source-local", "选择本机图片", 130., 34., |s, tx| {
            local::choose(tx, s.linked_folder().cloned())
        })
        .center()
        .radius(7.)
        .fill(c(PAPER))
        .hover(c(HOVER))
        .child(label("选择本机图片", font::BODY, INK))
        .absolute(0., h - 40.),
    )
}
fn folder(s: &Desk, w: f32, h: f32) -> El {
    let mut body=el().size(w,h).child(label("从最近关联的文件夹选图，或将图片直接拖入画布。只读取你选中的图片，不扫描目录或写入原文件。",font::CONTROL,LESS).w(w-5.).wrap().absolute(0.,3.));
    for (i, p) in s.home.folders.iter().enumerate().rev().take(3) {
        let path = p.clone();
        let n = s.home.folders.len() - 1 - i;
        let title = p.file_name().unwrap_or_default().to_string_lossy();
        let location = action(
            format!("reveal-{i}"),
            "在文件管理器打开",
            w - 48.,
            45.,
            move |s, tx| {
                if !path.is_dir() {
                    return s.alert("找不到这个文件夹");
                }
                if tx.open_path(&path).is_err() {
                    s.alert("当前系统无法打开该路径")
                }
            },
        )
        .hover(c(PAPER))
        .radius(radius::ELEMENT)
        .child(icon("folder", 18., LESS).absolute(7., 13.))
        .child(txt(trim(&title, 24), 13., INK, 35., 12.))
        .child(icon("open", 14., LESS).absolute(w - 76., 16.));
        body = body
            .child(location.absolute(0., 68. + n as f32 * 51.))
            .child(
                tool(
                    format!("unlink-{i}"),
                    "close",
                    "移除关联，保留文件",
                    31.,
                    31.,
                    move |s| {
                        let path = s.home.folders.remove(i);
                        for board in &mut s.boards {
                            if board.folder.as_ref() == Some(&path) {
                                board.folder = None;
                            }
                        }
                    },
                )
                .absolute(w - 37., 75. + n as f32 * 51.),
            );
    }
    if s.home.folders.is_empty() {
        body = body.child(
            rune::col()
                .size(w, 108.)
                .absolute(0., 75.)
                .radius(radius::MENU)
                .fill(c(LAYER))
                .center()
                .child(icon("folder", 29., BLUE))
                .child(center("尚未关联本机目录", font::BODY, LESS, w, 37.)),
        );
    }
    let pick = action("local-image-import", "选择图片", 120., 36., |s, tx| {
        local::choose(tx, s.linked_folder().cloned())
    })
    .center()
    .fill(c(PAPER))
    .hover(c(HOVER))
    .radius(radius::ELEMENT)
    .child(label("选择图片", font::BODY, INK));
    body = body.child(pick.absolute(0., h - 41.));
    let button = action("link-folder", "选择文件夹", 126., 36., |s, tx| {
        s.connect_folder(tx)
    })
    .center()
    .fill(c(INK))
    .hover(c(LESS))
    .radius(radius::ELEMENT)
    .child(label("选择文件夹", font::BODY, ON_PRIMARY));
    body.child(button.absolute(w - 126., h - 41.))
}
