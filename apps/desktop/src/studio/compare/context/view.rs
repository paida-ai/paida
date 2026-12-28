use super::*;
use paida_ui::paint::rect;
use transport::{Command, apply, playable};

const WIDTH: f32 = 344.;
const HEIGHT: f32 = tone::metrics::HIT;
const GAP: f32 = tone::space::SM;

fn control(s: &Studio, pair: Pair, cmd: Command) -> El {
    let target = pair.target(s, cmd);
    let side = pair.name(target);
    let selected = matches!(cmd, Command::Play(_)) && pair.selected(s, target);
    let (key, text, hint, width) = match cmd {
        Command::In => (
            "compare-context-in",
            "入点".to_owned(),
            format!("暂停在{side}的补拍首帧"),
            60.,
        ),
        Command::Out => (
            "compare-context-out",
            "出点".to_owned(),
            if pair.cut.end == pair.cut.frames {
                format!("补拍到片尾，暂停在{side}的最后一帧")
            } else {
                format!("暂停在{side}的补拍区间之后第一帧")
            },
            60.,
        ),
        Command::Play(t) => {
            let (action, tooltip) = if !selected {
                (
                    "连播",
                    format!("从补拍前开始审看{side}，播到补拍后自动暂停"),
                )
            } else if s.deck.mode() == Mode::Playing {
                ("暂停", format!("暂停{side}，保留当前对比位置"))
            } else {
                (
                    "继续",
                    format!("从当前位置继续审看{side}，播到补拍后自动暂停"),
                )
            };
            let key = if t == pair.left {
                "compare-context-left"
            } else {
                "compare-context-right"
            };
            (key, format!("{action}{side}"), tooltip, 100.)
        }
    };
    let ready = playable(s, target);
    let mut item = kit::button(
        key,
        &text,
        width,
        HEIGHT,
        false,
        ready.is_ok(),
        move |s: &mut Studio, _| apply(s, pair, cmd),
    )
    .radius(tone::radius::TILE);
    if selected && ready.is_ok() {
        item = item
            .a11y_selected(true)
            .fill(c(tone::ACCENT_SOFT))
            .hover_fill(c(tone::ACCENT_ACTIVE))
            .press_fill(c(tone::TOOL.pressed));
    }
    paida_ui::hint::<Studio>(item, key, ready.err().unwrap_or(&hint))
}

fn track(s: &Studio, pair: Pair) -> El {
    let cut = pair.cut;
    let scale = WIDTH / (cut.tail() - cut.lead()) as f32;
    let x1 = (cut.start - cut.lead()) as f32 * scale;
    let len = (cut.end - cut.start) as f32 * scale;
    let caption = cut.caption();
    let mut area = el()
        .size(WIDTH, HEIGHT)
        .child(
            label(&caption, tone::font::CAPTION, tone::SECONDARY)
                .key("compare-context-range")
                .label(caption.clone())
                .single_line()
                .truncate_fade()
                .max_w(WIDTH),
        )
        .child(rect(0., 23., WIDTH, 4., 2., tone::EDGE))
        .child(
            rect(x1, 22., len, 6., 2., tone::BLUE)
                .key("compare-context-section")
                .label("补拍画面"),
        );
    if let Some(at) = pair
        .active(s)
        .and_then(|t| s.player_for(t))
        .filter(|p| !p.is_seeking())
        .and_then(Player::presented_time)
        .filter(|pts| pts.is_finite() && *pts >= 0.)
        .map(|pts| crate::video::cfr_frame(pts, cut.fps))
        .filter(|frame| (cut.lead()..cut.tail()).contains(frame))
    {
        let x = (at - cut.lead()) as f32 * scale;
        area = area.child(
            rect((x - 1.).clamp(0., WIDTH - 2.), 19., 2., 12., 1., tone::INK)
                .key("compare-context-head"),
        );
    }
    area
}

fn restore(s: &Studio, link: Edit) -> El {
    let key = format!("compare-source-{}-{}", link.take.node, link.take.take);
    let version = |t: Target| {
        s.board
            .get(t.node)
            .and_then(|n| n.roll.iter().position(|c| c.id == t.take))
            .map_or(0, |n| n + 1)
    };
    let text = format!(
        "V{} 与原片 V{} 对比",
        version(link.take),
        version(link.source)
    );
    let ready = playable(s, link.source).and_then(|_| playable(s, link.take));
    let run = move |s: &mut Studio, _: &mut Tx| {
        if !s.deck.expanded()
            && !s.project_transition_pending()
            && matches!(current(s), Some(Panel::Restore(items)) if items.contains(&Some(link)))
        {
            set_pair(s, link.source, link.take);
        }
    };
    let item = kit::button(&key, &text, 180., HEIGHT, false, ready.is_ok(), run)
        .radius(tone::radius::TILE);
    let hint = ready
        .err()
        .unwrap_or("左侧放原片，右侧放这条补拍，可对照前后镜头连播。主片不变");
    paida_ui::hint::<Studio>(item, &key, hint)
}

pub(in crate::studio::compare) fn controls(s: &Studio, panel: Panel, w: f32) -> El {
    let layer = row().size(w, HEIGHT).center().items_center().gap(GAP);
    match panel {
        Panel::Playback(pair) => layer
            .child(control(s, pair, Command::Play(pair.left)))
            .child(control(s, pair, Command::In))
            .child(track(s, pair))
            .child(control(s, pair, Command::Out))
            .child(control(s, pair, Command::Play(pair.right))),
        Panel::Restore(links) => links
            .into_iter()
            .flatten()
            .fold(layer, |layer, link| layer.child(restore(s, link))),
    }
}
