//! Inspiration is labelled as such. The editing desk only ever sees user projects.
use super::*;
pub(super) const IDEAS: [(usize, &str, &str); 8] = [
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

pub(in crate::studio::shell) fn browse(s: &Studio, w: f32, _h: f32) -> (El, f32) {
    let section = s.shell.hub.section;
    let (key, name, sub, count) = match section {
        Section::Edit => (
            "edit-view",
            "剪辑工作台",
            "从已有项目打开选片，预览当前采用的镜头。",
            s.shell.recent.len().min(24),
        ),
        Section::Tools => (
            "tools-view",
            "AI 工具",
            "用已有素材试做一版，在画布或分镜里继续。",
            TOOLS.len(),
        ),
        _ => (
            "explore-view",
            "探索",
            "选择创作灵感，把拍摄想法带回首页。",
            IDEAS.len(),
        ),
    };
    let columns = if w < 665. {
        2
    } else if w < 930. || section == Section::Tools {
        3
    } else {
        4
    };
    let cw = (w - space::MD * (columns - 1) as f32) / columns as f32;
    let rh = cw / metrics::COVER_ASPECT + 74.;
    let bottom = 124. + count.max(1).div_ceil(columns) as f32 * rh;
    let mut body = el()
        .key(key)
        .size(w, bottom)
        .child(title(name, font::PAGE, 0., 31.))
        .child(txt(sub, font::BODY, MUTED, 0., 78.));
    if section == Section::Edit {
        body = body.child(
            controls::button(
                "edit-new",
                "新建剪辑",
                102.,
                metrics::ROW,
                true,
                true,
                |s: &mut Studio, _| s.launch(None, Intent::Go(Stage::Edit)),
            )
            .absolute(w - 102., 72.),
        );
        if count == 0 {
            return (
                body.child(
                    controls::action(
                        "edit-open",
                        "打开拍嗒项目",
                        cw,
                        cw / metrics::COVER_ASPECT,
                        |s: &mut Studio, tx| s.choose_for(Stage::Edit, tx),
                    )
                    .radius(radius::TILE)
                    .fill(c(HOME_CARD))
                    .hover(c(ROW.hover))
                    .press(c(ROW.pressed))
                    .center()
                    .child(
                        rune::col()
                            .gap(space::SM)
                            .items_center()
                            .child(icon("folder", 25., LESS))
                            .child(label("打开拍嗒项目", font::BODY, INK)),
                    )
                    .absolute(0., 124.),
                ),
                bottom,
            );
        }
    }
    for i in 0..count {
        let card = match section {
            Section::Edit => project_tile(s, i, cw, Stage::Edit),
            Section::Tools => {
                let (tool, _, title, hint) = TOOLS[i];
                let art = [9, 10, 11, 12, 14, 3][i];
                tile(
                    s,
                    format!("tool-{i}"),
                    title,
                    hint,
                    cw,
                    art,
                    i,
                    move |s, tx| s.choose_tool(tool, tx),
                )
            }
            _ => {
                let (art, title, hint) = IDEAS[i];
                tile(
                    s,
                    format!("idea-{i}"),
                    title,
                    hint,
                    cw,
                    art,
                    i,
                    move |s, tx| {
                        let mut value = s.shell.hub.idea.text.clone();
                        if !value.is_empty() {
                            value.push(' ');
                        }
                        value.push_str(hint);
                        let mut edit = TextEdit::new(&value);
                        edit.set_caret(value.len());
                        s.shell.hub.idea = edit;
                        s.dashboard(Section::Create);
                        tx.focus("idea", false);
                    },
                )
            }
        };
        body = body.child(card.absolute(
            (i % columns) as f32 * (cw + space::MD),
            124. + (i / columns) as f32 * rh,
        ));
    }
    (body, bottom)
}
fn tile(
    s: &Studio,
    key: String,
    title: &str,
    sub: &str,
    w: f32,
    art: usize,
    i: usize,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let h = w / metrics::COVER_ASPECT;
    let t = s.shell.hub.reveal(i);
    let frame = box_at(0., 0., w, h)
        .radius(radius::ELEMENT)
        .clip_rounded(radius::ELEMENT)
        .child(
            s.poster_art(art, w + 10. * t, h + 6. * t, 0.)
                .absolute(-5. * t, -3. * t),
        );
    hover(
        controls::action(key, title, w, h + 51., run)
            .radius(radius::ELEMENT)
            .hover(c(PANEL_QUIET))
            .press(c(ROW.pressed))
            .child(frame)
            .child(txt(
                trim(title, ((w - 16.) / font::BODY) as usize),
                font::BODY,
                INK,
                9.,
                h + 9.,
            ))
            .child(txt(
                trim(sub, ((w - 16.) / font::CAPTION) as usize),
                font::CAPTION,
                MUTED,
                9.,
                h + 30.,
            )),
        i,
    )
}
pub(super) fn project_tile(s: &Studio, i: usize, w: f32, stage: Stage) -> El {
    let path = &s.shell.recent[i];
    let target = path.clone();
    let name = s.title_for(path);
    let h = w / metrics::COVER_ASPECT;
    let label = if stage == Stage::Edit {
        "查看选片"
    } else {
        "进入短剧工作室"
    };
    controls::action(
        format!("stage-project-{i}"),
        format!("{label} · {name}"),
        w,
        h + 50.,
        move |s: &mut Studio, _| s.launch(Some(target.clone()), Intent::Go(stage)),
    )
    .radius(radius::ELEMENT)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .child(gallery::thumb(s, path, w, h, radius::ELEMENT).absolute(0., 0.))
    .child(txt(
        trim(&name, ((w - 16.) / font::BODY) as usize),
        font::BODY,
        INK,
        9.,
        h + 9.,
    ))
    .child(txt(label, font::CAPTION, MUTED, 9., h + 29.))
}

impl Studio {
    pub(in crate::studio::shell) fn choose_for(&mut self, stage: Stage, tx: &mut Tx) {
        tx.open_folder(
            rune::FileDialogOptions {
                title: "打开拍嗒项目文件夹".into(),
                ..Default::default()
            },
            move |s: &mut Studio, result, tx| {
                match result {
                    Ok(Some(path)) => s.launch(Some(path), Intent::Go(stage)),
                    Err(e) => s.session.jobs.note(format!("无法打开项目，{e}")),
                    _ => {}
                }
                tx.instant();
            },
        );
    }
}
pub(in crate::studio::shell) fn recent_notes(s: &Studio, w: f32, h: f32) -> El {
    let mut list = rune::col()
        .key("recent-director")
        .size(w, h)
        .gap(space::XS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::CONTROL);
    let mut i = 0;
    for path in &s.shell.recent {
        let Some(session) = s.opened(path) else {
            continue;
        };
        for note in session
            .board
            .nodes
            .values()
            .rev()
            .filter(|n| n.kind == Kind::Text && !n.prompt.trim().is_empty())
        {
            let id = note.id;
            let dest = path.clone();
            let sub = format!("{}  ·  {}", s.title_for(path), note.title);
            let line = note
                .prompt
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or_default();
            list = list.child(
                controls::action(
                    format!("open-note-{i}"),
                    sub.clone(),
                    w,
                    62.,
                    move |s: &mut Studio, _| s.launch(Some(dest.clone()), Intent::Read(id)),
                )
                .radius(radius::CONTROL)
                .fill(c(HOME_CARD))
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
                .child(icon("prompt", metrics::TOOL_ICON, LESS).absolute(16., 21.))
                .child(txt(
                    trim(line, ((w - 72.) / font::BODY) as usize),
                    font::BODY,
                    INK,
                    48.,
                    10.,
                ))
                .child(txt(
                    trim(&sub, ((w - 72.) / font::CAPTION) as usize),
                    font::CAPTION,
                    MUTED,
                    48.,
                    33.,
                )),
            );
            i += 1;
            if i == 24 {
                return list;
            }
        }
    }
    if i == 0 {
        list = list.child(center(
            "已打开项目的剧本与导演手记会显示在这里",
            font::BODY,
            LESS,
            w,
            86.,
        ));
    }
    list
}
