//! Studio intake and local asset browser. Both live inside the fixed home tab.
use super::*;
pub const CATEGORIES: [&str; 6] = ["全部", "角色", "场景", "道具", "视频", "声音"];
const SHELVES: [&str; 6] = [
    "生成历史",
    "画布",
    "短剧工作室",
    "主体",
    "最近会话",
    "本地素材",
];
const IDEAS: [(usize, &str, &str); 8] = [
    (
        15,
        "雪夜归人",
        "夜雪越下越大，女剑客在山门前认出了师父留下的红绳。",
    ),
    (
        16,
        "星港来信",
        "一名失去地球信号的宇航员在空间站听见了自己的声音。",
    ),
    (17, "风从海边来", "女孩沿海骑行，去灯塔送出一封迟到的信。"),
    (
        4,
        "末班电车",
        "最后一班电车上，一个三年前消失的人打来电话。",
    ),
    (2, "站台上的人", "等到末班车停靠，他决定走进车厢。"),
    (3, "空车厢", "沿着过道缓慢推进，车门自己打开。"),
    (13, "蓝色时刻", "在摄影棚设计三套轮廓干净的蓝色服装。"),
    (8, "晨雾", "薄雾将海与城市连在一起，只有街灯照着轨道。"),
];
pub fn drama(s: &Desk, w: f32, h: f32) -> (El, f32) {
    let wide = (w * 0.91).min(976.);
    let ph = if h < 750. { 251. } else { 302. };
    let tx = (w - wide) / 2.;
    let top = if h < 750. { 113. } else { 146. };
    let name = if s.home.writing == 0 {
        "添加剧本"
    } else {
        "添加素材"
    };
    let prompt = match s.home.writing {
        0 => "粘贴现有剧本，或从本机选择纯文本文件…",
        1 => "写下短剧设想。雨夜的末班电车上，一个消失三年的人打来了电话……",
        _ => "从一张画布开始，先整理人物、场景和拍摄参考。",
    };
    let mut slab = el()
        .size(wide, ph)
        .fill(c(PANEL_QUIET))
        .border(1., c(SLOT))
        .radius(23.)
        .clip_rounded(23.);
    for (i, (ic, name)) in [
        ("import", "上传剧本"),
        ("prompt", "剧本创作"),
        ("open", "短剧画布"),
    ]
    .into_iter()
    .enumerate()
    {
        let tw = wide / 3.;
        let chosen = s.home.writing == i;
        let control = hit(format!("intake-{i}"), name, tw, 37., move |s| {
            s.home.writing = i
        })
        .fill(c(if chosen { PANEL } else { CARD }))
        .hover(c(HOVER_SOFT))
        .child(icon(ic, 16., if chosen { INK } else { MUTED }).absolute(tw / 2. - 42., 11.))
        .child(
            caption(
                name,
                13.,
                if chosen { 560. } else { 400. },
                if chosen { INK } else { LESS },
            )
            .absolute(tw / 2. - 16., 9.),
        );
        slab = slab.child(control.absolute(i as f32 * tw, 0.));
    }
    let fw = (wide * 0.255).min(230.);
    let fh = ph - 118.;
    let mut insert = action("home-local", name, fw, fh, |s, tx| {
        if s.home.writing == 0 {
            pick_text(tx, false)
        } else {
            s.dialog = Dialog::Reference
        }
    })
    .border(1., c(SLOT))
    .radius(13.)
    .hover(c(EDGE_SOFT));
    if let Some(id) = s.home.reference {
        insert = insert.child(s.pics.photo(id, fw, fh, 12.));
    } else {
        insert = insert
            .child(
                rect(fw / 2. - 12., fh / 2. - 34., 24., 24., 12., SELECTED)
                    .center()
                    .child(icon("add", 15., INK)),
            )
            .child(center(name, font::BODY, INK, fw, 22.).absolute(0., fh / 2. - 3.))
            .child(
                center(
                    if s.home.writing == 0 {
                        "TXT / MD"
                    } else {
                        "引用已有资产"
                    },
                    11.,
                    MUTED,
                    fw,
                    20.,
                )
                .absolute(0., fh / 2. + 19.),
            );
    }
    slab = slab.child(insert.absolute(16., 52.)).child(
        edit(
            "drama-idea",
            &s.home.script,
            |s| &mut s.home.script,
            prompt,
            wide - fw - 71.,
            fh - 20.,
            15.,
        )
        .on_submit(|s: &mut Desk, tx| {
            s.open_story();
            tx.instant()
        })
        .absolute(fw + 40., 64.),
    );
    for (i, (ic, caption)) in [
        ("at", "引用"),
        ("prompt", "技能"),
        ("palette", "风格"),
        ("frame", "16:9"),
        ("sliders", "设置"),
    ]
    .into_iter()
    .enumerate()
    {
        slab = slab.child(
            hit(format!("intake-tool-{i}"), caption, 67., 32., move |s| {
                s.dialog = match i {
                    0 => Dialog::Reference,
                    1 => Dialog::Skills,
                    2 => Dialog::Settings(2),
                    3 => Dialog::Settings(2),
                    _ => Dialog::Settings(0),
                }
            })
            .hover(c(PAPER))
            .radius(9.)
            .child(icon(ic, 16., INK).absolute(7., 8.))
            .child(txt(caption, font::CAPTION, INK, 29., 7.))
            .absolute(13. + 69. * i as f32, ph - 48.),
        );
    }
    slab = slab
        .child(txt(
            format!("{} 字", s.home.script.text.chars().count()),
            12.,
            MUTED,
            wide - 116.,
            ph - 40.,
        ))
        .child(
            hit("open-drama", "开始创作", 32., 32., |s| s.open_story())
                .center()
                .fill(c(INK))
                .hover(c(EMPHASIS_HOVER))
                .radius(radius::TILE)
                .child(icon("send", 18., BG))
                .absolute(wide - 50., ph - 48.),
        );
    let sy = top + ph;
    let deck_h = (w * 0.175).clamp(130., 180.);
    let base = sy + 98. + deck_h;
    let bottom = base + 54. + (s.projects.len().div_ceil(4) as f32) * (w / 4. * 0.57 + 45.);
    let mut app = el()
        .size(w, bottom)
        .child(box_at(0., 0., w, top + 90.).radial_gradient(
            [0.5, 0.],
            [0.66, 1.],
            [(0., c(ACCENT_SOFT)), (1., c(BG))],
        ))
        .child(
            s.pics
                .dots(w * 0.65, top, 22.)
                .layer_opacity(0.31)
                .absolute(w * 0.175, 0.),
        )
        .child(box_at(0., top - 72., w, 46.).center().child(caption(
            "和导演助手聊聊创作想法",
            27.,
            560.,
            INK,
        )))
        .child(slab.absolute(tx, top))
        .child(lobby::skill_row(w, sy + 16., true));
    let y = sy + 87.;
    let main_w = deck_h * 1.78;
    let mut main = hit(
        "latest-drama",
        "继续上次的短剧",
        main_w,
        deck_h,
        |s| s.visit(Page::Drama(0)),
    )
    .child(s.img(4, 0., 0., main_w, deck_h, 15.))
    .child(
        box_at(0., 0., main_w, deck_h)
            .radius(15.)
            .gradient(Color::TRANSPARENT, c(MEDIA).alpha(0.85)),
    );
    main = main
        .child(txt(
            "继续上次的短剧",
            font::MICRO,
            ON_MEDIA_SECONDARY,
            16.,
            deck_h - 66.,
        ))
        .child(caption("雨夜来电", 19., font::BOLD, ON_MEDIA).absolute(16., deck_h - 43.));
    app = app.child(main.absolute(0., y));
    let tw = (w - main_w - 36.) / 2.;
    let th = (deck_h - 10.) / 2.;
    for (i, (media, name, sub)) in [
        (12, "剧本拆分镜", "按集编排镜头"),
        (14, "全景取景", "从参考图选择视角"),
        (10, "剧集画布", "整理拍摄素材"),
        (13, "角色创作", "定妆、造型与参考"),
    ]
    .into_iter()
    .enumerate()
    {
        let iw = (tw * 0.47).min(th * 1.7);
        let action = hit(format!("drama-tool-{i}"), name, tw, th, move |s| {
            s.visit(Page::Drama(0));
            s.change_stage([Stage::Script, Stage::Assets, Stage::Graph, Stage::Assets][i]);
            if i == 1 {
                s.dialog = Dialog::Panorama
            }
            if i == 3 {
                s.active().library_filter = 1
            }
        });
        let mut entry = action
            .fill(c(PANEL))
            .hover(c(MENU))
            .radius(14.)
            .child(s.img(media, 4., 4., iw, th - 8., 10.))
            .child(txt(
                name,
                13.,
                INK,
                iw + 17.,
                th / 2. - if tw > 235. { 19. } else { 10. },
            ));
        if tw > 235. {
            entry = entry.child(txt(sub, 11.5, MUTED, iw + 17., th / 2. + 5.));
        }
        app = app.child(entry.absolute(
            main_w + 20. + (i % 2) as f32 * (tw + 16.),
            y + (i / 2) as f32 * (th + 10.),
        ));
    }
    app = app
        .child(title("我的短剧", font::CONTROL, 8., base + 31.))
        .child(
            hit("browse-drama", "全部短剧", 54., 32., |s| s.shelf(2))
                .center()
                .radius(7.)
                .hover(c(PAPER))
                .child(label("全部", font::BODY, LESS))
                .absolute(w - 54., base + 26.),
        );
    for (i, p) in s.projects.iter().enumerate() {
        let cw = (w - 48.) / 4.;
        app = app.child(
            card(
                s,
                format!("book{i}"),
                if i == 0 { 0 } else { 12 },
                &p.title,
                &format!("{} 集 · 本机", p.episodes.len()),
                cw,
                move |s| s.visit(Page::Drama(i)),
            )
            .absolute(
                (i % 4) as f32 * (cw + 16.),
                base + 69. + (i / 4) as f32 * (cw * 0.56 + 56.),
            ),
        );
    }
    (app, bottom + 30.)
}
pub fn append_text(tx: &mut Tx) {
    pick_text(tx, true)
}
fn pick_text(tx: &mut Tx, append: bool) {
    tx.open_files(
        rune::FileDialogOptions {
            title: "选择一份 TXT 或 Markdown 剧本".into(),
            ..Default::default()
        },
        move |s: &mut Desk, files, tx| {
            let Ok(Some(parts)) = files else { return };
            let Some(file) = parts.first() else { return };
            if !file
                .extension()
                .and_then(|p| p.to_str())
                .is_some_and(|e| matches!(e.to_lowercase().as_str(), "txt" | "md" | "fountain"))
                || !file
                    .metadata()
                    .is_ok_and(|x| x.is_file() && x.len() <= 1024 * 1024)
            {
                return s.alert("请选择 1 MB 以内的纯文本剧本");
            }
            match std::fs::read_to_string(file) {
                Ok(src) if append => {
                    let input = TextEdit::new(src).with_return_inserts_newline(true);
                    s.seq()
                        .scenes
                        .push(("导入场次".into(), "内 · 夜".into(), input));
                    s.active().scene = s.seq().scenes.len() - 1;
                    s.active().list_scroll = f32::MAX;
                    s.alert("已追加到当前集，保留了原稿");
                }
                Ok(src) => s.home.script = TextEdit::new(src).with_return_inserts_newline(true),
                Err(_) => s.alert("文本读取失败，请选择 UTF-8 文件"),
            }
            tx.instant();
        },
    )
}
impl Desk {
    pub fn open_story(&mut self) {
        if self.home.writing == 2 {
            self.start();
            self.join_drama();
            return;
        }
        let src = self.home.script.text.trim().to_owned();
        if src.is_empty() {
            return self.alert("先写下想法或选择本机剧本");
        }
        let body = if self.home.writing == 0 {
            src.as_str()
        } else {
            ""
        };
        let title = trim(
            src.split(['，', '。', '\n', ' '])
                .next()
                .unwrap_or("我的短剧"),
            12,
        );
        let i = self.projects.len();
        let b = self.boards.len();
        self.boards
            .push(graph::Board::empty(format!("{title} · 资产")));
        self.boards[b].owner = Some(i);
        let art = self.home.reference.take();
        self.projects.push(Drama {
            memory: TextEdit::new(""),
            title,
            episodes: vec![Sequence::empty("第一集", body)],
            episode: 0,
            board: b,
            assets: art.into_iter().collect(),
        });
        self.visit(Page::Drama(i));
        if self.home.writing == 1 {
            self.active().thread.input = TextEdit::new(src);
            self.active().thread.quoted = art;
        }
        self.home.script = TextEdit::new("");
    }
}

pub fn card(
    s: &Desk,
    key: String,
    media: usize,
    name: &str,
    note: &str,
    w: f32,
    run: impl Fn(&mut Desk) + 'static,
) -> El {
    let h = w * 0.5625;
    hit(key, name, w, h + 49., run)
        .hover(c(PANEL_QUIET))
        .radius(radius::ELEMENT)
        .child(s.img(media, 0., 0., w, h, 8.))
        .child(txt(
            trim(name, ((w - 16.) / 13.) as usize),
            13.,
            INK,
            9.,
            h + 9.,
        ))
        .child(txt(
            trim(note, ((w - 16.) / 12.) as usize),
            12.,
            MUTED,
            9.,
            h + 30.,
        ))
}
pub fn browser(s: &Desk, w: f32, h: f32) -> (El, f32) {
    let page = s.home.section;
    let mut body = el().size(w, h.max(1150.));
    let section = s.home.shelf;
    let shelf = page == Section::Shelf;
    let top = if shelf { 120. } else { 124. };
    if shelf {
        let mut x = 0.;
        for (i, name) in SHELVES.iter().enumerate() {
            let iw = (name.chars().count() as f32 * 13. + 24.).min((w - 110.) / 6.);
            body = body.child(
                select(
                    format!("shelf-{i}"),
                    name,
                    iw,
                    36.,
                    i == section,
                    move |s| s.shelf(i),
                )
                .absolute(x, 20.),
            );
            x += iw + 6.;
        }
    } else {
        let (heading, note) = match page {
            Section::Edit => ("剪辑工作台", "从已有的分镜选片开始，调整片序、声音和字幕。"),
            Section::Tools => ("AI 工具", "用已有素材试做一版，在画布或分镜里继续。"),
            _ => ("探索", "选择一张图，把它和拍摄想法带回创作。"),
        };
        body = body.child(title(heading, font::PAGE, 0., 31.)).child(txt(
            note,
            font::BODY,
            MUTED,
            0.,
            78.,
        ));
    }
    if shelf {
        if section == 0 || section == 3 {
            for (i, name) in CATEGORIES.iter().enumerate() {
                body = body.child(
                    select(
                        format!("kind-{i}"),
                        name,
                        54.,
                        30.,
                        s.home.class == i,
                        move |s| s.home.class = i,
                    )
                    .absolute(56. * i as f32, 66.),
                );
            }
        } else {
            let label = if section == 5 {
                "关联本地文件夹"
            } else if s.home.reverse {
                "按名称倒序"
            } else {
                "按名称排序"
            };
            body = body.child(
                btn("asset-sort", label, 115., 30., false, move |s| {
                    if section == 5 {
                        s.dialog = Dialog::Folder
                    } else {
                        s.home.reverse = !s.home.reverse
                    }
                })
                .absolute(0., 68.),
            );
        }
        body = body.child(
            box_at(w - 214., 65., 214., 32.)
                .border(1., c(EDGE))
                .radius(radius::ELEMENT)
                .child(icon("search", 15., MUTED).absolute(10., 8.))
                .child(
                    edit(
                        "filter",
                        &s.home.filter,
                        |s| &mut s.home.filter,
                        "搜索名称",
                        170.,
                        24.,
                        13.,
                    )
                    .absolute(34., 7.),
                ),
        );
    }
    let cols = (w / 229.).floor().clamp(3., 6.) as usize;
    let cw = (w - (cols - 1) as f32 * 16.) / cols as f32;
    let stride = cw * 0.5625 + 68.;
    let mut count = 0;
    let mut add = |node: El| {
        let i: usize = count;
        count += 1;
        node.absolute(
            (i % cols) as f32 * (cw + 16.),
            top + (i / cols) as f32 * stride,
        )
    };
    let wanted = |value: &str| {
        value
            .to_lowercase()
            .contains(&s.home.filter.text.to_lowercase())
    };
    match page {
        Section::Explore => {
            for (i, (pic, name, desc)) in IDEAS.into_iter().enumerate() {
                body = body.child(add(card(
                    s,
                    format!("idea-{i}"),
                    pic,
                    name,
                    "沿用创作想法",
                    cw,
                    move |s| {
                        s.home.reference = Some(pic);
                        s.section(Section::Create);
                        s.set_draft(desc);
                    },
                )));
            }
        }
        Section::Tools => {
            for (i, (_, name, sub)) in TOOLS.into_iter().enumerate() {
                body = body.child(add(card(
                    s,
                    format!("t-{i}"),
                    [13, 18, 7, 4, 14, 12][i],
                    name,
                    sub,
                    cw,
                    move |s| s.choose_tool(i),
                )));
            }
        }
        Section::Edit => {
            for (i, p) in s.projects.iter().enumerate() {
                for (j, ep) in p.episodes.iter().enumerate() {
                    let art = ep.shots.first().map_or(12, |shot| shot.picture());
                    body = body.child(add(card(
                        s,
                        format!("cut-{i}-{j}"),
                        art,
                        &ep.title,
                        &format!("{} · 第 {:02} 集", p.title, j + 1),
                        cw,
                        move |s| {
                            s.visit(Page::Drama(i));
                            s.projects[i].episode = j;
                            s.change_stage(Stage::Cut);
                        },
                    )));
                }
            }
        }
        Section::Shelf => match section {
            0 | 3 => {
                for &(name, art, kind) in &IMAGES {
                    if !wanted(name) || s.home.class != 0 && kind != CATEGORIES[s.home.class] {
                        continue;
                    }
                    if section == 3 && !["角色", "场景", "道具"].contains(&kind) {
                        continue;
                    }
                    body = body.child(add(card(
                        s,
                        format!("a-{art}"),
                        art,
                        name,
                        kind,
                        cw,
                        move |s| s.dialog = Dialog::Asset(art),
                    )));
                }
            }
            5 => {
                for (i, photo) in s.pics.local.iter().enumerate().rev() {
                    if !wanted(&photo.title) {
                        continue;
                    }
                    let art = i + local::START;
                    body = body.child(add(card(
                        s,
                        format!("file-{i}"),
                        art,
                        &photo.title,
                        "本机图片",
                        cw,
                        move |s| s.dialog = Dialog::Asset(art),
                    )));
                }
                for (i, path) in s.home.folders.iter().enumerate() {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    if wanted(&name) {
                        body = body.child(add(card(
                            s,
                            format!("dir-{i}"),
                            14,
                            &name,
                            "仅此窗口",
                            cw,
                            |s| s.dialog = Dialog::Folder,
                        )));
                    }
                }
            }
            _ => {
                if s.home.filter.text.is_empty() {
                    let text = match section {
                        1 => "新建画布项目",
                        2 => "新建短剧",
                        _ => "新建对话创作",
                    };
                    let th = cw * 0.5625;
                    let create = hit("new-in-shelf", text, cw, th + 42., move |s| match section {
                        1 => s.start(),
                        2 => s.section(Section::Studio),
                        _ => s.new_chat(""),
                    })
                    .child(
                        rect(0., 0., cw, th, 8., SURF)
                            .center()
                            .child(icon("add", 25., LESS)),
                    )
                    .child(txt(text, font::BODY, INK, 8., th + 10.));
                    body = body.child(add(create));
                }
                let mut list = s.recents(section == 4);
                list.sort_by(|a, b| a.1.cmp(&b.1));
                if s.home.reverse {
                    list.reverse()
                }
                for (i, (art, title, tab)) in list.into_iter().enumerate() {
                    if !wanted(&title) {
                        continue;
                    }
                    if section == 1 && !matches!(tab, Page::Canvas(_))
                        || section == 2 && !matches!(tab, Page::Drama(_))
                    {
                        continue;
                    }
                    let caption = match tab {
                        Page::Canvas(k) => format!("{} 个节点", s.boards[k].count()),
                        Page::Drama(k) => format!("{} 集", s.projects[k].episodes.len()),
                        _ => "当前设备".into(),
                    };
                    body = body.child(add(card(
                        s,
                        format!("shelf-tab-{i}"),
                        art,
                        &title,
                        &caption,
                        cw,
                        move |s| s.visit(tab),
                    )));
                }
            }
        },
        _ => {}
    }
    if count == 0 {
        let msg = if section == 5 {
            "尚未关联本地文件夹"
        } else {
            "没有找到符合条件的素材"
        };
        body = body.child(center(msg, font::CONTROL, MUTED, w, 60.).absolute(0., h * 0.42));
    }
    let rows = count.div_ceil(cols);
    (body, top + rows as f32 * stride)
}
