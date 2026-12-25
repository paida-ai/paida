use super::*;

pub(super) fn draw(s: &Studio, w: f32, h: f32) -> El {
    let storyboard = s.shell.work.stage == Stage::Shots;
    let drama = s.shell.work.production.active;
    let documents = project::documents(s, storyboard);
    let new_title = if storyboard {
        "新建分镜故事板"
    } else {
        "新建剧本"
    };
    let nav = if w > 760. { 188. } else { 146. };
    let x = nav + 26.;
    let width = (w - x - 32.).min(823.);
    let header = el()
        .size(w, h)
        .key("manuscript")
        .clip_rounded(0.)
        .child(icon("side", 15., LESS).absolute(23., 24.))
        .child(txt(
            if storyboard { "故事板" } else { "目录" },
            font::BODY,
            INK,
            45.,
            22.,
        ))
        .child(
            controls::tool(
                "new-page",
                "add",
                new_title,
                32.,
                32.,
                Style::Plain,
                add_page,
            )
            .absolute(nav - 34., 15.),
        );
    let mut index = rune::col()
        .size(nav - 12., h - 72.)
        .key("manuscript-index")
        .gap(space::XXS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::SMALL);
    let mut found = false;
    let multi = drama && s.board.has_multiple_canvases();
    let height = if multi {
        metrics::CANVAS_LIST_ROW
    } else {
        metrics::ROW
    };
    for &node in &documents {
        let id = node.id;
        let active = s.draft.owner == Some(id);
        found |= active;
        let source = s.board.source_name(id).unwrap_or_default();
        let name = if multi {
            format!("{} · {source}", node.title)
        } else {
            node.title.clone()
        };
        let mut item = controls::action(
            format!("chapter-{id}"),
            name,
            nav - 22.,
            height,
            move |s: &mut Studio, _| {
                s.focus_document(id);
            },
        )
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .a11y_selected(active)
        .fill(c(if active { MENU } else { BG }))
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(
            txt(
                trim(&node.title, ((nav - 46.) / font::BODY) as usize),
                font::BODY,
                if active { INK } else { LESS },
                10.,
                if multi { 11. } else { 8. },
            )
            .max_w(nav - 42.)
            .single_line()
            .truncate_fade(),
        );
        if multi {
            item = item.child(
                txt(source, font::MICRO, MUTED, 10., 32.)
                    .max_w(nav - 42.)
                    .single_line()
                    .truncate_fade(),
            );
        }
        index = index.child(item);
    }
    let main = header.child(index.absolute(12., 56.));
    let y = 10.;
    let high = h - 40.;
    let mut page = rect(x, y, width, high, radius::TILE, PANEL_QUIET);
    if let Some(id) = s.draft.owner
        && found
        && let Some(node) = s.board.get(id)
    {
        let field_width = width - 76.;
        let field_height = high - 144.;
        let field = controls::edit(
            "script-field",
            &s.draft.input,
            |s: &mut Studio| &mut s.draft.input,
            if storyboard {
                "输入分镜、景别和镜头说明…"
            } else {
                "输入剧本、对白或场景描述…"
            },
            field_width,
            field_height,
            font::LEAD,
        );
        page = page
            .child(title(
                trim(&node.title, ((width - 196.) / font::TITLE).max(4.) as usize),
                font::TITLE,
                36.,
                29.,
            ))
            .child(txt(
                format!("{} 字", s.draft.input.text.chars().count()),
                font::CAPTION,
                MUTED,
                width - 105.,
                33.,
            ))
            .child(border(36., 68., width - 72., space::HAIR))
            .child(
                text_viewport(
                    format!("manuscript-text-{id}"),
                    field,
                    field_width,
                    field_height,
                )
                .absolute(38., 88.),
            )
            .child(
                controls::button(
                    "script-mention",
                    "添加到对话",
                    106.,
                    metrics::HIT,
                    false,
                    true,
                    move |s: &mut Studio, _| s.show_director(Some(id)),
                )
                .absolute(width - 134., high - 45.),
            )
            .child(txt(
                "与画布文字节点同步",
                font::CAPTION,
                MUTED,
                36.,
                high - 36.,
            ));
    } else {
        let label = match (storyboard, documents.is_empty()) {
            (true, true) => "暂无分镜故事板",
            (true, false) => "从目录选择一份故事板",
            (false, true) if drama => "暂无剧本",
            (false, true) => "从第一场戏开始",
            (false, false) => "从目录选择一份剧本",
        };
        page = page.center().child(
            rune::col()
                .items_center()
                .gap(space::LG)
                .child(icon("book", 32., MUTED))
                .child(caption(label, font::TITLE, font::MEDIUM, INK))
                .child(controls::button(
                    "write-script",
                    new_title,
                    if storyboard { 146. } else { 114. },
                    metrics::ROW,
                    true,
                    true,
                    add_page,
                )),
        );
    }
    main.child(page)
}

fn add_page(s: &mut Studio, tx: &mut Tx) {
    let name = if s.shell.work.stage == Stage::Shots {
        "分镜故事板"
    } else {
        "剧本"
    };
    if let Some(id) = s.save_writing(name, "", vec![]) {
        s.focus_document(id);
        tx.focus("script-field", false);
        tx.instant();
    }
}
