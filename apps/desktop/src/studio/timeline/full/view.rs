use super::*;

fn text_button(id: Id, key: &str, title: &str, cmd: Command, x: f32, y: f32, w: f32) -> El {
    card::button(
        id,
        key,
        title,
        Some(Action::Full(cmd)),
        box_at(x, y, w, 34.)
            .radius(8.)
            .center()
            .child(label(title, 14., ink::INK).single_line()),
    )
}

fn header(s: &Studio, id: Id, w: f32, insets: ChromeInsets) -> El {
    let x = insets
        .leading
        .max(if cfg!(target_os = "macos") { 90. } else { 16. });
    let r = w - insets.trailing.max(12.);
    let ratio = s.timeline.screen.ratio.title();
    box_at(0., 0., w, 56.)
        .key(format!("timeline-header-{id}"))
        .fill(c(ink::CARD))
        .child(text_button(
            id,
            "more",
            "多轨剪辑器  ⌄",
            Command::More,
            x,
            11.,
            118.,
        ))
        .child(text_button(
            id,
            "draft",
            "当前草稿  ⌄",
            Command::Draft,
            x + 126.,
            11.,
            108.,
        ))
        .child(text_button(
            id,
            "ratio",
            &format!("比例 · {ratio}  ⌄"),
            Command::Ratio,
            r - 334.,
            11.,
            128.,
        ))
        .child(text_button(
            id,
            "note",
            "批注",
            Command::Note,
            r - 197.,
            11.,
            62.,
        ))
        .child(export::header(s, id, r - 125.))
        .child(card::button(
            id,
            "back",
            "关闭全屏编辑并返回画布",
            Some(Action::Full(Command::Back)),
            box_at(r - 36., 10., 36., 36.)
                .radius(8.)
                .center()
                .child(icon("close", 17., ink::INK)),
        ))
}

fn popup(s: &Studio, id: Id, w: f32, h: f32, insets: ChromeInsets, root: El) -> El {
    let editor = &s.timeline.screen;
    let Some(menu) = editor.menu else {
        return root;
    };
    let x = insets
        .leading
        .max(if cfg!(target_os = "macos") { 90. } else { 16. });
    let tile = |x: f32, y: f32, w: f32, h: f32| {
        box_at(x, y, w, h)
            .key(format!("timeline-dialog-{id}"))
            .role("dialog")
            .radius(14.)
            .fill(c(ink::POPOVER))
            .border(1., c(ink::TRACK))
            .elevation(tone::POPOVER_SHADOW)
    };
    let menu = match menu {
        Menu::More | Menu::Draft => {
            let left = if menu == Menu::Draft { x + 126. } else { x };
            tile(left, 50., 214., 126.)
                .label("当前项目剪辑")
                .child(text_button(
                    id,
                    "save",
                    "保存当前草稿",
                    Command::Save,
                    8.,
                    8.,
                    198.,
                ))
                .child(text_button(
                    id,
                    "sequence",
                    "项目剪辑顺序",
                    Command::Sequence,
                    8.,
                    46.,
                    198.,
                ))
                .child(text_button(
                    id,
                    "return",
                    "返回画布",
                    Command::Back,
                    8.,
                    84.,
                    198.,
                ))
        }
        Menu::Ratio => {
            let mut options =
                tile(w - insets.trailing.max(12.) - 332., 50., 152., 170.).label("预览比例");
            for (i, ratio) in [Ratio::Native, Ratio::Wide, Ratio::Vertical, Ratio::Square]
                .into_iter()
                .enumerate()
            {
                let key = format!("ratio-{i}");
                let item = text_button(
                    id,
                    &key,
                    ratio.title(),
                    Command::SetRatio(ratio),
                    8.,
                    8. + 40. * i as f32,
                    136.,
                );
                options = options.child(if ratio == editor.ratio {
                    item.fill(c(ink::SELECTED))
                } else {
                    item
                });
            }
            options
        }
        Menu::Note => {
            let width = (w - 56.).min(476.);
            let field = controls::edit(
                "timeline-note-field",
                &editor.notes,
                |s: &mut Studio| &mut s.timeline.screen.notes,
                "写下这段剪辑的批注",
                width - 64.,
                122.,
                14.,
            );
            tile((w - width) / 2., (h - 288.) / 2., width, 288.)
                .label("剪辑批注")
                .child(label("剪辑批注", 16., ink::INK).absolute(22., 18.))
                .child(label("随多轨剪辑器保存", 12., ink::MUTED).absolute(114., 21.))
                .child(
                    box_at(20., 55., width - 40., 148.)
                        .radius(9.)
                        .fill(c(ink::CONTROL))
                        .child(field.absolute(12., 12.)),
                )
                .child(text_button(
                    id,
                    "cancel-note",
                    "取消",
                    Command::Dismiss,
                    width - 186.,
                    227.,
                    72.,
                ))
                .child(
                    text_button(
                        id,
                        "save-note",
                        "保存批注",
                        Command::SaveNote,
                        width - 107.,
                        227.,
                        87.,
                    )
                    .fill(c(ink::SELECTED)),
                )
        }
    };
    root.child(menu.modal_tx(true, move |s: &mut Studio, tx| {
        act(s, id, Action::Full(Command::Dismiss), tx)
    }))
}

pub(in crate::studio) fn screen(
    s: &Studio,
    w: f32,
    h: f32,
    content: f32,
    insets: ChromeInsets,
) -> El {
    let Some(id) = s.timeline.owner else {
        return el();
    };
    let Some(node) = s.board.get(id) else {
        return el();
    };
    let editor = &s.timeline.screen;
    let area = (content - 24.).max(320.);
    let axis = (area / 1200. * 232.).clamp(140., 246.).min(h * 0.36);
    let body = (h - 56. - axis - 36.).max(80.);
    let side = if editor.collapsed {
        46.
    } else {
        (area * 0.4).clamp(292., 360.)
    };
    let preview_w = (area - side - 12.).max(180.);
    let root = el()
        .size(w, h)
        .key("timeline-full")
        .fill(c(ink::CANVAS))
        .child(header(s, id, w, insets))
        .child(library::panel(s, id, side, body).absolute(12., 68.))
        .child(monitor::panel(s, id, preview_w, body).absolute(side + 24., 68.))
        .child(card::fit(s, node, area, axis).absolute(12., h - axis - 12.));
    let root = library::drop_zone(s, root);
    let root = popup(s, id, w, h, insets, root);
    let root = export::overlay(s, id, content, h, root);
    crate::studio::panel::notice(s, content, h, root)
}
