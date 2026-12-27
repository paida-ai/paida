//! Project-local shortcuts. Ideas only populate an unsent director message.
//! Memory links to the actual documents and is never added to a request by default.
use super::*;
use crate::canvas::AssetRole;

fn list(key: &str, w: f32, h: f32) -> El {
    rune::col()
        .key(key)
        .size(w, h)
        .gap(space::XS)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::CONTROL)
}

fn entry(
    key: String,
    ic: &str,
    title: &str,
    body: &str,
    w: f32,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    controls::action(key, title, w, 57., run)
        .fill(c(CARD))
        .radius(radius::CONTROL)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .shrink_by(0.)
        .child(icon(ic, font::TITLE, LESS).absolute(space::MD, 19.))
        .child(
            caption(title, font::CONTROL, font::MEDIUM, INK)
                .max_w(w - 78.)
                .single_line()
                .truncate_fade()
                .absolute(47., space::XS),
        )
        .child(
            label(body, font::CAPTION, LESS)
                .max_w(w - 78.)
                .single_line()
                .truncate_fade()
                .absolute(47., 31.),
        )
        .child(icon("right", font::BODY, LESS).absolute(w - 26., 22.))
}

pub(super) fn memory(s: &Studio, root: El, w: f32, h: f32) -> El {
    let width = w - 2. * space::XL;
    let mut notes = list("project-document-list", width, h - 168.);
    let mut count = 0;
    for n in s.board.project_nodes() {
        let (ic, category) = match n.role() {
            AssetRole::Note => ("note", "导演手记"),
            AssetRole::Script => ("book", "剧本"),
            AssetRole::Storyboard => ("board", "分镜故事板"),
            AssetRole::Scene => ("panels", "场景"),
            AssetRole::Character => ("person", "角色"),
            AssetRole::Dialogue => ("audio", "对白"),
            AssetRole::Prop => ("cube", "道具"),
            AssetRole::Plain => continue,
        };
        let id = n.id;
        let page = s.board.source_name(id).unwrap_or_default();
        let name = format!("{page}  ·  {}", n.title);
        let line = if n.prompt.trim().is_empty() {
            category
        } else {
            n.prompt.trim()
        };
        notes = notes.child(entry(
            format!("memory-node-{id}"),
            ic,
            &name,
            line,
            width,
            move |s, tx| {
                s.dismiss_hub();
                if s.activate_origin(id) {
                    let [w, h] = s.editor.viewport.get();
                    s.locate_node(id, w, h);
                    s.reveal_drama_card(id, None);
                }
                tx.instant();
            },
        ));
        count += 1;
    }
    if count == 0 {
        notes = notes.child(center(
            "还没有手记、剧本或角色设定",
            font::BODY,
            LESS,
            width,
            122.,
        ));
    }
    root.child(txt(
        "点选条目定位到原画布。交给导演助手前可逐项选择引用。",
        font::CAPTION,
        LESS,
        space::XL,
        58.,
    ))
    .child(notes.absolute(space::XL, 90.))
    .child(
        controls::button(
            "project-add-note",
            "新增导演手记",
            124.,
            metrics::ROW,
            true,
            true,
            |s: &mut Studio, tx| {
                s.dismiss_hub();
                let before = s.board.nodes.len();
                s.add_asset(AssetRole::Note, None, "");
                if s.board.nodes.len() > before
                    && let [id] = s.session.selected.as_slice()
                {
                    s.edit_text_card(*id, true, tx);
                }
            },
        )
        .absolute(w - 148., h - 59.),
    )
}

pub(super) fn ideas(s: &Studio, root: El, w: f32, h: f32) -> El {
    let width = w - 2. * space::XL;
    let mut grid = list("inspiration-cards", width, h - 112.);
    let tw = (width - space::SM) * 0.5;
    for (i, pair) in library::IDEAS.chunks(2).enumerate() {
        let mut pair_view = rune::row().size(width, 129.).gap(space::SM).shrink_by(0.);
        for (j, &(art, title, idea)) in pair.iter().enumerate() {
            let key = format!("idea-card-{}", 2 * i + j);
            let card = controls::action(key, title, tw, 129., move |s: &mut Studio, tx| {
                s.show_director(None);
                let draft = &mut s.shell.work.message;
                draft.set_caret(draft.text.len());
                if !draft.text.is_empty() && !draft.text.ends_with('\n') {
                    draft.insert("\n");
                }
                draft.insert(idea);
                tx.focus("director-input", false);
            })
            .fill(c(CARD))
            .radius(radius::CONTROL)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(
                s.poster_art(art, 84., 105., radius::ELEMENT)
                    .absolute(space::SM, space::SM),
            )
            .child(caption(title, font::CONTROL, font::MEDIUM, INK).absolute(108., 22.))
            .child(
                label(idea, font::BODY, LESS)
                    .max_w(tw - 126.)
                    .wrap()
                    .absolute(108., 52.),
            );
            pair_view = pair_view.child(card);
        }
        grid = grid.child(pair_view);
    }
    root.child(txt(
        "选择一个开场，先放进导演助手的输入框。",
        font::CAPTION,
        LESS,
        space::XL,
        58.,
    ))
    .child(grid.absolute(space::XL, 88.))
}

pub(super) fn suggestions(s: &Studio, root: El, w: f32, h: f32) -> El {
    let width = w - 2. * space::XL;
    let mut choices = list("shot-suggestions", width, h - 110.);
    let nodes = &s.board.nodes;
    let has_video = nodes
        .values()
        .any(|n| n.kind == Kind::Video && n.roll.main().is_some());
    let has_stage = nodes.values().any(|n| n.kind == Kind::Stage3D);
    let descriptions = [
        (
            "book",
            "写一场戏",
            "先写两个人各自想要什么，再让对白藏住动机。",
        ),
        ("board", "拆成镜头", "从一条全景、一次反打和一个细节开始。"),
        (
            "stage3d",
            if has_stage {
                "查看 3D 导演台"
            } else {
                "摆放 3D 机位"
            },
            "用走位和构图检验镜头衔接。",
        ),
        (
            "filmstrip",
            if has_video {
                "开始剪辑"
            } else {
                "创建多轨剪辑器"
            },
            "给视频和环境声安排位置，预览节奏。",
        ),
    ];
    for (index, (ic, title, note)) in descriptions.into_iter().enumerate() {
        choices = choices.child(entry(
            format!("suggest-{index}"),
            ic,
            title,
            note,
            width,
            move |s, tx| {
                s.dismiss_hub();
                let (kind, role) = match index {
                    0 => (Kind::Text, Some(AssetRole::Script)),
                    1 => (Kind::Text, Some(AssetRole::Storyboard)),
                    2 => (Kind::Stage3D, None),
                    _ => (Kind::Timeline, None),
                };
                let existing = s
                    .board
                    .nodes
                    .values()
                    .find(|n| n.kind == kind && role.is_none_or(|r| n.role() == r))
                    .map(|n| n.id);
                if let Some(id) = existing {
                    let [w, h] = s.editor.viewport.get();
                    s.locate_node(id, w, h);
                    s.reveal_drama_card(id, None);
                } else if let Some(role) = role {
                    s.add_asset(role, None, "");
                } else {
                    s.add_drama_media(kind);
                }
                tx.instant();
            },
        ));
    }
    root.child(txt(
        "优先打开当前画布已有的节点，缺少时再添加。",
        font::CAPTION,
        LESS,
        space::XL,
        58.,
    ))
    .child(choices.absolute(space::XL, 88.))
}
