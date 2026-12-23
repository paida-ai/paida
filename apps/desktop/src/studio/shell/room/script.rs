use super::*;

pub(super) fn draw(s: &Studio, w: f32, h: f32) -> El {
    let nav = if w > 760. { 188. } else { 146. };
    let x = nav + 26.;
    let width = (w - x - 32.).min(823.);
    let header = el()
        .size(w, h)
        .key("manuscript")
        .clip_rounded(0.)
        .child(icon("side", 15., LESS).absolute(23., 24.))
        .child(txt("目录", font::BODY, INK, 45., 22.))
        .child(
            controls::tool(
                "new-page",
                "add",
                "新建剧本",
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
    for node in s.board.nodes.values().filter(|n| n.kind == Kind::Text) {
        let id = node.id;
        let active = s.draft.owner == Some(id);
        found |= active;
        index = index.child(
            controls::action(
                format!("chapter-{id}"),
                node.title.clone(),
                nav - 22.,
                metrics::ROW,
                move |s: &mut Studio, _| {
                    s.focus_document(id);
                },
            )
            .radius(radius::ELEMENT)
            .a11y_selected(active)
            .fill(c(if active { MENU } else { BG }))
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(txt(
                trim(&node.title, ((nav - 46.) / font::BODY) as usize),
                font::BODY,
                if active { INK } else { LESS },
                10.,
                8.,
            )),
        );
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
            "输入剧本、对白或场景描述…",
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
        let label = if s.board.nodes.values().any(|n| n.kind == Kind::Text) {
            "从目录选择一份剧本"
        } else {
            "从第一场戏开始"
        };
        page = page.center().child(
            rune::col()
                .items_center()
                .gap(space::LG)
                .child(icon("book", 32., MUTED))
                .child(caption(label, font::TITLE, font::MEDIUM, INK))
                .child(controls::button(
                    "write-script",
                    "新建剧本",
                    114.,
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
    if let Some(id) = s.save_writing("剧本", "", vec![]) {
        s.focus_document(id);
        tx.focus("script-field", false);
        tx.instant();
    }
}
