//! Asset thumbnails and labels shared by grid, list and folder views.
use super::*;
use rune::SurfaceFit;

pub(super) fn preview_plate(px: Option<&rune::Pixels>, glyph: &str, w: f32, h: f32) -> El {
    let base = el()
        .size(w, h)
        .radius(radius::SMALL)
        .clip_rounded(radius::SMALL)
        .center()
        .fill(c(PAPER));
    match px {
        // RGBA sources must blend with the same matte in both appearances.
        // Keep the image on a child so it cannot replace the backing paint.
        Some(pixels) => base
            .fill(c(MEDIA_TILE))
            .child(el().size(w, h).pixels_fit(pixels, SurfaceFit::Fill)),
        None => base.child(icon(glyph, (h * 0.45).clamp(16., 22.), LESS)),
    }
}

fn checkbox(checked: bool) -> El {
    rect(
        0.,
        0.,
        16.,
        16.,
        radius::CHIP,
        if checked { BLUE } else { SURF },
    )
    .border(space::HAIR, c(if checked { BLUE } else { EDGE_STRONG }))
    .center()
    .child(icon("check", 12., if checked { ON_PRIMARY } else { SURF }))
}

#[derive(Clone, Copy)]
pub(super) enum CardBadge<'a> {
    None,
    Tag(Id, NodeTag),
    Check(bool),
    Chevron,
    Add,
    Corner(&'a str),
}

pub(super) struct Card<'a> {
    pub key: String,
    pub a11y: String,
    pub tip: String,
    pub title: &'a str,
    pub detail: &'a str,
    pub preview: El,
    pub selected: bool,
    pub badge: CardBadge<'a>,
    pub overlay_tag: Option<(&'static str, bool)>,
    pub multi_check: Option<bool>,
}

pub(super) fn row_card(card: Card<'_>, w: f32, run: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    let h = 56.;
    let right_pad = if matches!(card.badge, CardBadge::None) {
        8.
    } else {
        28.
    };
    let text_w = (w - 64. - right_pad).max(32.);
    let mut face = controls::action(&card.key, &card.a11y, w, h, run)
        .a11y_selected(card.selected)
        .radius(radius::ELEMENT)
        .shrink_by(0.)
        .fill(c(if card.selected { ACCENT_SOFT } else { PANEL }))
        .hover_fill(c(if card.selected {
            ACCENT_SOFT
        } else {
            ROW.hover
        }))
        .press_fill(c(ROW.pressed))
        .child(card.preview.absolute(6., 8.))
        .child(
            caption(
                card.title,
                font::BODY,
                if card.selected {
                    font::MEDIUM
                } else {
                    font::NORMAL
                },
                if card.selected { INK } else { SECONDARY },
            )
            .single_line()
            .max_w(text_w)
            .truncate_fade()
            .absolute(62., 9.),
        )
        .child(
            label(card.detail, font::MICRO, MUTED)
                .single_line()
                .max_w(text_w)
                .truncate_fade()
                .absolute(62., 31.),
        );
    match card.badge {
        CardBadge::None => {}
        CardBadge::Tag(id, tag) => {
            let picker = tags::Picker { id, library: true };
            face = face.child(tags::trigger(picker, tag, space::XL).absolute(w - 28., 16.));
        }
        CardBadge::Check(on) => face = face.child(checkbox(on).absolute(w - 22., 20.)),
        CardBadge::Chevron => {
            face = face.child(icon("right", 14., MUTED).absolute(w - 21., 21.));
        }
        CardBadge::Add => {
            face = face.child(icon("add", 15., LESS).absolute(w - 22., 20.5));
        }
        CardBadge::Corner(_) => {}
    }
    paida_ui::hint::<Studio>(face, &card.key, &card.tip)
}

pub(super) fn grid_card(
    card: Card<'_>,
    cw: f32,
    card_h: f32,
    thumb_h: f32,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let mut thumb = box_at(3., 3., cw - 6., thumb_h)
        .radius(radius::SMALL)
        .clip_rounded(radius::SMALL)
        .child(card.preview);
    if let Some((tag, accent)) = card.overlay_tag {
        thumb = thumb.child(
            center(
                tag,
                font::DETAIL,
                if accent { MEDIA_ACTIVE } else { ON_MEDIA },
                if accent { 34. } else { 30. },
                16.,
            )
            .radius(radius::CHIP)
            .fill(c(MEDIA).alpha(0.76))
            .absolute(4., 4.),
        );
    }
    if let Some(checked) = card.multi_check {
        thumb = thumb.child(
            rect(
                cw - 27.,
                4.,
                17.,
                17.,
                radius::CHIP,
                if checked { BLUE } else { MEDIA_TILE },
            )
            .border(
                space::HAIR,
                c(if checked { BLUE } else { ON_MEDIA_SECONDARY }),
            )
            .center()
            .child(if checked {
                icon("check", 12., ON_MEDIA)
            } else {
                el()
            })
            .layer_opacity(if checked { 1. } else { 0.85 }),
        );
    } else if matches!(card.badge, CardBadge::Chevron) {
        thumb = thumb.child(
            rect(cw - 25., 4., 16., 16., radius::CHIP, MEDIA_TILE)
                .center()
                .child(icon("right", 11., ON_MEDIA))
                .layer_opacity(0.82),
        );
    } else if let CardBadge::Corner(ext) = card.badge {
        let bw = (ext.len() as f32 * 6. + 10.).clamp(26., 42.);
        thumb = thumb.child(
            center(ext, font::DETAIL, ON_MEDIA, bw, 16.)
                .radius(radius::CHIP)
                .fill(c(MEDIA).alpha(0.76))
                .absolute(cw - 10. - bw, thumb_h - 20.),
        );
    }
    let tagged = matches!(card.badge, CardBadge::Tag(..)) && card.multi_check.is_none();
    let mut face = controls::action(&card.key, &card.a11y, cw, card_h, run)
        .a11y_selected(card.selected)
        .radius(radius::ELEMENT)
        .shrink_by(0.)
        .fill(c(if card.selected { ACCENT_SOFT } else { CARD }))
        .hover_fill(c(if card.selected {
            ACCENT_SOFT
        } else {
            ROW.hover
        }))
        .press_fill(c(ROW.pressed))
        .child(thumb)
        .child(
            caption(
                card.title,
                font::CAPTION,
                if card.selected {
                    font::MEDIUM
                } else {
                    font::NORMAL
                },
                if card.selected { INK } else { SECONDARY },
            )
            .single_line()
            .max_w(cw - if tagged { 34. } else { 12. })
            .truncate_fade()
            .absolute(6., thumb_h + 6.),
        )
        .child(
            label(card.detail, font::DETAIL, MUTED)
                .single_line()
                .max_w(cw - 12.)
                .truncate_fade()
                .absolute(6., thumb_h + 23.),
        );
    if let CardBadge::Tag(id, tag) = card.badge
        && tagged
    {
        let picker = tags::Picker { id, library: true };
        face = face.child(tags::trigger(picker, tag, space::XL).absolute(cw - 26., thumb_h + 1.));
    }
    paida_ui::hint::<Studio>(face, &card.key, &card.tip)
}
