//! 1:1 Jimeng-aligned canvas card for `Kind::Stage3D` nodes:
//! Square card (`280×280`), muted empty prompt (`在 3D 空间中设计角色、机位与镜头`)
//! and neutral rounded button (`进入导演台`), or full-bleed rendered poster preview.
use crate::studio::{Studio, controls::glyph};
use paida_core::canvas::Node;
use paida_ui::{
    controls::ButtonExt,
    paint::{c, caption},
    tokens::{self as tone, font, radius},
};
use rune::{Cursor, El, SurfaceFit, Tx, col, el, row};

mod drama;

pub fn card(s: &Studio, n: &Node, x: f32, y: f32, nw: f32, nh: f32) -> El {
    if s.drama_canvas() {
        return drama::view(s, n, [x, y, nw, nh]);
    }
    let id = n.id;
    let stage = n.stage.as_ref();
    let cam_count = stage.map_or(1, |st| st.camera_count.max(1));
    let poster_rel = stage.and_then(|st| st.poster.as_deref());
    let has_poster = poster_rel.is_some_and(|p| s.session.root.join(p).is_file());

    let mut root = el()
        .key(format!("stage3d-card-{id}"))
        .size(nw, nh)
        .radius(radius::MENU)
        .clip_rounded(radius::MENU)
        .fill(c(if has_poster {
            tone::MEDIA_TILE
        } else {
            tone::CARD
        }))
        .border(1.0, c(tone::EDGE));

    if has_poster && let Some(rel) = poster_rel {
        let px = s
            .source_picture(rel, nw.max(nh).clamp(240.0, 640.0))
            .pixels()
            .clone();
        root = root
            .child(
                el().absolute(0.0, 0.0)
                    .size(nw, nh)
                    .pixels_fit(&px, SurfaceFit::Fill),
            )
            .child(
                el().absolute(0.0, 0.0)
                    .size(nw, nh)
                    .fill(c(tone::SCRIM).alpha(0.24)),
            )
            .child(
                row()
                    .absolute(10.0, 10.0)
                    .h(22.0)
                    .px(8.0)
                    .gap(4.0)
                    .items_center()
                    .radius(radius::SMALL)
                    .fill(c(tone::SCRIM).alpha(0.58))
                    .child(glyph("cube", 11.0, tone::ON_MEDIA))
                    .child(caption(
                        format!("3D · {cam_count} 机位"),
                        font::MICRO,
                        font::MEDIUM,
                        tone::ON_MEDIA,
                    )),
            );
    }

    let cta_w = (nw - 80.0).clamp(96.0, 118.0);
    let cta = el()
        .key(format!("stage3d-open-{id}"))
        .button_role()
        .label("进入导演台")
        .size(cta_w, 32.0)
        .center()
        .radius(radius::ELEMENT)
        .fill(
            c(if has_poster { tone::SCRIM } else { tone::PAPER }).alpha(if has_poster {
                0.72
            } else {
                1.0
            }),
        )
        .hover(c(if has_poster {
            tone::MEDIA_BUTTON
        } else {
            tone::HOVER
        }))
        .border(
            1.0,
            c(if has_poster {
                tone::ON_MEDIA
            } else {
                tone::EDGE_STRONG
            })
            .alpha(if has_poster { 0.22 } else { 0.75 }),
        )
        .cursor(Cursor::Pointer)
        .child(caption(
            "进入导演台",
            font::CAPTION,
            font::MEDIUM,
            if has_poster {
                tone::ON_MEDIA
            } else {
                tone::INK
            },
        ))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.stage_open(id);
            tx.instant();
        });

    if !has_poster {
        root = root.child(
            col()
                .absolute(0.0, 0.0)
                .size(nw, nh)
                .center()
                .gap(10.0)
                .child(glyph("cube", 22.0, tone::MUTED))
                .child(caption(
                    "在 3D 空间中设计角色、机位与镜头",
                    font::MICRO,
                    font::NORMAL,
                    tone::MUTED,
                ))
                .child(cta),
        );
    } else {
        root = root.child(el().absolute(0.0, 0.0).size(nw, nh).center().child(cta));
    }

    root.on_secondary_press_local(move |s: &mut Studio, p, tx| {
        if s.shell.enabled {
            s.open_node_popup(id, [x + p.x, y + p.y]);
            tx.instant();
        }
    })
}
