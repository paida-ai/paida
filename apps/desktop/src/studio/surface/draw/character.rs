//! A character's voice is a normal upstream audio asset. It can be played,
//! reused and disconnected with the existing canvas actions.
use super::*;
use crate::canvas::{AssetRole, Node};
use paida_core::audio::{AUDIO_EXTENSIONS, is_audio_extension};
use rune::FileDialogOptions;

pub(super) fn is_character(n: &Node) -> bool {
    n.kind == Kind::Image && n.role() == AssetRole::Character && n.camera().is_none()
}

impl Studio {
    pub(in crate::studio) fn open_character_audio(&mut self, id: Id, tx: &mut Tx) {
        if self.project_transition_pending()
            || self.prompt_composing()
            || !self.board.get(id).is_some_and(is_character)
        {
            return;
        }
        self.sync_text();
        self.editor.selected_link = None;
        self.session.selected = vec![id];
        self.after_edit();
        self.draft.close_popover();
        tx.blur();
        let root = self.session.root.clone();
        let canvas = self.board.active_canvas_id();
        tx.open_file(
            FileDialogOptions {
                title: "添加角色音频".into(),
                filters: vec![("音频".into(), AUDIO_EXTENSIONS.map(String::from).to_vec())],
                ..Default::default()
            },
            move |s: &mut Studio, result, tx| {
                let path = match result {
                    Ok(Some(v)) => v,
                    Ok(None) => return,
                    Err(_) => return s.session.jobs.note("无法打开本机音频选择器"),
                };
                if s.project_transition_pending()
                    || s.session.root != root
                    || s.board.active_canvas_id() != canvas
                    || !s.board.get(id).is_some_and(is_character)
                {
                    s.session.jobs.note("项目或角色已改变，本次未导入音频");
                    return;
                }
                if !path
                    .extension()
                    .and_then(|v| v.to_str())
                    .is_some_and(is_audio_extension)
                {
                    s.session
                        .jobs
                        .note("请选择 WAV、MP3、M4A、OGG、FLAC 或 AAC 音频");
                    return;
                }
                if let Err(err) = s.session.import_reference(id, path) {
                    s.session.jobs.note(err);
                } else {
                    tx.wake_after(std::time::Duration::from_millis(50));
                }
                tx.instant();
            },
        );
    }
}

use super::cards::Action;
use paida_ui::{
    controls::action,
    glyph::scaled,
    paint::caption,
    tokens::{font, metrics, radius, space},
};
use rune::{col, row};

fn heading(s: &Studio, n: &Node, width: f32, z: f32) -> El {
    let id = n.id;
    let scene = super::cards::is_scene(n);
    let prefix = if scene { "scene" } else { "character" };
    let done = n.image.is_some();
    let title = caption(
        if scene {
            n.title.as_str()
        } else {
            "基础形象"
        },
        font::SECTION * z,
        font::MEDIUM,
        drama::INK,
    )
    .max_w((width - 108. * z).max(1.))
    .single_line()
    .truncate_fade();
    let status = if done { "已添加" } else { "待补充" };
    let flag = el()
        .key(format!("{prefix}-status-{id}"))
        .size(52. * z, 22. * z)
        .radius(radius::CHIP * z)
        .fill(c(if done {
            tone::SUCCESS_BG
        } else {
            tone::WARNING_BG
        }))
        .center()
        .child(label(
            status,
            font::CAPTION * z,
            if done { tone::SUCCESS } else { tone::WARNING },
        ));
    let edit_key = format!("{prefix}-edit-{id}");
    let tip = if scene {
        "编辑场景描述"
    } else {
        "编辑基础形象"
    };
    let pencil = action(
        &edit_key,
        tip,
        metrics::HIT * z,
        metrics::HIT * z,
        move |s: &mut Studio, tx| {
            if scene {
                s.focus_card_prompt(id, tx)
            } else {
                s.open_character_card(id, tx)
            }
        },
    )
    .center()
    .radius(radius::ELEMENT * z)
    .hover_fill(c(drama::ACTION.hover))
    .press_fill(c(drama::ACTION.pressed))
    .child(scaled("pencil", font::SECTION * z, drama::MUTED));
    // The current project has one episode. Only a shot in the actual cut
    // counts as an appearance; an unused reference is not an episode.
    let in_cut = s.board.outputs(id).into_iter().any(|target| {
        s.board
            .get(target)
            .is_some_and(|v| v.kind == Kind::Video && v.roll.main().is_some())
            && s.board.cut_nodes().iter().any(|v| v.id == target)
    });
    let episode = if in_cut {
        "出现集数：第 1 集"
    } else {
        "出现集数：暂无"
    };
    col()
        .key(format!("{prefix}-heading-{id}"))
        .size(width, 56. * z)
        .gap(space::XXS * z)
        .child(
            row()
                .h(metrics::HIT * z)
                .items_center()
                .gap(space::XS * z)
                .child(title)
                .child(flag)
                .child(paida_ui::hint::<Studio>(pencil, &edit_key, tip)),
        )
        .child(label(episode, font::BODY * z, drama::MUTED))
}

fn suggest(id: Id, outfit: bool, z: f32) -> El {
    let (name, title, icon) = if outfit {
        ("outfit", "选择角色服化道", "wardrobe")
    } else {
        ("card", "角色设定卡", "person")
    };
    action(
        format!("character-{name}-{id}"),
        title,
        180. * z,
        metrics::HIT * z,
        move |s: &mut Studio, tx| {
            if outfit {
                s.open_outfit_picker(id, tx)
            } else {
                s.open_character_card(id, tx)
            }
        },
    )
    .center()
    .radius(radius::ELEMENT * z)
    .hover_fill(c(drama::ACTION.hover))
    .press_fill(c(drama::ACTION.pressed))
    .child(
        row()
            .items_center()
            .gap(space::XS * z)
            .child(if outfit {
                let shape = rune::Shape::new().stroke_svg(
                    "M8 3Q12 9 16 3L22 7L19 12L17 11V21H7V11L5 12L2 7ZM12 7V20M9 11H10",
                    1.3 * z,
                    rune::LineCap::Round,
                    c(drama::MUTED),
                );
                rune::canvas(shape.view_box(24., 24.)).size(font::SECTION * z, font::SECTION * z)
            } else {
                scaled(icon, font::SECTION * z, drama::MUTED)
            })
            .child(label(title, font::CONTROL * z, drama::MUTED)),
    )
}

fn portrait(s: &Studio, n: &Node, w: f32, h: f32, z: f32, pending: bool) -> El {
    let mut pane = el()
        .key(format!("character-portrait-{}", n.id))
        .size(w, h)
        .radius(radius::ELEMENT * z)
        .clip_rounded(radius::ELEMENT * z)
        .fill(c(drama::SCREEN));
    if let Some(path) = &n.image {
        let photo = s.source_picture(path, (w.max(h) * 2.).clamp(360., 4096.));
        if photo.error().is_some() {
            return pane.child(s.flat_image(n.id, path, [w, h], false));
        }
        return pane.pixels_fit(photo.pixels(), SurfaceFit::Fit);
    }
    if pending || h < metrics::ROW * z {
        return pane
            .center()
            .child(scaled("person", space::XXL * z, drama::PLACEHOLDER));
    }
    if h >= 198. * z {
        pane = pane.child(
            col()
                .size(w, h)
                .center()
                .gap(space::XXS * z)
                .child(Action::Upload.button(n, 160. * z, metrics::ROW * z, z))
                .child(el().h(space::XS * z))
                .child(label("你还可以试试", font::BODY * z, drama::PLACEHOLDER))
                .child(suggest(n.id, false, z))
                .child(suggest(n.id, true, z))
                .child(Action::Reference.button(n, 180. * z, metrics::HIT * z, z)),
        );
    } else if w >= 340. * z && h >= 86. * z {
        pane = pane.child(
            col()
                .size(w, h)
                .center()
                .gap(space::XXS * z)
                .child(
                    row()
                        .center()
                        .child(Action::Upload.button(n, 140. * z, metrics::ROW * z, z))
                        .child(suggest(n.id, false, z)),
                )
                .child(
                    row()
                        .center()
                        .child(suggest(n.id, true, z))
                        .child(Action::Reference.button(n, 150. * z, metrics::HIT * z, z)),
                ),
        );
    } else {
        pane = pane
            .center()
            .child(Action::Upload.button(n, 160. * z, metrics::ROW * z, z));
    }
    pane
}

fn audio(s: &Studio, n: &Node, width: f32, z: f32) -> El {
    let id = n.id;
    let count = s
        .board
        .inputs(id)
        .into_iter()
        .filter(|&i| s.board.get(i).is_some_and(|v| v.audio.is_some()))
        .count();
    let title = if count == 0 {
        "添加角色音频".into()
    } else {
        format!("添加角色音频 · 已关联 {count} 条")
    };
    action(
        format!("character-audio-{id}"),
        &title,
        width,
        metrics::ROW * z,
        move |s: &mut Studio, tx| s.open_character_audio(id, tx),
    )
    .center()
    .radius(radius::ELEMENT * z)
    .fill(c(drama::CONTROL))
    .hover_fill(c(drama::ACTION.hover))
    .press_fill(c(drama::ACTION.pressed))
    .child(
        row()
            .items_center()
            .gap(space::XS * z)
            .child(scaled("wave", font::SECTION * z, drama::INK))
            .child(
                label(title, font::CONTROL * z, drama::INK)
                    .max_w(width - 40. * z)
                    .single_line()
                    .truncate_fade(),
            ),
    )
}

fn card_scale(s: &Studio, id: Id, [w, h]: Point) -> f32 {
    super::cards::action_zoom(s, id, [w, h])
        .min(w / 240.)
        .min(h / 228.)
        .min(1.5)
}

/// Leave the heading in place while a progress or recovery badge is present.
pub(super) fn status_offset(s: &Studio, id: Id, size: Point) -> f32 {
    (71. - space::XXS) * card_scale(s, id, size)
}

pub(super) fn content(
    s: &Studio,
    n: &Node,
    card: El,
    [w, h]: Point,
    [reserve, room]: Point,
    pending: bool,
) -> El {
    let mut card = card.fill(c(drama::BAR));
    let z = card_scale(s, n.id, [w, h]);
    if z < 0.4 {
        return if let Some(path) = &n.image {
            card.child(s.flat_image(n.id, path, [w, h], false))
        } else {
            card.center()
                .child(scaled("person", (h * 0.18).min(space::XXL), drama::MUTED))
        };
    }
    let pad = space::MD * z;
    let width = w - 2. * pad;
    let header = room >= 196. * z && (width >= 340. * z || room >= 336. * z);
    let top = reserve + if header { 71. * z } else { pad };
    let bottom = reserve + room - pad;
    let has_voice = !pending && room >= 128. * z;
    let portrait_h = bottom
        - top
        - if has_voice {
            (metrics::ROW + space::SM) * z
        } else {
            0.
        };
    if header {
        card = card.child(heading(s, n, width, z).absolute(pad, space::XS * z));
    }
    if portrait_h > 0. {
        let inside = if width < 340. * z {
            z.min(portrait_h / 202.)
        } else {
            z
        };
        card = card.child(portrait(s, n, width, portrait_h, inside, pending).absolute(pad, top));
    }
    if has_voice {
        card = card.child(audio(s, n, width, z).absolute(pad, bottom - metrics::ROW * z));
    }
    card
}

/// Scene cards give the image a square viewport and keep the name, completion
/// state and episode information underneath it, including after upload.
pub(super) fn scene(
    s: &Studio,
    n: &Node,
    card: El,
    [w, h]: Point,
    [reserve, room]: Point,
    pending: bool,
) -> El {
    let z = super::cards::action_zoom(s, n.id, [w, h])
        .min(w / 222.)
        .min(h / 240.)
        .min(1.5);
    let mut card = card.fill(c(drama::BAR));
    if z < 0.4 {
        return if let Some(path) = &n.image {
            card.child(s.flat_image(n.id, path, [w, h], false))
        } else {
            card.center()
                .child(scaled("panels", (h * 0.18).min(space::XXL), drama::MUTED))
        };
    }
    let pad = space::MD * z;
    let width = w - 2. * pad;
    let top = reserve + pad;
    let footer = room >= 282. * z;
    let pane_h = room - 2. * pad - if footer { 64. * z } else { 0. };
    if pane_h > 0. {
        let pane = el()
            .key(format!("scene-picture-{}", n.id))
            .size(width, pane_h)
            .radius(radius::ELEMENT * z)
            .clip_rounded(radius::ELEMENT * z)
            .fill(c(drama::SCREEN));
        let pane = if let Some(path) = &n.image {
            let photo = s.source_picture(path, (width.max(pane_h) * 2.).clamp(360., 4096.));
            if photo.error().is_some() {
                pane.child(s.flat_image(n.id, path, [width, pane_h], false))
            } else {
                pane.pixels_fit(photo.pixels(), SurfaceFit::Fit)
            }
        } else {
            super::cards::actions(pane, n, [width, pane_h], [0., pane_h], z, pending, false)
        };
        card = card.child(pane.absolute(pad, top));
    }
    if footer {
        card = card.child(heading(s, n, width, z).absolute(pad, top + pane_h + space::XS * z));
    }
    card
}
