use super::*;

pub(in crate::studio::shell) fn thumb(s: &Studio, path: &Path, w: f32, h: f32, r: f32) -> El {
    let base = el()
        .size(w, h)
        .fill(c(PROJECT_EMPTY))
        .radius(r)
        .clip_rounded(r)
        .center();
    let Some(cover) = s.shell.index.get(path).and_then(|v| v.cover.as_ref()) else {
        return base.child(icon(
            if s.shell.index.issue(path).is_some() {
                "folder"
            } else {
                "image"
            },
            w.min(19.),
            MUTED,
        ));
    };
    // The ordinary file() hint affects SVG only. Decode a Retina-sized
    // thumbnail and bucket widths so resizing never loads the full original.
    let px = ((w * 2. / 64.).ceil() * 64.).clamp(64., 768.);
    let handle = s
        .pictures
        .file_resized(cover, [px, (px * h / w).ceil()], 1., SurfaceFit::Fill);
    if s.snapshot {
        let _ = handle.wait();
    }
    base.fill(c(MEDIA_TILE)).child(
        el().size(w, h)
            .pixels_fit(handle.pixels(), SurfaceFit::Fill),
    )
}
fn tile(s: &Studio, i: usize, w: f32, h: f32, full: bool) -> El {
    let path = &s.shell.recent[i];
    let key = if full {
        format!("library-project-{i}")
    } else {
        format!("recent-{i}")
    };
    let title = s.title_for(path);
    let hover = s.shell.gallery.hover.as_ref() == Some(path);
    let pressed = s
        .shell
        .projects
        .as_ref()
        .is_some_and(|menu| menu.highlights(path));
    let t = if pressed {
        1.
    } else {
        s.shell.gallery.hover_at(path)
    };
    let starred = s.shell.favorites.contains(path);
    let issue = s
        .shell
        .index
        .issue(path)
        .filter(|_| s.opened(path).is_none());
    let target = path.clone();
    let menu = path.clone();
    let hot = path.clone();
    let fh = h + if full { 60. } else { 38. };
    let mut card = controls::action(
        key,
        format!("打开 {title}"),
        w + 8.,
        fh + 4.,
        move |s: &mut Studio, _| s.visit_project(target.clone()),
    )
    .radius(radius::MENU)
    .fill(c(PROJECT.normal.mix(PROJECT.hover, t)))
    .press_fill(c(PROJECT.pressed))
    .focus_ring(1.5, -1., c(PROJECT.focus))
    .on_secondary_press(move |s: &mut Studio, p, tx| {
        s.card_menu(menu.clone(), [p.x, p.y + space::XS], full);
        tx.instant();
    })
    .on_hover_change(move |s: &mut Studio, on, tx| {
        if on {
            s.shell.gallery.hover = Some(hot.clone())
        } else if s.shell.gallery.hover.as_ref() == Some(&hot) {
            s.shell.gallery.hover = None;
        }
        tx.instant();
    });
    let thumbnail = thumb(s, path, w, h, radius::ELEMENT).key(format!("cover-{i}"));
    card = card.child(
        box_at(space::XXS, space::XXS, w, h)
            .clip_rounded(radius::ELEMENT)
            .child(thumbnail.scale(1. + 0.025 * t)),
    );
    let x = if full { 16. } else { 29. };
    let y = h + if full { 14. } else { 12. };
    if !full {
        card = card.child(icon("project-mark", 15., LESS).absolute(9., y + 1.));
    }
    let room = (w - x - 27.).max(12.);
    let mut caption = caption(
        &title,
        if full { font::CAPTION } else { font::BODY },
        if full { font::MEDIUM } else { font::NORMAL },
        if full || hover { INK } else { LESS },
    )
    .single_line()
    .max_w(room)
    .truncate_fade()
    .absolute(x, y);
    if tabs::measure(&title) > room {
        caption = caption.help(title.clone());
    }
    card = card.child(caption);
    if full {
        let secondary = issue.map(str::to_string).unwrap_or_else(|| {
            let created = s.shell.gallery.order == Order::Created;
            s.shell
                .index
                .get(path)
                .map(|v| time_label(if created { v.created } else { v.modified }, created))
                .unwrap_or_default()
        });
        card = card.child(txt(
            secondary,
            font::MICRO,
            if issue.is_some() { WARNING } else { MUTED },
            x,
            y + 21.,
        ));
    } else if issue.is_some() {
        card = card.child(rect(w - 14., 16., 6., 6., 3., WARNING));
    }
    if full && (hover || pressed || starred) {
        let target = path.clone();
        let id = format!("star-{i}");
        let text = if starred {
            "取消收藏"
        } else {
            "收藏项目"
        };
        let button = controls::action(&id, text, 28., 28., move |s: &mut Studio, _| {
            s.toggle_star(target.clone())
        })
        .a11y_selected(starred)
        .fill(c(MEDIA_TILE).alpha(0.79))
        .hover_fill(c(MEDIA_BUTTON))
        .press_fill(c(MEDIA))
        .radius(radius::SMALL)
        .center()
        .child(icon(
            if starred {
                "favorite-solid"
            } else {
                "favorite"
            },
            17.,
            if starred { MEDIA_FAVORITE } else { ON_MEDIA },
        ));
        card = card.child(paida_ui::hint::<Studio>(button, &id, text).absolute(w - 32., 12.));
    }
    let id = format!("project-more-{i}");
    let anchor = id.clone();
    let target = path.clone();
    let focused = s.shell.gallery.control_focus.as_ref() == Some(path);
    let focus_target = path.clone();
    let menu_button = controls::tool(
        &id,
        "more",
        "更多操作",
        25.,
        25.,
        Style::Plain,
        move |s: &mut Studio, _| {
            s.card_menu(target.clone(), [0., 0.], full);
            if let Some(menu) = &mut s.shell.projects {
                menu.anchor = Some(anchor.clone());
            }
        },
    )
    .on_focus_change(move |s: &mut Studio, on, tx| {
        let focus = &mut s.shell.gallery.control_focus;
        if on {
            *focus = Some(focus_target.clone());
        } else if focus.as_ref() == Some(&focus_target) {
            *focus = None;
        }
        tx.instant();
    })
    .absolute(w - 25., y - 4.);
    card.child(if hover || pressed || focused {
        menu_button
    } else {
        menu_button.layer_opacity(0.)
    })
}
fn create(w: f32, h: f32, drama: bool) -> El {
    let name = if drama {
        "新建短剧项目"
    } else {
        "新建项目"
    };
    controls::action(
        "library-create",
        name,
        w + 8.,
        h + 64.,
        move |s: &mut Studio, _| {
            if drama {
                s.launch(None, hub::Intent::Go(Stage::Assets));
            } else {
                s.create_workspace();
            }
        },
    )
    .radius(radius::MENU)
    .hover_fill(c(PROJECT.hover))
    .press_fill(c(PROJECT.pressed))
    .child(
        rect(4., 4., w, h, radius::ELEMENT, PROJECT_EMPTY)
            .center()
            .child(icon("add", 26., LESS)),
    )
    .child(title(name, font::CAPTION, space::MD, h + 14.))
}
pub(super) fn grid(s: &Studio, rect: [f32; 4], items: Vec<usize>, full: bool, new: bool) -> El {
    let [x, y, width, height] = rect;
    let gap = space::MD;
    let min_width = if full { 214. } else { 180. };
    let cols = ((width + gap) / (min_width + gap)).floor().max(2.) as usize;
    let cw = (width - gap * (cols - 1) as f32) / cols as f32;
    let ch = (cw / metrics::COVER_ASPECT).round();
    let rows = rune::col()
        .key(if full {
            "library-grid"
        } else {
            "recent-projects"
        })
        .absolute(x - 4., y - 4.)
        .size(width + 8., height.max(0.))
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::SMALL);
    let entries = std::iter::once(None)
        .take(usize::from(new))
        .chain(items.into_iter().map(Some))
        .collect::<Vec<_>>();
    let count = entries.len().div_ceil(cols);
    let row_height = ch + if full { 74. } else { 54. };
    // Rune asks for rows after the outer render has returned, including on
    // scroll-only frames. Carry this window's palette into that callback.
    let dark = appearance::dark();
    let build = move |s: &Studio, n: usize| {
        appearance::render(dark, || {
            let mut row = el().size(width + space::XS, row_height).shrink_by(0.);
            for (col, index) in entries.iter().skip(n * cols).take(cols).enumerate() {
                let cell = match *index {
                    None => create(cw, ch, s.shell.gallery.category == Category::Drama),
                    Some(i) if i < s.shell.recent.len() => tile(s, i, cw, ch, full),
                    Some(_) => continue,
                };
                row = row.child(cell.absolute((cw + gap) * col as f32, 0.));
            }
            row
        })
    };
    if !full || count <= 4 {
        return rows.children((0..count).map(|n| build(s, n)));
    }
    rows.child(
        rune::col()
            .key("project-rows")
            .growth(rune::GrowthSpec::default())
            .virtual_rows(
                count,
                row_height,
                move |_: &Studio, i| format!("grid-{cols}-{i}").into(),
                build,
            ),
    )
}
