use super::*;

pub(super) fn section_label(text: &str) -> El {
    caption(text, 10.5, font::NORMAL, tone::MUTED)
}

pub(super) fn wide_add_btn(
    key: &str,
    label: &str,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .button_role()
        .label(label)
        .w(w)
        .h(28.0)
        .center()
        .radius(radius::SMALL)
        .fill(c(tone::CARD))
        .hover(c(tone::HOVER))
        .cursor(Cursor::Pointer)
        .child(caption(label, font::MICRO, font::MEDIUM, tone::INK))
        .on_press(act)
}

/// Compact 1:1 Jimeng 3D studio thumbnail card (fits all 6 rows of character presets cleanly).
pub(super) fn thumb_tile(
    key: String,
    px: &Pixels,
    title: &str,
    subtitle: &str,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    col()
        .key(key)
        .button_role()
        .label(title.to_owned())
        .w(w)
        .h(92.0)
        .px(4.0)
        .py(4.0)
        .gap(3.0)
        .radius(radius::SMALL)
        .fill(c(tone::PANEL))
        .hover(c(tone::HOVER_SOFT))
        .cursor(Cursor::Pointer)
        .child(
            el().size((w - 8.0).max(20.0), 54.0)
                .radius(4.0)
                .clip_rounded(4.0)
                .fill(c(tone::MEDIA))
                .pixels_fit(px, SurfaceFit::Fill),
        )
        .child(caption(title, 10.5, font::MEDIUM, tone::INK))
        .child(caption(subtitle, 9.0, font::NORMAL, tone::MUTED))
        .on_press(act)
}

/// Compact 1:1 Jimeng `运镜` card (single-line title below diagram, zero redundant subtitle).
pub(super) fn motion_tile(
    key: String,
    px: &Pixels,
    title: &str,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    col()
        .key(key)
        .button_role()
        .label(title.to_owned())
        .w(w)
        .h(74.0)
        .px(4.0)
        .py(4.0)
        .gap(3.0)
        .radius(radius::SMALL)
        .fill(c(tone::PANEL))
        .hover(c(tone::HOVER_SOFT))
        .cursor(Cursor::Pointer)
        .child(
            el().size((w - 8.0).max(20.0), 48.0)
                .radius(4.0)
                .clip_rounded(4.0)
                .fill(c(tone::MEDIA))
                .pixels_fit(px, SurfaceFit::Fill),
        )
        .child(caption(title, 10.5, font::MEDIUM, tone::INK))
        .on_press(act)
}

pub(super) fn custom_path_card(
    key: &'static str,
    title: &str,
    desc: &str,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .button_role()
        .label(title)
        .w(w)
        .px(8.0)
        .py(7.0)
        .gap(8.0)
        .items_center()
        .radius(radius::SMALL)
        .fill(c(tone::CARD))
        .hover(c(tone::HOVER))
        .cursor(Cursor::Pointer)
        .child(glyph("compass", 14.0, tone::SECONDARY))
        .child(
            col()
                .gap(2.0)
                .child(caption(title, font::MICRO, font::MEDIUM, tone::INK))
                .child(caption(desc, 9.5, font::NORMAL, tone::MUTED)),
        )
        .on_press(act)
}

pub(super) fn icon_tile(
    key: String,
    icon_name: &str,
    title: &str,
    subtitle: &str,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    col()
        .key(key)
        .button_role()
        .label(title.to_owned())
        .w(w)
        .h(92.0)
        .px(4.0)
        .py(4.0)
        .gap(3.0)
        .radius(radius::SMALL)
        .fill(c(tone::PANEL))
        .hover(c(tone::HOVER_SOFT))
        .cursor(Cursor::Pointer)
        .child(
            el().size((w - 8.0).max(20.0), 54.0)
                .center()
                .radius(4.0)
                .fill(c(tone::MEDIA))
                .child(glyph(icon_name, 18.0, tone::MEDIA_DIM)),
        )
        .child(caption(title, 10.5, font::MEDIUM, tone::INK))
        .child(caption(subtitle, 9.0, font::NORMAL, tone::MUTED))
        .on_press(act)
}
