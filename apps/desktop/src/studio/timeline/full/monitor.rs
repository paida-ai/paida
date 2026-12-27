use super::*;
use rune::SurfaceFit;

fn empty(id: Id, w: f32, h: f32, body: El) -> El {
    let cx = w * 0.5;
    let cy = h * 0.5;
    body.child(icon("sparkle", 26., ink::MUTED).absolute(cx - 13., cy - 79.))
        .child(
            box_at(0., cy - 40., w, 37.)
                .center()
                .child(label("选好素材，告诉 AI 你想怎么剪", 16., ink::MUTED).single_line()),
        )
        .child(card::button(
            id,
            "empty-upload",
            "从本地上传视频或声音",
            Some(Action::Full(Command::Upload)),
            box_at(cx - 143., cy + 19., 134., 40.)
                .radius(10.)
                .center()
                .fill(c(ink::SELECTED))
                .child(label("从本地上传", 14., ink::INK)),
        ))
        .child(card::button(
            id,
            "create",
            "去画布创作",
            Some(Action::Full(Command::Back)),
            box_at(cx + 9., cy + 19., 134., 40.)
                .radius(10.)
                .center()
                .fill(c(ink::CONTROL))
                .child(label("去画布创作", 14., ink::INK)),
        ))
}

pub(super) fn panel(s: &Studio, id: Id, w: f32, h: f32) -> El {
    let t = &s.timeline;
    let body = el()
        .size(w, h)
        .radius(14.)
        .clip_rounded(14.)
        .key(format!("timeline-preview-{id}"))
        .fill(c(ink::SCREEN));
    if t.snapshot.duration <= 0. {
        return empty(id, w, h, body);
    }
    let mut body = body;
    let clip = t
        .snapshot
        .at(t.cursor)
        .and_then(|cue| s.board.project_node(cue.node_id))
        .and_then(|n| n.roll.main());
    if let Some(source) = clip
        && !t.picture_hidden
    {
        let first = t
            .snapshot
            .videos
            .first()
            .and_then(|v| s.board.project_node(v.node_id))
            .and_then(|n| n.roll.main())
            .unwrap_or(source);
        let aspect = t
            .screen
            .ratio
            .aspect(first.width.max(1) as f32 / first.height.max(1) as f32);
        let height = h.min(w / aspect);
        let width = aspect * height;
        let mut area = box_at((w - width) * 0.5, (h - height) * 0.5, width, height)
            .key(format!("timeline-monitor-{id}"))
            .fill(c(tone::MEDIA))
            .clip_rounded(0.);
        let poster = s.source_picture(&source.poster(), width);
        area =
            area.child(box_at(0., 0., width, height).pixels_fit(poster.pixels(), SurfaceFit::Fit));
        if let Some(layer) = t
            .playback
            .as_ref()
            .and_then(|p| p.video_layer(width, height))
        {
            area = area.child(layer);
        }
        body = body.child(area);
    } else {
        let msg = if t.picture_hidden {
            "画面已隐藏"
        } else {
            "声音预览"
        };
        body = body.child(box_at(0., h * 0.5 - 22., w, 44.).center().child(label(
            msg,
            16.,
            ink::MUTED,
        )));
    }
    let running = t.running(id);
    body.child(card::button(
        id,
        "screen-play",
        if running {
            "暂停剪辑预览"
        } else {
            "播放剪辑预览"
        },
        Some(Action::Play),
        box_at(14., h - 52., 38., 38.)
            .radius(19.)
            .center()
            .fill(c(tone::MEDIA).alpha(0.68))
            .child(icon(
                if running { "pause" } else { "play" },
                17.,
                tone::ON_MEDIA,
            )),
    ))
    .child(
        box_at(60., h - 50., 157., 34.)
            .center()
            .radius(8.)
            .fill(c(tone::MEDIA).alpha(0.65))
            .child(label(
                format!(
                    "{} / {}",
                    card::stamp(t.cursor),
                    card::stamp(t.snapshot.duration)
                ),
                14.,
                tone::ON_MEDIA,
            )),
    )
}
