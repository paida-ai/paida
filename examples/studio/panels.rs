//! Home and project menus. Mock provider choices never read credentials or make network requests.
use super::*;
use Dialog as D;
use overlay::option;
pub const PROVIDERS: [(&str, &str); 4] = [
    ("自定义图片接口", "文生图、参考图和局部修改"),
    ("自定义视频接口", "文生视频、图生视频"),
    ("ComfyUI", "工作流与输入映射"),
    ("Tela", "图片和视频生成"),
];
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
                pane = pane.child(txt(name, 13., INK, 5., y + 5.)).child(txt(
                    keys,
                    13.,
                    LESS,
                    w - 114.,
                    y + 5.,
                ));
            }
            pane = pane.child(txt(
                "Windows 与 Linux 使用 Ctrl。所有更改只保留到退出样板。",
                12.,
                MUTED,
                5.,
                h - 30.,
            ));
        }
        D::Settings(active) => return settings(s, w, h, active),
        D::Project | D::BoardList | D::Search => return jump(s, w, h),
        D::ChatReference | D::Reference | D::AddShot => return picker(s, w, h),
        D::Folder => return folder(s, w, h),
        D::Memory => {
            pane = pane
                .child(txt("写下整部作品要保持一致的要求", 13., LESS, 0., 0.))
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
fn settings(s: &Desk, w: f32, h: f32, k: usize) -> El {
    let mut pane = el().size(w, h).child(border(148., 0., 1., h - 4.));
    for (j, (ic, name)) in [
        ("service", "生成服务"),
        ("lock", "MCP 权限"),
        ("sliders", "创作偏好"),
        ("laptop", "关于预览"),
    ]
    .into_iter()
    .enumerate()
    {
        let row = option(name, ic, 132., move |s| s.dialog = D::Settings(j)).fill(c(if k == j {
            0x303033
        } else {
            SURF
        }));
        pane = pane.child(row.absolute(0., j as f32 * 44.));
    }
    let start = 177.;
    let col = w - start;
    let mut right = el().size(col, h);
    if k == 0 {
        right = right.child(title("生成服务", 16., 0., 2.)).child(txt(
            "以下为界面示例。拍嗒只连接你配置的服务。",
            13.,
            MUTED,
            0.,
            36.,
        ));
        for (i, (name, detail)) in PROVIDERS.into_iter().enumerate() {
            let on = i == s.service;
            let row = hit(format!("choose-provider-{i}"), name, col, 67., move |s| {
                s.service = i;
                s.alert("已选择演示服务")
            })
            .fill(c(0x242426))
            .border(1., c(if on { 0x5e899d } else { 0x303035 }))
            .hover(c(PAPER))
            .radius(11.)
            .child(
                icon(
                    ["image", "film", "canvas", "cube"][i],
                    20.,
                    if on { BLUE } else { LESS },
                )
                .absolute(16., 23.),
            )
            .child(title(name, 13., 52., 11.))
            .child(txt(detail, 12., MUTED, 52., 35.))
            .child(
                icon(
                    if on { "done" } else { "circle" },
                    18.,
                    if on { BLUE } else { MUTED },
                )
                .absolute(col - 38., 24.),
            );
            right = right.child(row.absolute(0., 79. + i as f32 * 75.));
        }
        right = right.child(
            label("本预览没有密钥输入框，不会连接真实接口。", 12., MUTED).absolute(0., h - 32.),
        );
    } else if k == 1 || k == 2 {
        let permissions = k == 1;
        let items = if permissions {
            [
                (2, "允许访问当前项目", "仅预览授权范围"),
                (3, "允许修改创作内容", "可操作节点、连线和选片"),
                (4, "允许提交生成", "费用提醒由本人设置"),
            ]
        } else {
            [
                (0, "显示对白字幕", "整集预览时显示已填写的对白"),
                (1, "悬停静音预览", "移开指针停止临时预览"),
                (5, "按额度提醒", "关闭时每次生成都要确认"),
            ]
        };
        right = right.child(title(
            if permissions {
                "MCP 访问范围"
            } else {
                "创作偏好"
            },
            16.,
            0.,
            2.,
        ));
        for (i, (num, name, note)) in items.into_iter().enumerate() {
            let on = s.settings[num];
            let disabled = permissions && num > 2 && !s.settings[num - 1];
            let row = hit(format!("setting-{num}"), name, col, 74., move |s| {
                if disabled {
                    return;
                }
                s.settings[num] = !s.settings[num];
                if num == 2 && !s.settings[2] {
                    s.settings[3] = false
                }
                if !s.settings[3] {
                    s.settings[4] = false
                }
            })
            .radius(9.)
            .fill(c(0x222224))
            .hover(c(PAPER))
            .child(title(name, 14., 16., 13.))
            .child(txt(note, 12., MUTED, 16., 41.))
            .child(
                rect(
                    col - 59.,
                    27.,
                    40.,
                    22.,
                    11.,
                    if on { 0x329bef } else { 0x48484b },
                )
                .child(rect(if on { 21. } else { 3. }, 3., 16., 16., 8., INK)),
            );
            right = right.child(
                if disabled {
                    row.inert().layer_opacity(0.46)
                } else {
                    row
                }
                .absolute(0., 55. + i as f32 * 85.),
            );
        }
        right = right.child(
            label(
                if permissions {
                    "授权仅作演示，不开放配置或凭据，也不会启动 MCP 服务。"
                } else {
                    "本次偏好只在这个预览窗口生效。"
                },
                12.,
                MUTED,
            )
            .w(col)
            .wrap()
            .absolute(0., 338.),
        );
    } else {
        right=right.child(mark(47.).absolute(0.,23.)).child(title("拍嗒 Paida",23.,0.,81.))
            .child(txt("Rune 桌面外壳 · 交互评审版",14.,LESS,0.,131.))
            .child(label("这是一份独立的桌面设计样板。作品、对话、任务均为演示数据，退出时清空。生成与交接不会访问外部服务。",14.,LESS).w(col-18.).wrap().absolute(0.,183.))
            .child(btn("open-help","帮助与快捷键",133.,36.,false,|s|s.dialog=D::Help).absolute(0.,295.));
    }
    pane.child(right.absolute(start, 0.))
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
            .child(txt(tag, 12., MUTED, w - 51., 13.))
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
            body = body.child(txt("未找到匹配内容", 14., MUTED, 12., 98.));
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
    for (i, (name, pic, kind)) in s.assets().into_iter().take(15).enumerate() {
        body = body.child(
            hit(format!("pick-media-{i}"), name, cw, ch, move |s| {
                s.pick_art(pic)
            })
            .hover(c(0x28282b))
            .radius(9.)
            .child(s.img(pic, 0., 0., cw, cw * 0.5625, 8.))
            .child(txt(trim(name, 9), 12., INK, 4., cw * 0.5625 + 5.))
            .child(txt(kind, 11., MUTED, 4., cw * 0.5625 + 25.))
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
        .hover(c(0x363638))
        .child(label("选择本机图片", 13., INK))
        .absolute(0., h - 40.),
    )
}
fn folder(s: &Desk, w: f32, h: f32) -> El {
    let mut body=el().size(w,h).child(label("从最近关联的文件夹选图，或将图片直接拖入画布。只读取你选中的图片，不扫描目录或写入原文件。",14.,LESS).w(w-5.).wrap().absolute(0.,3.));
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
        .radius(8.)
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
                .radius(12.)
                .fill(c(0x242428))
                .center()
                .child(icon("folder", 29., BLUE))
                .child(center("尚未关联本机目录", 13., LESS, w, 37.)),
        );
    }
    let pick = action("local-image-import", "选择图片", 120., 36., |s, tx| {
        local::choose(tx, s.linked_folder().cloned())
    })
    .center()
    .fill(c(PAPER))
    .hover(c(0x333337))
    .radius(8.)
    .child(label("选择图片", 13., INK));
    body = body.child(pick.absolute(0., h - 41.));
    let button = action("link-folder", "选择文件夹", 126., 36., |s, tx| {
        s.connect_folder(tx)
    })
    .center()
    .fill(c(INK))
    .hover(c(LESS))
    .radius(8.)
    .child(label("选择文件夹", 13., BLACK));
    body.child(button.absolute(w - 126., h - 41.))
}
