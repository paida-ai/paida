//! The pinned home library. Remote tasks and linked folders keep their own
//! permissions. Subject cards point to open documents and never import on view.
use super::*;
use crate::canvas::Kind;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Category {
    #[default]
    Boards,
    Drama,
    Subjects,
    Notes,
}
const TABS: [(&str, &str, Option<Category>); 6] = [
    ("生成历史", "clock", None),
    ("画布", "canvas", Some(Category::Boards)),
    ("短剧工作室", "clip", Some(Category::Drama)),
    ("主体", "person", Some(Category::Subjects)),
    ("最近手记", "book", Some(Category::Notes)),
    ("本地素材", "folder", None),
];

fn activate(s: &mut Studio, i: usize, tx: &mut Tx) {
    match i {
        0 => {
            s.ensure_standalone_journal_loaded();
            s.tasks_filter_node = None;
            s.tasks_menu = true;
        }
        2 => s.dashboard(hub::Section::Drama),
        5 => s.link_folder(hub::Source::Canvas, tx),
        _ => {
            if let Some(section) = TABS[i].2 {
                s.shell.gallery.category = section;
                s.shell.gallery.subject_page = 0;
                s.shell.gallery.search = false;
                s.shell.gallery.input.focused = false;
                s.shell.reset_hover();
                tx.blur();
            }
        }
    }
}

pub(super) fn bar(s: &Studio, x: f32, w: f32) -> El {
    let mut bar = box_at(x, 64., w, metrics::ROW)
        .key("library-nav")
        .label("项目库");
    if w < 229. {
        let text = if s.shell.gallery.category == Category::Drama {
            "短剧工作室"
        } else {
            "画布"
        };
        return bar.child(title(text, font::TITLE, space::SM, 4.));
    }
    let mut at = 0.;
    let compact = w < 455.;
    for (i, (name, ic, category)) in TABS.iter().copied().enumerate() {
        let on = category == Some(s.shell.gallery.category);
        let width = if compact {
            metrics::HIT
        } else {
            24. + name.chars().count() as f32 * font::BODY
        };
        let key = format!("shelf-{i}");
        let go = move |s: &mut Studio, tx: &mut Tx| activate(s, i, tx);
        let tab = if compact {
            controls::tool(
                key,
                ic,
                name,
                width,
                metrics::ROW,
                if on { Style::Selected } else { Style::Plain },
                go,
            )
        } else {
            controls::select(key, name, width, metrics::ROW, on, go)
        };
        bar = bar.child(tab.absolute(at, 0.));
        at += width + 6.;
    }
    bar
}
pub(super) fn secondary(
    s: &Studio,
    mut page: El,
    left: f32,
    w: f32,
    h: f32,
    category: Category,
) -> El {
    page = page.child(bar(s, left, w - 120.));
    if category == Category::Notes {
        return page
            .child(title("已打开项目的手记", font::BODY, left, 121.))
            .child(hub::recent_notes(s, w, h - 182.).absolute(left, 162.));
    }
    page = page.child(
        controls::button(
            "shelf-role-new",
            "创建角色",
            106.,
            metrics::ROW,
            true,
            true,
            |s: &mut Studio, tx| s.choose_tool(hub::Tool::Role, tx),
        )
        .absolute(left + w - 106., 64.),
    );
    let cols = (w / 218.).floor().clamp(2., 6.) as usize;
    let cw = (w - (cols - 1) as f32 * space::MD) / cols as f32;
    let ch = cw / metrics::COVER_ASPECT;
    let subject = |n: &&crate::canvas::Node| n.kind == Kind::Image && n.camera().is_none();
    let total = s
        .shell
        .desk
        .order
        .iter()
        .filter_map(|p| s.opened(p))
        .map(|doc| doc.board.nodes.values().filter(subject).count())
        .sum::<usize>();
    let page_size = cols * 4;
    let pages = total.div_ceil(page_size).max(1);
    let cursor = s.shell.gallery.subject_page.min(pages - 1);
    let selected = cursor * page_size..(cursor + 1) * page_size;
    let mut grid = rune::col()
        .key(format!("subject-gallery-{cursor}"))
        .size(w, h - 165.)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);
    let mut row = rune::row().gap(space::MD);
    let mut count = 0;
    for (project, path) in s.shell.desk.order.iter().enumerate() {
        let Some(doc) = s.opened(path) else {
            continue;
        };
        for n in doc.board.nodes.values().rev().filter(subject) {
            count += 1;
            if !selected.contains(&(count - 1)) {
                continue;
            }
            let art = assets::node_thumb(s, path, path == &s.session.root, n, cw, ch);
            let id = n.id;
            let target = path.clone();
            let title = s.title_for(path);
            let card = controls::action(
                format!("subject-{project}-{id}"),
                format!("在{title}查看{}", n.title),
                cw,
                ch + 55.,
                move |s: &mut Studio, _| {
                    let [w, h] = s.editor.viewport.get();
                    s.launch(Some(target.clone()), hub::Intent::Locate(id, w, h));
                },
            )
            .radius(radius::ELEMENT)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(art.absolute(0., 0.))
            .child(txt(
                trim(&n.title, ((cw - 18.) / font::BODY) as usize),
                font::BODY,
                INK,
                8.,
                ch + 6.,
            ))
            .child(txt(
                trim(&title, ((cw - 18.) / font::CAPTION) as usize),
                font::CAPTION,
                MUTED,
                8.,
                ch + 26.,
            ));
            row = row.child(card);
            if count % cols == 0 {
                grid = grid.child(row);
                row = rune::row().gap(space::MD);
            }
        }
    }
    if count % cols != 0 {
        grid = grid.child(row);
    }
    if pages > 1 {
        page = page.child(
            center(
                format!("{} / {pages}", cursor + 1),
                font::CAPTION,
                LESS,
                80.,
                32.,
            )
            .absolute(left + w - 124., 111.),
        );
        for (i, (ic, tip, enabled)) in [
            ("left", "上一页", cursor > 0),
            ("right", "下一页", cursor + 1 < pages),
        ]
        .into_iter()
        .enumerate()
        {
            let style = if enabled {
                Style::Plain
            } else {
                Style::Disabled
            };
            page = page.child(
                controls::tool(
                    format!("subject-page-{i}"),
                    ic,
                    tip,
                    32.,
                    32.,
                    style,
                    move |s: &mut Studio, _| {
                        s.shell.gallery.subject_page = if i == 0 {
                            cursor.saturating_sub(1)
                        } else {
                            cursor + 1
                        }
                    },
                )
                .absolute(left + w - 136. + i as f32 * 74., 111.),
            );
        }
    }
    if count == 0 {
        grid = grid.child(
            rune::col()
                .size(w, 214.)
                .center()
                .gap(space::MD)
                .child(icon("person", 36., MUTED))
                .child(label("从项目里的角色图和参考图开始", font::CONTROL, LESS))
                .child(controls::button(
                    "shelf-pick-board",
                    "打开已有项目",
                    138.,
                    metrics::ROW,
                    false,
                    true,
                    |s: &mut Studio, tx| s.choose_folder(tx),
                )),
        );
    }
    page.child(txt(
        format!("已打开项目中的图片  ·  {count}"),
        font::BODY,
        LESS,
        left,
        119.,
    ))
    .child(grid.absolute(left, 158.))
}
