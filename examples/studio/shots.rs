//! Episode chooser, editable shot rows, and contact sheet. The inspector opens in-place.
use super::*;
use transport::code;
pub const SCALE: [&str; 5] = ["远景", "全景", "中景", "近景", "特写"];
pub const MOVE: [&str; 5] = ["固定", "缓慢前推", "跟随", "横移", "缓慢拉远"];

pub fn view(s: &Desk, w: f32, h: f32) -> El {
    if s.stage() == Stage::Episodes {
        return episodes(s, w, h);
    }
    if s.sequence().shots.is_empty() {
        return rune::col()
            .size(w, h)
            .center()
            .child(label("这一集还没有片段", 19., INK))
            .child(center(
                "添加一个镜头，或从已有素材开始。",
                13.,
                MUTED,
                w,
                46.,
            ))
            .child(btn("new-shot", "添加片段", 115., 34., true, |s| {
                s.dialog = Dialog::AddShot
            }));
    }
    match s.stage() {
        Stage::Board => list(s, w, h),
        Stage::Shot | Stage::Cut => monitor::page(s, w, h, s.stage() == Stage::Cut),
        _ => unreachable!(),
    }
}
impl Desk {
    pub fn open_episode(&mut self, i: usize, stage: Stage) {
        let b = self.book_id();
        self.projects[b].episode = i;
        self.change_stage(stage);
        self.active().scene = 0;
    }
    pub fn open_shot(&mut self, i: usize) {
        self.seq().active = i;
        self.change_stage(Stage::Shot);
        let index = self.shot().chosen;
        self.shot_mut().preview = index;
    }
    pub fn select_version(&mut self, i: usize) {
        self.stop_media();
        self.active().cursor = 0.;
        self.shot_mut().preview = i;
        if self.shot().chosen == i {
            self.active().compare = false;
        }
    }
    pub fn adopt(&mut self) {
        self.stop_media();
        self.shot_mut().adopt();
        self.active().compare = false;
        self.active().cursor = 0.;
        self.alert("已选用当前版本，保留本集片序");
    }
    pub fn put_shot(&mut self, art: usize, append: bool) {
        self.dialog = Dialog::None;
        if matches!(self.tabs.active, Page::Canvas(_)) {
            self.join_drama();
        }
        if !matches!(self.tabs.active, Page::Drama(_)) {
            self.visit(Page::Drama(0))
        }
        if append || self.sequence().shots.is_empty() {
            let j = self.sequence().shots.len();
            let shot = Shot::new(art, duration(art), 2, 0, "", &[art]);
            self.seq().shots.push(shot);
            self.open_shot(j);
        } else {
            let j = self.sequence().active;
            self.open_shot(j);
            let shot = self.shot_mut();
            shot.choices.push(art);
            shot.preview = shot.choices.len() - 1;
            self.alert("已加入候选，还未替换原来的画面");
        }
    }
}
fn episodes(s: &Desk, w: f32, h: f32) -> El {
    let pad = (w * 0.065).clamp(30., 74.);
    let width = w - 2. * pad;
    let n = if width > 727. { 3 } else { 2 };
    let tw = (width - (n - 1) as f32 * 18.) / n as f32;
    let th = tw * 0.5625;
    let mut body = el()
        .size(w, h)
        .clip_rounded(0.)
        .child(title("分镜", font::PAGE, pad, 25.))
        .child(txt(
            format!("共 {} 集", s.book().episodes.len()),
            13.,
            MUTED,
            pad,
            65.,
        ))
        .child(
            btn(
                "create-episode",
                "新建分镜故事板",
                138.,
                36.,
                true,
                |s| s.dialog = Dialog::Scene,
            )
            .absolute(w - pad - 138., 25.),
        );
    let all = (s.book().episodes.len().div_ceil(n) as f32 * (th + 166.) - h + 126.).max(0.);
    let top = s.state().list_scroll.min(all);
    let mut deck = box_at(pad, 110., width, h - 110.)
        .key("episodes-list")
        .clip_rounded(0.)
        .on_wheel(move |s: &mut Desk, e, tx| {
            s.active().list_scroll = (top - e.dy).clamp(0., all);
            tx.instant();
            true
        });
    for (i, ep) in s.book().episodes.iter().enumerate() {
        let movies = ep
            .shots
            .iter()
            .filter(|p| TAKES.contains(&p.picture()))
            .count();
        let mut cell = el()
            .size(tw, th + 141.)
            .fill(c(PANEL_QUIET))
            .border(1., c(EDGE))
            .radius(radius::MENU);
        let image = ep.shots.first().map_or(12, |p| p.picture());
        let open = hit(
            format!("choose-episode-{i}"),
            &ep.title,
            tw,
            th + 70.,
            move |s| s.open_episode(i, Stage::Board),
        )
        .child(s.img(image, 0., 0., tw, th, 10.))
        .child(
            box_at(tw - 63., th - 31., 53., 22.)
                .center()
                .fill(c(MEDIA).alpha(0.69))
                .radius(radius::SMALL)
                .child(label(&code(ep.duration())[..5], font::MICRO, INK)),
        )
        .child(
            caption(
                format!("第 {:02} 集　{}", i + 1, trim(&ep.title, 11)),
                14.,
                560.,
                INK,
            )
            .absolute(13., th + 16.),
        )
        .child(txt(
            format!("{} 个片段　·　{} 个视频", ep.shots.len(), movies),
            12.,
            MUTED,
            13.,
            th + 43.,
        ));
        cell = cell.child(open.absolute(0., 0.));
        let step = (tw - 28.) / ep.shots.len().max(1) as f32;
        for (j, shot) in ep.shots.iter().enumerate() {
            cell = cell.child(rect(
                14. + j as f32 * step,
                th + 73.,
                (step - 3.).max(1.),
                3.,
                2.,
                if TAKES.contains(&shot.picture()) {
                    LINK
                } else {
                    EDGE_STRONG
                },
            ));
        }
        let tw2 = tw - 105.;
        cell = cell
            .child(
                btn(
                    format!("cut-episode-{i}"),
                    "剪辑",
                    70.,
                    34.,
                    false,
                    move |s| s.open_episode(i, Stage::Cut),
                )
                .absolute(13., th + 92.),
            )
            .child(
                btn(
                    format!("edit-episode-{i}"),
                    "编辑分镜",
                    tw2,
                    34.,
                    false,
                    move |s| s.open_episode(i, Stage::Board),
                )
                .absolute(91., th + 92.),
            );
        deck = deck.child(cell.absolute(
            (i % n) as f32 * (tw + 18.),
            (i / n) as f32 * (th + 166.) - top,
        ))
    }
    body = body.child(deck);
    body
}
pub fn heading(s: &Desk, w: f32, stage: Stage) -> El {
    let p = s.book();
    let label = format!(
        "第 {:02} 集  {}",
        p.episode + 1,
        trim(&s.sequence().title, 7)
    );
    let mut row = el()
        .size(w, 52.)
        .fill(c(BG))
        .child(
            tool(
                "back-from-shots",
                "left",
                "返回上一级",
                30.,
                32.,
                move |s| {
                    s.change_stage(if stage == Stage::Shot {
                        Stage::Board
                    } else {
                        Stage::Episodes
                    })
                },
            )
            .absolute(15., 9.),
        )
        .child(
            hit("ep-title", &label, 179., 32., |s| {
                s.change_stage(Stage::Episodes)
            })
            .hover(c(PAPER))
            .radius(7.)
            .child(title(&label, font::BODY, 4., 6.))
            .child(icon("drop", 14., LESS).absolute(148., 9.))
            .absolute(48., 9.),
        );
    if stage == Stage::Board {
        for (i, text) in ["列表", "平铺"].into_iter().enumerate() {
            let on = s.state().grid == (i == 1);
            row = row.child(
                hit(format!("view-{i}"), text, 61., 30., move |s| {
                    s.active().grid = i == 1;
                    s.active().list_scroll = 0.
                })
                .radius(7.)
                .fill(c(if on { HOVER_SOFT } else { NAV }))
                .hover(c(SLOT))
                .child(
                    icon(
                        if i == 0 { "list" } else { "grid" },
                        14.,
                        if on { INK } else { LESS },
                    )
                    .absolute(8., 8.),
                )
                .child(txt(
                    text,
                    font::CAPTION,
                    if on { INK } else { LESS },
                    27.,
                    7.,
                ))
                .absolute(222. + i as f32 * 62., 9.),
            );
        }
        row = row.child(
            btn("batch", "批量试拍", 82., 32., false, |s| {
                s.batch = vec![s.sequence().active];
                s.dialog = Dialog::Batch
            })
            .absolute(w - 182., 9.),
        );
    } else if stage == Stage::Shot {
        row = row.child(
            btn(
                "compare",
                if s.state().compare {
                    "结束对比"
                } else {
                    "对比版本"
                },
                88.,
                32.,
                false,
                |s| {
                    if s.shot().choices.len() < 2 {
                        return s.alert("只有一版，可以先试拍新版本");
                    }
                    let cur = s.shot();
                    if cur.chosen == cur.preview {
                        let other = (cur.chosen + 1) % cur.choices.len();
                        s.select_version(other);
                    }
                    s.stop_media();
                    s.active().compare = !s.state().compare;
                },
            )
            .absolute(w - 188., 9.),
        );
    } else {
        row = row
            .child(
                btn("back-story", "分镜列表", 87., 32., false, |s| {
                    s.change_stage(Stage::Board)
                })
                .absolute(w - 265., 9.),
            )
            .child(
                btn("trim", "裁剪", 64., 32., false, |s| {
                    s.tv.pause();
                    s.dialog = Dialog::Trim
                })
                .absolute(w - 171., 9.),
            );
    }
    row.child(
        btn("export", "导出", 68., 32., true, |s| {
            s.dialog = Dialog::Export
        })
        .absolute(w - 92., 9.),
    )
}
fn list(s: &Desk, w: f32, h: f32) -> El {
    let inner = w - 46.;
    let ep = s.sequence();
    let grid = s.state().grid;
    let columns = if grid {
        if w > 820. { 3 } else { 2 }
    } else {
        1
    };
    let cw = (inner - (columns - 1) as f32 * 15.) / columns as f32;
    let stride = if grid {
        cw * 0.5625 + 80.
    } else {
        (cw * 0.378 * 0.5625).clamp(169., 296.) + 89.
    };
    let full = ep.shots.len().div_ceil(columns) as f32 * stride;
    let max = (full - h + 149.).max(0.);
    let offset = s.state().list_scroll.min(max);
    let mut body = box_at(23., 60., inner, h - 60.)
        .clip_rounded(0.)
        .key("shot-list")
        .on_wheel(move |s: &mut Desk, e, tx| {
            s.active().list_scroll = (offset - e.dy).clamp(0., max);
            tx.instant();
            true
        });
    for (i, sh) in ep.shots.iter().enumerate() {
        let y = (i / columns) as f32 * stride - offset;
        if y + stride < 0. || y > h {
            continue;
        }
        let card = if grid {
            catalog::card(
                s,
                format!("tile-{i}"),
                sh.picture(),
                &format!("{:02}　{}", i + 1, sh.name),
                &format!("V{}   ·   {:.1} s", sh.chosen + 1, sh.length()),
                cw,
                move |s| s.open_shot(i),
            )
        } else {
            row(s, i, sh, cw, stride - 18.)
        };
        body = body.child(card.absolute((i % columns) as f32 * (cw + 15.), y))
    }
    body = body.child(
        btn("add-shot", "＋ 添加片段", inner, 42., false, |s| {
            s.dialog = Dialog::AddShot
        })
        .absolute(0., full - offset),
    );
    el().size(w, h)
        .child(body)
        .child(heading(s, w, Stage::Board).absolute(0., 0.))
}
fn row(s: &Desk, i: usize, sh: &Shot, w: f32, h: f32) -> El {
    let right = (h - 71.) * 16. / 9.;
    let left = w - 48. - right;
    let movie = TAKES.contains(&sh.picture());
    let tag = format!(
        "V{} · {}",
        sh.chosen + 1,
        if movie { "视频" } else { "静帧" }
    );
    let mut line = el()
        .size(w, h)
        .radius(13.)
        .fill(c(PANEL_QUIET))
        .border(
            1.,
            c(if s.sequence().active == i {
                EDGE_STRONG
            } else {
                EDGE
            }),
        )
        .child(
            hit(format!("line-open-{i}"), &sh.name, 226., 36., move |s| {
                s.open_shot(i)
            })
            .child(title(format!("片段 {:02}", i + 1), 14., 0., 8.))
            .child(icon("open", 13., LESS).absolute(64., 11.))
            .child(txt(&sh.name, font::CAPTION, MUTED, 87., 9.))
            .absolute(17., 10.),
        )
        .child(
            tool(
                format!("row-at-{i}"),
                "at",
                "添加到对话",
                27.,
                28.,
                move |s| {
                    s.seq().active = i;
                    s.quote(s.shot().picture())
                },
            )
            .absolute(w - 87., 12.),
        )
        .child(
            tool(
                format!("row-more-{i}"),
                "more",
                "片段要求",
                27.,
                28.,
                move |s| {
                    s.seq().active = i;
                    s.dialog = Dialog::Shot
                },
            )
            .absolute(w - 46., 12.),
        )
        .child(rect(17., 53., left, h - 71., 11., BG));
    let mut x = 28.;
    for &a in sh.reference.iter().take(3) {
        if x + 112. > left {
            break;
        }
        line = line.child(
            hit(
                format!("row-ref-{i}-{a}"),
                scene_name(a),
                78.,
                30.,
                move |s| {
                    s.seq().active = i;
                    s.dialog = Dialog::Asset(a)
                },
            )
            .radius(7.)
            .fill(c(PAPER))
            .hover(c(HOVER))
            .child(s.img(a, 4., 4., 23., 22., 5.))
            .child(txt(trim(scene_name(a), 4), 11., LESS, 31., 7.))
            .absolute(x, 65.),
        );
        x += 83.;
    }
    let target = Target::Shot(s.book_id(), s.book().episode, sh.id);
    let words = format!("{}  ·  {}", SCALE[sh.framing], MOVE[sh.motion]);
    let description = text_input(&sh.brief, TextStyle::new(13.5, 400.))
        .key(format!("brief-{i}"))
        .on_edit(move |s: &mut Desk| &mut s.seq().shots[i].brief)
        .return_inserts_newline(true)
        .color(c(INK))
        .caret(c(BLUE), c(SELECTION))
        .placeholder("描述动作和运镜…", c(MUTED))
        .size(left - 28., h - 181.)
        .wrap();
    let image = hit(
        format!("shot-{i}"),
        format!("查看片段 {}", i + 1),
        right,
        h - 71.,
        move |s| s.open_shot(i),
    )
    .child(s.img(sh.picture(), 0., 0., right, h - 71., 10.))
    .child(
        rect(
            right / 2. - 17.,
            (h - 71.) / 2. - 17.,
            34.,
            34.,
            17.,
            ON_PRIMARY,
        )
        .fill(c(MEDIA).alpha(0.44))
        .center()
        .child(icon(if movie { "play" } else { "expand" }, 17., INK)),
    )
    .child(
        rect(right - 77., h - 104., 68., 23., 10., ON_PRIMARY)
            .fill(c(MEDIA).alpha(0.65))
            .center()
            .child(label(tag, font::MICRO, INK)),
    );
    line.child(
        tool(
            format!("insert-ref-{i}"),
            "add",
            "添加参考",
            29.,
            30.,
            move |s| {
                s.seq().active = i;
                s.dialog = Dialog::Reference
            },
        )
        .fill(c(PAPER))
        .absolute(x, 65.),
    )
    .child(description.absolute(31., 111.))
    .child(
        hit(format!("requirement-{i}"), &words, 108., 28., move |s| {
            s.seq().active = i;
            s.dialog = Dialog::Shot
        })
        .center()
        .radius(7.)
        .hover(c(PAPER))
        .child(label(words, font::CAPTION, LESS))
        .absolute(21., h - 64.),
    )
    .child(
        tool(
            format!("dialogue-{i}"),
            "sound",
            "对白与声音",
            29.,
            28.,
            move |s| {
                s.seq().active = i;
                s.dialog = Dialog::Dialogue
            },
        )
        .absolute(134., h - 64.),
    )
    .child(txt(
        format!("{:.1} s", sh.length()),
        11.5,
        MUTED,
        172.,
        h - 58.,
    ))
    .child(
        hit(format!("shoot-{i}"), "试拍", 31., 31., move |s| {
            s.seq().active = i;
            s.dialog = Dialog::Plan(target)
        })
        .radius(radius::TILE)
        .fill(c(INK))
        .hover(c(LESS))
        .center()
        .child(icon("send", 18., ON_PRIMARY))
        .absolute(left - 26., h - 65.),
    )
    .child(image.absolute(w - right - 17., 53.))
}
