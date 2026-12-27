//! Project-owned clip picker and live decoder monitor. Only the selected
//! card owns a transient view. Nothing in this layer can launch generation.
use super::*;
use crate::canvas::TIMELINE_AUDIO_TRACKS;
use paida_ui::appearance::Elevation;
use rune::SurfaceFit;

pub(super) struct Source<'a> {
    pub(super) node: &'a Node,
    duration: f64,
    pub(super) blocked: Option<&'static str>,
}

pub(super) fn sources(s: &Studio, tab: Choice) -> Vec<Source<'_>> {
    let sound = tab == Choice::Audio;
    let info = &s.timeline.snapshot;
    let at_capacity = info.audio.len() >= TIMELINE_AUDIO_TRACKS;
    let existing = info
        .videos
        .iter()
        .chain(&info.audio)
        .map(|v| v.node_id)
        .collect::<BTreeSet<_>>();
    let mut items = Vec::new();
    for node in s.board.project_nodes() {
        let duration = if sound && node.kind == Kind::Audio {
            let Some(a) = node
                .audio
                .as_ref()
                .filter(|v| v.valid() && paida_core::audio::is_safe_audio_path(&v.file))
            else {
                continue;
            };
            a.duration_ms as f64 / 1000.
        } else if !sound && node.kind == Kind::Video {
            let Some(clip) = node.roll.main() else {
                continue;
            };
            clip.duration
        } else {
            continue;
        };
        let blocked = if existing.contains(&node.id) {
            Some("已在轨道")
        } else if sound && s.board.get(node.id).is_none() {
            Some("来自其他画布")
        } else if sound && at_capacity {
            Some("声音轨已满")
        } else if !duration.is_finite() || duration <= 0. {
            Some("时长不可用")
        } else {
            None
        };
        items.push(Source {
            node,
            duration,
            blocked,
        });
    }
    // Ready choices come first. Within each group, show newest first.
    items.sort_by_key(|item| (item.blocked.is_some(), std::cmp::Reverse(item.node.id)));
    items
}

pub(super) fn row(s: &Studio, id: Id, item: &Source<'_>, y: f32, w: f32, replace: bool) -> El {
    let Source {
        node,
        duration,
        blocked,
    } = *item;
    let mut preview = box_at(8., 8., 68., 40.)
        .radius(6.)
        .clip_rounded(6.)
        .center()
        .fill(c(ink::CONTROL));
    if let Some(clip) = node.roll.main() {
        let image = s.source_picture(&clip.poster(), 80.);
        preview = preview
            .fill(c(tone::MEDIA))
            .pixels_fit(image.pixels(), SurfaceFit::Fit);
    } else {
        preview = preview.child(icon("volume", 18., ink::MUTED));
    }
    let title = if node.title.is_empty() {
        "未命名素材"
    } else {
        node.title.as_str()
    };
    let subtitle = format!(
        "{}  ·  {duration:.2} 秒",
        s.board.source_name(node.id).unwrap_or("当前画布")
    );
    let action = blocked.unwrap_or(if replace { "替换" } else { "添加" });
    let content = box_at(16., y, w, 56.)
        // Imports prepend a row asynchronously. Never let an old row's
        // moving hit target cover the newly visible material.
        .motion(rune::Spring::NONE)
        .radius(9.)
        .child(preview)
        .child(
            label(title, 14., ink::INK)
                .max_w((w - 194.).max(56.))
                .single_line()
                .truncate_fade()
                .absolute(88., 8.),
        )
        .child(
            label(subtitle, 12., ink::MUTED)
                .max_w((w - 194.).max(56.))
                .single_line()
                .truncate_fade()
                .absolute(88., 30.),
        )
        .child(
            box_at(w - 98., 10., 96., 36.)
                .center()
                .child(label(action, 12., ink::MUTED).single_line()),
        );
    card::button(
        id,
        &format!("pick-{}", node.id),
        &format!("{action} · {title}"),
        blocked.is_none().then_some(Action::Include(node.id)),
        if blocked.is_some() {
            content.layer_opacity(0.55)
        } else {
            content
        },
    )
}

fn tab(id: Id, label_text: &str, tab: Choice, current: Choice, x: f32) -> El {
    let active = tab == current;
    let bg = if active { ink::SELECTED } else { ink::POPOVER };
    let text = if active { ink::INK } else { ink::MUTED };
    let key = if tab == Choice::Audio {
        "picker-audio"
    } else {
        "picker-video"
    };
    card::button(
        id,
        key,
        label_text,
        Some(Action::Add(tab)),
        box_at(x, 51., 84., 30.)
            .center()
            .radius(7.)
            .fill(c(bg))
            .child(label(label_text, 13., text)),
    )
}

fn popup(s: &Studio, id: Id, state: Picker, root: El, w: f32, h: f32) -> El {
    let items = sources(s, state.tab);
    let replace = matches!(state.tab, Choice::Replace(_));
    let sound = state.tab == Choice::Audio;
    let title = if replace {
        "替换镜头"
    } else {
        "添加素材"
    };
    let per_page = (((h - 220.) / 60.).floor() as usize).clamp(1, 6);
    let pages = items.len().div_ceil(per_page).max(1);
    let page = state.page.min(pages - 1);
    let width = (w - 40.).clamp(310., 468.);
    let rows = (per_page.min(items.len())).max(2);
    let height = 152. + rows as f32 * 60.;
    let top = (h - height).max(0.) / 2.;
    let mut dialog = box_at((w - width) / 2., top, width, height)
        .key(format!("timeline-picker-{id}"))
        .role("dialog")
        .label(title)
        .radius(16.)
        .fill(c(ink::POPOVER))
        .border(1., c(ink::TRACK))
        .elevation(tone::POPOVER_SHADOW)
        .child(label(title, 16., ink::INK).absolute(22., 18.))
        .child(card::button(
            id,
            "picker-close",
            "关闭素材选择",
            Some(Action::Close),
            box_at(width - 46., 10., 32., 32.)
                .radius(7.)
                .center()
                .child(icon("close", 16., ink::MUTED)),
        ));
    if !replace {
        dialog = dialog
            .child(tab(id, "项目视频", Choice::Video, state.tab, 16.))
            .child(tab(id, "声音轨", Choice::Audio, state.tab, 104.));
        if sound {
            dialog = dialog.child(
                label("当前画布 · 最多两轨同时播放", 12., ink::MUTED)
                    .max_w(width - 214.)
                    .single_line()
                    .truncate_fade()
                    .absolute(199., 58.),
            );
        }
    } else {
        dialog = dialog
            .child(label("只更换当前片段，原素材保留在项目中", 13., ink::MUTED).absolute(22., 57.));
    }
    if items.is_empty() {
        let empty = if sound {
            "当前项目没有可用声音"
        } else {
            "当前项目没有已选片的视频"
        };
        let help = if sound {
            "先在当前画布导入或生成声音素材"
        } else {
            "先在画布导入视频，或为已生成的镜头选片"
        };
        dialog = dialog
            .child(
                box_at(0., 116., width, 28.)
                    .center()
                    .child(label(empty, 14., ink::INK)),
            )
            .child(
                box_at(0., 145., width, 24.)
                    .center()
                    .child(label(help, 12., ink::MUTED)),
            );
    } else {
        for (i, item) in items
            .iter()
            .skip(per_page * page)
            .take(per_page)
            .enumerate()
        {
            dialog = dialog.child(row(s, id, item, 90. + i as f32 * 60., width - 32., replace));
        }
    }
    let caption = if sound {
        "从片头开始同步播放"
    } else {
        "与全屏剪辑共用镜头顺序"
    };
    dialog = dialog.child(label(caption, 12., ink::MUTED).absolute(22., height - 34.));
    if pages > 1 {
        let y = height - 45.;
        dialog = dialog
            .child(card::button(
                id,
                "picker-prev",
                "上一页",
                page.checked_sub(1).map(Action::Page),
                box_at(width - 142., y, 34., 32.)
                    .center()
                    .radius(7.)
                    .child(icon("left", 14., ink::MUTED)),
            ))
            .child(box_at(width - 108., y, 58., 32.).center().child(label(
                format!("{} / {pages}", page + 1),
                12.,
                ink::MUTED,
            )))
            .child(card::button(
                id,
                "picker-next",
                "下一页",
                (page + 1 < pages).then_some(Action::Page(page + 1)),
                box_at(width - 50., y, 34., 32.)
                    .center()
                    .radius(7.)
                    .child(icon("right", 14., ink::MUTED)),
            ));
    }
    root.child(box_at(0., 0., w, h).fill(c(tone::SCRIM).alpha(0.42)))
        .child(dialog.modal_tx(true, move |s: &mut Studio, tx| {
            act(s, id, Action::Close, tx)
        }))
}

fn monitor(s: &Studio, id: Id, w: f32, h: f32) -> Option<El> {
    if s.timeline.picture_hidden {
        return None;
    }
    let at = s.timeline.cursor;
    let playback = s.timeline.playback.as_ref()?;
    let cue = s.timeline.snapshot.at(at)?;
    let current = s.board.project_node(cue.node_id)?;
    let clip = current.roll.main()?;
    let owner = s.board.get(id)?;
    let [left, top] = s.location(id);
    let z = s.board.view.zoom;
    let bottom = top + owner.size[1] * z;
    let room_above = top - 88.;
    let room_below = h - bottom - 64.;
    let ratio = (clip.width as f32 / clip.height.max(1) as f32).clamp(0.5, 2.35);
    let height = room_above
        .max(room_below)
        .clamp(120., 272.)
        .min(420. / ratio)
        .min(h * 0.42);
    let width = (height * ratio).max(190.).min(w * 0.66);
    let x = (left + (owner.size[0] * z - width) * 0.5).clamp(24., (w - width - 24.).max(24.));
    let y = if room_above >= height {
        top - height - 50.
    } else {
        bottom + 12.
    }
    .clamp(48., (h - height - 20.).max(48.));
    let poster = s.source_picture(&clip.poster(), width);
    let layer = playback.video_layer(width, height)?;
    Some(
        box_at(x, y, width, height)
            .key(format!("timeline-monitor-{id}"))
            .radius(12.)
            .clip_rounded(12.)
            .fill(c(tone::MEDIA))
            .border(1., c(ink::TRACK))
            .elevation(tone::POPOVER_SHADOW)
            .child(box_at(0., 0., width, height).pixels_fit(poster.pixels(), SurfaceFit::Fit))
            .child(layer)
            .child(
                box_at(0., height - 30., width, 30.)
                    .fill(c(tone::MEDIA).alpha(0.68))
                    .child(
                        label(&current.title, 12., tone::ON_MEDIA)
                            .max_w((width - 102.).max(60.))
                            .single_line()
                            .truncate_fade()
                            .absolute(10., 6.),
                    )
                    .child(
                        label(card::stamp(at), 12., tone::ON_MEDIA)
                            .single_line()
                            .absolute(width - 76., 6.),
                    ),
            )
            .child(card::button(
                id,
                "monitor-close",
                "停止预览并关闭画面",
                Some(Action::Dismiss),
                box_at(width - 35., 6., 28., 28.)
                    .radius(14.)
                    .center()
                    .fill(c(tone::MEDIA).alpha(0.64))
                    .child(icon("close", 14., tone::ON_MEDIA)),
            )),
    )
}

pub(in crate::studio) fn overlay(s: &Studio, w: f32, h: f32, root: El) -> El {
    let Some(id) = s.timeline.owner else {
        return root;
    };
    if s.session.selected.as_slice() != [id]
        || s.board
            .get(id)
            .is_none_or(|node| node.kind != Kind::Timeline)
    {
        return root;
    }
    if s.timeline.export.open {
        export::overlay(s, id, w, h, root)
    } else if let Some(state) = s.timeline.picker {
        popup(s, id, state, root, w, h)
    } else if let Some(layer) = monitor(s, id, w, h) {
        root.child(layer)
    } else {
        root
    }
}
