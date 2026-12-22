use super::*;
pub const RAIL: f32 = 56.;
pub const HEAD: f32 = 64.;

pub fn view(s: &Desk, w: f32, h: f32) -> El {
    let screen = s.tabs.active;
    let plain = matches!(screen, Page::Canvas(_));
    if matches!(screen, Page::Chat(_)) {
        return agent::chat(s, w, h).absolute(0., BAR);
    }
    let narrow = w < 1110.;
    let left = if plain { 0. } else { RAIL };
    let state = s.state();
    let assist = if narrow { state.drawer } else { state.agent };
    let sidebar = if assist {
        s.agent_w.min((w * 0.42).max(336.)).max(320.)
    } else {
        0.
    };
    let inner = if assist && !narrow {
        w - sidebar - 8. - left
    } else {
        w - left
    };
    let mut screen = rect(0., BAR, w, h, 0., BG);
    if !plain {
        screen = screen.child(rail(s, h).key("production-rail"))
    }
    let panel = if plain || state.stage == Stage::Graph {
        graph::view(s, inner, h, plain)
    } else {
        let doc = match state.stage {
            Stage::Script => manuscript(s, inner, h - HEAD),
            Stage::Assets => assets(s, inner, h - HEAD),
            _ => shots::view(s, inner, h - HEAD),
        };
        el().size(inner, h).clip_rounded(0.).child(
            doc.key(format!("view-{:?}", state.stage))
                .absolute(0., HEAD),
        )
    };
    screen = screen.child(panel.absolute(left, 0.)).child(
        header(s, inner, plain, assist)
            .key("inside-heading")
            .absolute(left, 0.),
    );
    if assist {
        if narrow {
            screen = screen.child(
                hit("dismiss-narrow", "收起对话", w, h, |s| {
                    s.active().drawer = false
                })
                .fill(c(0x060606).alpha(0.62))
                .absolute(0., 0.),
            );
        }
        screen = screen.child(agent::sidebar(s, sidebar, h - 16.).absolute(w - sidebar - 8., 8.));
    } else {
        let light = plain && s.light_canvas;
        screen = screen.child(
            hit("agent-on", "与 AI 对话", 123., 36., move |s| {
                s.active().agent = true;
                s.active().drawer = narrow
            })
            .fill(c(if light { INK } else { 0x202021 }))
            .gradient(Color::TRANSPARENT, c(0x5899dc).alpha(0.14))
            .border(1., c(if light { 0xd6d6d6 } else { 0x363638 }))
            .radius(18.)
            .hover(c(if light { 0xe6f6ff } else { 0x343536 }))
            .child(icon("assistant", 19., 0x18a7ff).absolute(15., 8.))
            .child(txt(
                "与 AI 对话",
                13.5,
                if light { BLACK } else { INK },
                41.,
                8.,
            ))
            .absolute(
                if plain { w - 141. } else { w - 282. },
                if plain { h - 52. } else { 13. },
            ),
        );
    }
    screen
}
fn rail(s: &Desk, h: f32) -> El {
    let mut panel = rect(0., 0., RAIL, h, 0., BG)
        .child(border(RAIL - 1., 0., 1., h).fill(c(0x202020)))
        .child(
            hit("project-home", "返回首页", 40., 40., |s| {
                s.visit(Page::Home)
            })
            .center()
            .child(mark(22.))
            .absolute(8., 12.),
        );
    let stage = s.stage();
    let selected = match stage {
        Stage::Script => 0,
        Stage::Assets | Stage::Graph => 1,
        Stage::Cut => 3,
        _ => 2,
    };
    for (i, (ic, name, go)) in [
        ("book", "剧本", Stage::Script),
        ("folder", "制作资产库", Stage::Assets),
        ("video", "分镜", Stage::Episodes),
        ("filmstrip", "剪辑", Stage::Cut),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 75. + 52. * i as f32;
        panel = panel.child(
            tool(format!("stage-{i}"), ic, name, 40., 40., move |s| {
                s.change_stage(go)
            })
            .fill(c(if i == selected { 0x29292a } else { BG }))
            .absolute(8., y),
        );
    }
    panel
        .child(border(20., 283., 16., 1.))
        .child(
            tool("job-list", "task", "任务中心", 40., 40., |s| {
                s.dialog = Dialog::Tasks
            })
            .absolute(8., 299.),
        )
        .child(
            tool("shared-memory", "memory", "项目记忆", 40., 40., |s| {
                s.dialog = Dialog::Memory
            })
            .absolute(8., 343.),
        )
        .child(
            tool("service", "settings", "生成服务", 40., 40., |s| {
                s.dialog = Dialog::Settings(0)
            })
            .absolute(8., h - 96.),
        )
        .child(
            tool("shortcuts", "question", "快捷键", 40., 40., |s| {
                s.dialog = Dialog::Help
            })
            .absolute(8., h - 52.),
        )
}
fn header(s: &Desk, w: f32, plain: bool, assist: bool) -> El {
    let board = s.stage() == Stage::Graph || plain;
    let light = s.light_canvas && plain;
    let fg = if light { BLACK } else { INK };
    let mut header = el().size(w, HEAD);
    let shown = if plain {
        &s.board().title
    } else {
        &s.book().title
    };
    let offset = if plain { 60. } else { 14. };
    let label = trim(shown, if w < 780. { 6 } else { 11 });
    let wide = (label.chars().count() as f32 * 13.5 + 34.).min(182.);
    if plain {
        header = header.child(
            hit("back-home", "返回首页", 42., 42., |s| {
                s.visit(Page::Home)
            })
            .center()
            .child(mark(26.))
            .absolute(10., 10.),
        );
    } else if !board {
        header = header.fill(c(BG));
    }
    header = header.child(
        hit("header-title", shown, wide, 34., move |s| {
            s.dialog = if plain {
                Dialog::BoardList
            } else {
                Dialog::Project
            }
        })
        .radius(8.)
        .hover(c(if light { 0xe5e5e7 } else { PAPER }))
        .child(caption(label, 13.5, 555., fg).absolute(4., 7.))
        .child(icon("drop", 14., fg).absolute(wide - 20., 10.))
        .absolute(offset, 14.),
    );
    let next = offset + wide + 6.;
    if plain {
        header = header.child(border(next, 26., 1., 11.)).child(
            hit("open-assets", "资产管理", 97., 34., |s| s.shelf(1))
                .radius(8.)
                .hover(c(if light { 0xe6e6e6 } else { PAPER }))
                .child(icon("list", 17., fg).absolute(8., 8.))
                .child(txt("资产管理", 13., fg, 31., 7.))
                .absolute(next + 8., 14.),
        );
        if w > 846. {
            header = header
                .child(txt(
                    format!("节点 {}    |    预览中", s.board().nodes.len()),
                    11.,
                    MUTED,
                    next + 117.,
                    23.,
                ))
                .child(
                    hit("linked-folder", "画布本地文件夹", 133., 31., |s| {
                        s.dialog = Dialog::Folder
                    })
                    .radius(7.)
                    .hover(c(0x333335).alpha(0.5))
                    .child(icon("folder", 14., MUTED).absolute(7., 8.))
                    .child(txt("本地文件夹", 11.5, MUTED, 28., 7.))
                    .absolute(next + 238., 16.),
                );
        }
    } else if board || s.stage() == Stage::Assets {
        let mut switch =
            rect(next, 14., 232., 36., 9., if board { 0x1b1b1c } else { BG }).border(1., c(EDGE));
        for (i, (name, ic, stage)) in [
            ("列表", "grid", Stage::Assets),
            ("画布", "frame", Stage::Graph),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = s.stage() == stage;
            let tone = if selected { INK } else { MUTED };
            switch = switch.child(
                hit(format!("switch-{i}"), name, 60., 28., move |s| {
                    s.change_stage(stage)
                })
                .radius(6.)
                .fill(if selected {
                    c(0x29292a)
                } else {
                    Color::TRANSPARENT
                })
                .hover(c(0x303031))
                .child(icon(ic, 14., tone).absolute(8., 7.))
                .child(txt(name, 12.5, tone, 26., 5.))
                .absolute(4. + 61. * i as f32, 4.),
            );
        }
        header = header.child(
            switch.child(
                hit("board-menu", "选择画布", 97., 28., |s| {
                    s.dialog = Dialog::BoardList
                })
                .hover(c(0x252527))
                .radius(6.)
                .child(txt(trim(&s.board().title, 5), 12., LESS, 7., 6.))
                .child(icon("drop", 13., LESS).absolute(77., 7.))
                .absolute(129., 4.),
            ),
        );
    } else if w > 630. && assist {
        header = header.child(txt("电影写实    |    16:9", 12., LESS, w - 293., 23.));
    }
    if plain && w >= 650. {
        header = header.child(
            btn(
                "join-screen",
                "进入短剧工作室",
                122.,
                36.,
                false,
                |s| s.join_drama(),
            )
            .absolute(w - 278., 13.),
        );
    }
    header.child(lobby::utility_bar(s).absolute(w - 148., 13.))
}
fn manuscript(s: &Desk, w: f32, h: f32) -> El {
    let active = &s.book().episodes[s.book().episode];
    let nav_w = if w > 760. { 188. } else { 146. };
    let mx = nav_w + 26.;
    let ww = (w - mx - 32.).min(823.);
    let mut main = el().size(w, h).clip_rounded(0.);
    let mut y = 22.;
    main = main
        .child(icon("side", 15., LESS).absolute(23., y + 2.))
        .child(txt("目录", 13., INK, 45., y));
    y += 34.;
    for (i, ep) in s.book().episodes.iter().enumerate() {
        let sel = s.book().episode == i;
        let rest = hit(
            format!("chapter-{i}"),
            &ep.title,
            nav_w - 28.,
            32.,
            move |s| {
                let id = s.book_id();
                s.projects[id].episode = i;
                s.active().scene = 0;
                s.active().list_scroll = 0.;
            },
        )
        .fill(c(if sel { 0x222223 } else { BG }))
        .radius(7.)
        .hover(c(PAPER))
        .child(txt(
            format!(
                "第 {:02} 集  {}",
                i + 1,
                trim(&ep.title, if nav_w > 160. { 7 } else { 4 })
            ),
            12.,
            if sel { INK } else { LESS },
            9.,
            7.,
        ));
        main = main.child(rest.absolute(13., y));
        y += 37.;
        if sel {
            for (k, (name, _, _)) in ep.scenes.iter().enumerate() {
                let here = s.state().scene == k;
                let mut section = hit(format!("jump-{k}"), name, nav_w - 28., 31., move |s| {
                    let prev = s.sequence().scenes[..k]
                        .iter()
                        .map(|(_, _, t)| paragraph_height(t, ww) + 64.)
                        .sum();
                    s.active().scene = k;
                    s.active().list_scroll = prev;
                })
                .radius(5.)
                .hover(c(PAPER))
                .child(txt(
                    trim(name, 7),
                    12.,
                    if here { INK } else { MUTED },
                    24.,
                    7.,
                ));
                if here {
                    section = section.child(rect(0., 4., 2., 23., 1., BLUE));
                }
                main = main.child(section.absolute(14., y));
                y += 34.;
            }
            y += 7.;
        }
    }
    main = main.child(
        btn("new-ep", "＋ 新建一集", 111., 30., false, |s| {
            s.dialog = Dialog::Scene
        })
        .absolute(20., y),
    );
    let x = mx + (w - mx - 32. - ww) / 2.;
    let mut line = 107.;
    let mut manuscript = el().size(ww, 5000.).fill(c(0x1b1b1c)).radius(14.).child(
        box_at(10., 31., ww - 20., 36.).center().child(caption(
            format!(
                "第 {:02} 集　{}",
                s.book().episode + 1,
                trim(&active.title, 12)
            ),
            20.,
            565.,
            INK,
        )),
    );
    for (i, (name, site, input)) in active.scenes.iter().enumerate() {
        let focus = s.state().scene == i;
        let high = paragraph_height(input, ww);
        manuscript = manuscript
            .child(border(42., line - 17., ww - 84., 1.))
            .child(txt(
                format!("{:02}", i + 1),
                11.,
                if focus { BLUE } else { MUTED },
                42.,
                line + 3.,
            ))
            .child(title(name, 14., 71., line))
            .child(
                btn(format!("scene-time-{i}"), site, 56., 23., false, move |s| {
                    let at = &mut s.seq().scenes[i].1;
                    *at = match at.as_str() {
                        "内 · 夜" => "外 · 夜",
                        "外 · 夜" => "外 · 日",
                        "外 · 日" => "内 · 日",
                        _ => "内 · 夜",
                    }
                    .into();
                })
                .absolute(172., line - 1.),
            )
            .child(
                text_input(input, TextStyle::new(15., 400.))
                    .on_edit(move |s: &mut Desk| &mut s.seq().scenes[i].2)
                    .key(format!("scene-text-{i}"))
                    .label(format!("场次正文 {}", i + 1))
                    .return_inserts_newline(true)
                    .color(c(0xd4d4d6))
                    .caret(c(BLUE), c(0x275370))
                    .placeholder("写下场景动作与台词…", c(MUTED))
                    .size(ww - 84., high)
                    .wrap()
                    .absolute(42., line + 42.),
            );
        line += high + 77.;
    }
    manuscript = manuscript.child(
        btn("scene-plus", "添加场次", 104., 34., false, |s| {
            let n = s.sequence().scenes.len();
            s.seq().scenes.push((
                format!("场次 {}", n + 1),
                "内 · 夜".into(),
                TextEdit::new(""),
            ));
            s.active().scene = n;
        })
        .absolute(42., line - 6.),
    );
    let scroll_limit = (line + 54. - (h - 100.)).max(0.);
    main = main
        .child(title("剧本", 24., x, 19.))
        .child(txt(
            format!("共 {} 集   ·   电影写实", s.book().episodes.len()),
            12.,
            MUTED,
            x,
            61.,
        ))
        .child(
            action("read-script", "导入剧本", 90., 35., |_, tx| {
                catalog::append_text(tx)
            })
            .center()
            .fill(c(PAPER))
            .hover(c(0x343436))
            .radius(8.)
            .child(label("导入剧本", 13., INK))
            .absolute(x + ww - 226., 30.),
        )
        .child(
            btn(
                "open-assets",
                "制作资产库  →",
                126.,
                35.,
                true,
                |s| s.change_stage(Stage::Assets),
            )
            .absolute(x + ww - 126., 30.),
        )
        .child(
            box_at(x, 98., ww, h - 98.)
                .key("manuscript")
                .clip_rounded(13.)
                .on_wheel(move |s: &mut Desk, e, tx| {
                    s.active().list_scroll = (s.state().list_scroll - e.dy).clamp(0., scroll_limit);
                    tx.instant();
                    true
                })
                .child(manuscript.absolute(0., -s.state().list_scroll.min(scroll_limit))),
        );
    main
}
fn paragraph_height(t: &TextEdit, width: f32) -> f32 {
    let n = ((width - 87.) / 15.5).floor().max(1.) as usize;
    let lines = t
        .text
        .split('\n')
        .map(|x| x.chars().count().max(1).div_ceil(n))
        .sum::<usize>();
    (lines as f32 * 23.).clamp(86., 960.)
}
fn assets(s: &Desk, w: f32, h: f32) -> El {
    let px = (w * 0.085).clamp(30., 76.);
    let width = w - 2. * px;
    let cta = if width >= 650. {
        "查看分镜列表  →"
    } else {
        "分镜  →"
    };
    let mut root = el()
        .size(w, h)
        .clip_rounded(0.)
        .child(title("资产", 24., px, 24.))
        .child(txt(
            "查看当前短剧的人物、场景与拍摄参考",
            13.,
            MUTED,
            px,
            66.,
        ))
        .child(
            btn("add-asset", "添加资产", 91., 36., false, |s| {
                s.dialog = Dialog::Reference
            })
            .absolute(w - px - 238., 24.),
        )
        .child(
            btn("go-to-board", cta, 138., 36., true, |s| {
                s.change_stage(Stage::Episodes)
            })
            .absolute(w - px - 138., 24.),
        )
        .child(border(px, 108., width, 1.));
    let mut x = px;
    let book = s.book();
    let selected = s.state().library_filter;
    for (i, kind) in catalog::CATEGORIES.into_iter().take(5).enumerate() {
        let cnt = IMAGES
            .iter()
            .filter(|row| row.2 == kind && book.assets.contains(&row.1))
            .count();
        let name = if i == 0 {
            "全部".into()
        } else {
            format!("{kind} {cnt}")
        };
        let tw = if width < 630. { 64. } else { 77. };
        root = root.child(
            select(
                format!("cat-{i}"),
                &name,
                tw,
                36.,
                i == selected,
                move |s| {
                    s.active().library_filter = i;
                    s.active().list_scroll = 0.;
                },
            )
            .absolute(x, 127.),
        );
        x += tw + 6.;
    }
    root = root.child(
        tool("project-search", "search", "查找参考", 33., 33., |s| {
            s.dialog = Dialog::Search
        })
        .border(1., c(EDGE))
        .absolute(w - px - 33., 128.),
    );
    let catalog = s.assets();
    let items = catalog
        .iter()
        .filter(|(_, art, kind)| {
            book.assets.contains(art) && (selected == 0 || catalog::CATEGORIES[selected] == *kind)
        })
        .collect::<Vec<_>>();
    let columns = (width / 217.).floor().clamp(2., 5.) as usize;
    let cw = (width - 16. * (columns - 1) as f32) / columns as f32;
    let step = cw * 0.5625 + 65.;
    let limit = (items.len().div_ceil(columns) as f32 * step - h + 212.).max(0.);
    let top = s.state().list_scroll.min(limit);
    let mut gallery = box_at(px, 185., width, h - 185.)
        .clip_rounded(0.)
        .key("asset-list")
        .on_wheel(move |s: &mut Desk, e, tx| {
            s.active().list_scroll = (top - e.dy).clamp(0., limit);
            tx.instant();
            true
        });
    for (i, &&(name, art, kind)) in items.iter().enumerate() {
        gallery = gallery.child(
            catalog::card(s, format!("asset-{i}"), art, name, kind, cw, move |s| {
                s.dialog = Dialog::Asset(art)
            })
            .absolute(
                (i % columns) as f32 * (cw + 16.),
                (i / columns) as f32 * step - top,
            ),
        );
    }
    if items.is_empty() {
        gallery = gallery
            .child(center("暂时没有这类素材", 13., MUTED, width, 54.).absolute(0., 36.))
            .child(
                btn(
                    "asset-choose",
                    "从资产库选择",
                    140.,
                    34.,
                    false,
                    |s| s.dialog = Dialog::Reference,
                )
                .absolute(width / 2. - 70., 94.),
            );
    }
    root.child(gallery)
}

impl Desk {
    pub fn join_drama(&mut self) {
        let board = self.board_id();
        let idx = self
            .projects
            .iter()
            .position(|p| p.board == board)
            .unwrap_or(0);
        let switched = self.projects[idx].board != board;
        self.projects[idx].board = board;
        self.visit(Page::Drama(idx));
        if switched {
            self.fit();
            self.active().selected = None;
        }
        self.change_stage(Stage::Graph);
        self.active().agent = true;
    }
}
