//! Separate script intake and recent project shelf, as on the review desktop.
use super::*;
pub(super) const ASPECTS: [&str; 4] = ["原比例", "16:9", "9:16", "1:1"];
pub(super) const STYLES: [&str; 5] = ["不指定", "电影写实", "手绘动画", "复古胶片", "水墨"];
pub(super) fn script_text(hub: &Hub) -> String {
    let mut text = hub.script.text.clone();
    let mut notes = Vec::new();
    if hub.aspect > 0 {
        notes.push(format!("画幅 {}", ASPECTS[hub.aspect]));
    }
    if hub.style > 0 {
        notes.push(format!("风格 {}", STYLES[hub.style]));
    }
    if !notes.is_empty() {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&notes.join(" · "));
    }
    text
}
fn slab(s: &Studio, wide: f32, ph: f32) -> El {
    let hub = &s.shell.hub;
    let mode = hub.intake;
    let prompt = match mode {
        0 => "粘贴现有剧本，或从本机选择纯文本文件…",
        1 => "写下短剧设想。雨夜的末班电车上，一个消失三年的人打来了电话……",
        _ => "从一张画布开始，先整理人物、场景和拍摄参考。",
    };
    let mut slab = el()
        .size(wide, ph)
        .fill(c(PANEL_QUIET))
        .border(space::HAIR, c(SLOT))
        .radius(radius::WINDOW)
        .clip_rounded(radius::WINDOW);
    let tw = wide / 3.;
    for (i, (ic, name)) in [
        ("import", "上传剧本"),
        ("prompt", "剧本创作"),
        ("open", "短剧画布"),
    ]
    .into_iter()
    .enumerate()
    {
        let chosen = i == mode;
        let tab = controls::action(
            format!("intake-{i}"),
            name,
            tw,
            37.,
            move |s: &mut Studio, _| s.shell.hub.intake = i,
        )
        .a11y_selected(chosen)
        .fill(c(if chosen { PANEL } else { CARD }))
        .hover(c(HOVER_SOFT))
        .press(c(ROW.pressed))
        .child(icon(ic, 16., if chosen { INK } else { MUTED }).absolute(tw / 2. - 42., 11.))
        .child(
            caption(
                name,
                font::BODY,
                if chosen { font::BOLD } else { font::NORMAL },
                if chosen { INK } else { LESS },
            )
            .absolute(tw / 2. - 16., 9.),
        );
        slab = slab.child(tab.absolute(i as f32 * tw, 0.));
    }
    let fw = (wide * 0.255).min(230.);
    let fh = ph - 118.;
    let name = if mode == 0 && hub.script.text.is_empty() {
        "添加剧本"
    } else if mode == 0 {
        "追加剧本"
    } else {
        "添加素材"
    };
    let mut insert = controls::action("home-local", name, fw, fh, move |s: &mut Studio, tx| {
        if mode == 0 {
            s.choose_script(tx);
        } else {
            s.show_dialog(Dialog::Pick(Source::Drama));
        }
    })
    .border(space::HAIR, c(SLOT))
    .radius(radius::MENU)
    .hover(c(EDGE_SOFT))
    .press(c(ROW.pressed));
    if let Some(photo) = &hub.script_asset
        && mode != 0
    {
        insert = insert.child(photo.preview(s, fw, fh, radius::MENU));
    } else {
        insert = insert
            .child(
                rect(
                    fw / 2. - 12.,
                    fh / 2. - 34.,
                    24.,
                    24.,
                    radius::MENU,
                    SELECTED,
                )
                .center()
                .child(icon("add", 15., INK)),
            )
            .child(center(name, font::BODY, INK, fw, 22.).absolute(0., fh / 2. - 3.))
            .child(
                center(
                    if mode == 0 {
                        "TXT / MD"
                    } else {
                        "引用已有素材"
                    },
                    font::MICRO,
                    MUTED,
                    fw,
                    20.,
                )
                .absolute(0., fh / 2. + 19.),
            );
    }
    let field_w = wide - fw - 71.;
    let field = controls::edit(
        "drama-idea",
        &hub.script,
        |s: &mut Studio| &mut s.shell.hub.script,
        prompt,
        field_w,
        fh - 20.,
        font::LEAD,
    );
    slab = slab
        .child(insert.absolute(space::MD, 52.))
        .child(text_viewport("drama-scroll", field, field_w, fh - 20.).absolute(fw + 40., 64.));
    if let Some(pic) = &hub.script_asset {
        slab = slab.child(pic.remove_button(s, Source::Drama).absolute(fw - 29., 59.));
    }
    let aspect = if hub.aspect == 0 {
        "画幅"
    } else {
        ASPECTS[hub.aspect]
    };
    let style = if hub.style == 0 {
        "风格"
    } else {
        STYLES[hub.style]
    };
    let mut x = 13.;
    for (i, (ic, caption)) in [
        ("at", "引用"),
        ("prompt", "技能"),
        ("palette", style),
        ("frame", aspect),
        ("sliders", "设置"),
    ]
    .into_iter()
    .enumerate()
    {
        let tw = if i == 2 && hub.style != 0 { 90. } else { 67. };
        slab = slab.child(
            controls::action(
                format!("intake-tool-{i}"),
                caption,
                tw,
                32.,
                move |s: &mut Studio, _| match i {
                    0 => s.show_dialog(Dialog::Pick(Source::Drama)),
                    1 => s.show_dialog(Dialog::Skills(Source::Drama)),
                    2 => s.show_dialog(Dialog::Style),
                    3 => s.show_dialog(Dialog::Aspect),
                    _ => s.open_settings(SettingsSection::Appearance),
                },
            )
            .hover(c(PAPER))
            .press(c(ROW.pressed))
            .radius(radius::ELEMENT)
            .child(icon(ic, 16., INK).absolute(7., 8.))
            .child(txt(caption, font::CAPTION, INK, 29., 7.))
            .absolute(x, ph - 48.),
        );
        x += tw + 2.;
    }
    let ready = !hub.script.text.trim().is_empty() || hub.script_asset.is_some();
    if x + 122. < wide {
        slab = slab.child(txt(
            format!("{} 字", hub.script.text.chars().count()),
            font::CAPTION,
            if hub.script.text.len() > files::MAX_SCRIPT {
                WARNING
            } else {
                MUTED
            },
            wide - 121.,
            ph - 40.,
        ));
    }
    if mode == 2 {
        let action = controls::action(
            "open-drama",
            "进入短剧画布",
            32.,
            32.,
            |s: &mut Studio, _| {
                if s.shell.hub.script.text.trim().is_empty() && s.shell.hub.script_asset.is_none() {
                    s.launch(None, Intent::Go(Stage::Assets));
                } else {
                    s.start_idea(Source::Drama)
                }
            },
        )
        .center()
        .radius(radius::TILE)
        .fill(c(ACTION.normal))
        .hover(c(ACTION.hover))
        .press(c(ACTION.pressed))
        .child(icon("send", metrics::TOOL_ICON, ON_PRIMARY));
        return slab.child(
            paida_ui::hint::<Studio>(action, "open-drama", "进入短剧画布")
                .absolute(wide - 50., ph - 48.),
        );
    }
    slab.child(
        send("open-drama", "新建项目并保存剧本", ready, Source::Drama)
            .absolute(wide - 50., ph - 48.),
    )
}

pub(in crate::studio::shell) fn studio(s: &Studio, w: f32, h: f32) -> (El, f32) {
    let wide = (w * 0.91).min(976.);
    let ph = if h < 750. { 251. } else { 302. };
    let top = if h < 750. { 113. } else { 146. };
    let sy = top + ph;
    let deck_h = (w * 0.175).clamp(130., 180.);
    let base = sy + 98. + deck_h;
    let cols = if w < 850. { 3 } else { 4 };
    let cw = (w - space::MD * (cols - 1) as f32) / cols as f32;
    let rh = cw / metrics::COVER_ASPECT + 68.;
    let projects: Vec<_> = s.recent_indices(true).take(12).collect();
    let count = projects.len();
    let bottom = base + 74. + count.div_ceil(cols) as f32 * rh;
    let mut app = el()
        .size(w, bottom)
        .key("studio-start")
        .child(box_at(0., 0., w, top + 90.).radial_gradient(
            [0.5, 0.],
            [0.66, 1.],
            [(0., c(ACCENT_SOFT)), (1., c(BG))],
        ))
        .child(
            landing::dots(s, w * 0.65, top, 22.)
                .layer_opacity(0.31)
                .absolute(w * 0.175, 0.),
        )
        .child(box_at(0., top - 72., w, 46.).center().child(caption(
            "和导演助手聊聊创作想法",
            font::HERO,
            font::MEDIUM,
            INK,
        )))
        .child(slab(s, wide, ph).absolute((w - wide) / 2., top))
        .child(landing::skills(w, sy + 16., true));
    let y = sy + 87.;
    let main_w = (deck_h * metrics::COVER_ASPECT).min(w * 0.37);
    let last = projects
        .iter()
        .map(|&i| &s.shell.recent[i])
        .find(|p| s.opened(p).is_some() || s.shell.index.issue(p).is_none())
        .cloned();
    let (heading, name, image) = match &last {
        Some(path) => (
            "继续上次的项目",
            s.title_for(path),
            gallery::thumb(s, path, main_w, deck_h, radius::TILE),
        ),
        None => (
            "从剧本开始",
            "新建短剧".into(),
            s.poster_art(4, main_w, deck_h, radius::TILE),
        ),
    };
    let main = controls::action(
        "latest-drama",
        heading,
        main_w,
        deck_h,
        move |s: &mut Studio, _| s.launch(last.clone(), Intent::Go(Stage::Script)),
    )
    .radius(radius::TILE)
    .hover(c(ROW.hover))
    .press_scale(duration::PRESS_SCALE)
    .child(image.absolute(0., 0.))
    .child(
        box_at(0., 0., main_w, deck_h)
            .radius(radius::TILE)
            .gradient(rune::Color::TRANSPARENT, c(MEDIA).alpha(0.85)),
    )
    .child(txt(
        heading,
        font::MICRO,
        ON_MEDIA_SECONDARY,
        16.,
        deck_h - 66.,
    ))
    .child(
        caption(
            trim(&name, ((main_w - 32.) / font::BRAND) as usize),
            font::BRAND,
            font::BOLD,
            ON_MEDIA,
        )
        .absolute(16., deck_h - 43.),
    );
    app = app.child(main.absolute(0., y));
    let tw = (w - main_w - 36.) / 2.;
    let th = (deck_h - 10.) / 2.;
    for (i, (art, name, sub)) in [
        (12, "分镜试拍", "查看镜头版本"),
        (14, "全景取景", "从参考图选择视角"),
        (10, "剧集画布", "整理拍摄素材"),
        (13, "角色创作", "定妆、造型与参考"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut card = controls::action(
            format!("drama-tool-{i}"),
            name,
            tw,
            th,
            move |s: &mut Studio, tx| match i {
                0 => s.choose_tool(Board, tx),
                1 => s.choose_tool(Scene, tx),
                2 => s.launch(None, Intent::Go(Stage::Assets)),
                _ => s.choose_tool(Role, tx),
            },
        )
        .radius(radius::MENU)
        .fill(c(HOME_CARD))
        .hover(c(ROW.hover))
        .press(c(ROW.pressed));
        if tw >= 216. {
            card = card.child(
                s.poster_art(art, th * 1.20, th, radius::MENU)
                    .absolute(tw - th * 1.20, 0.),
            );
        }
        card = card
            .child(title(name, font::BODY, 14., th / 2. - 20.))
            .child(txt(sub, font::CAPTION, LESS, 14., th / 2. + 3.));
        app = app.child(card.absolute(
            main_w + 24. + (i % 2) as f32 * (tw + 12.),
            y + (i / 2) as f32 * (th + 10.),
        ));
    }
    let body = app
        .child(title("最近项目", font::CONTROL, 8., base + 31.))
        .child(
            controls::button(
                "browse-drama",
                "全部",
                62.,
                metrics::HIT,
                false,
                true,
                |s: &mut Studio, _| s.show_drama_library(),
            )
            .absolute(w - 62., base + 24.),
        );
    let body = body.children((0..count).map(|i| {
        library::project_tile(s, projects[i], cw, Stage::Script).absolute(
            (i % cols) as f32 * (cw + space::MD),
            base + 67. + (i / cols) as f32 * rh,
        )
    }));
    (body, bottom)
}
