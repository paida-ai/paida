//! The generous invisible pointer target is independent of the short visible grip.
use super::*;
use rune::Phase;
pub fn divider(s: &Desk, id: usize, h: f32, limit: f32, current: f32) -> El {
    let left = id == 0;
    let key = if left { "library-splitter" } else { "splitter" };
    let t = s.motion.resize[id].at();
    let held = s.motion.grab == Some(id);
    let length = 26. + t * 19.;
    let mut rail = box_at(0., 0., 12., h)
        .key(key)
        .role("separator")
        .label(if left {
            "调整资产管理宽度"
        } else {
            "调整对话面板大小"
        })
        .cursor(Cursor::ResizeEw)
        .on_hover_change(move |s: &mut Desk, on, tx| {
            if on {
                s.motion.edge = Some(id);
            } else if s.motion.edge == Some(id) {
                s.motion.edge = None;
            }
            tx.instant();
        })
        .on_drag(move |s: &mut Desk, d, tx| {
            if d.phase == Phase::Down {
                s.motion.grab = Some(id);
                d.data = current;
                s.motion.forget();
            }
            let delta = if left { d.dx } else { -d.dx };
            let width = if d.cancelled() {
                d.data
            } else {
                d.data + delta
            };
            if left {
                s.active().library.width = width.clamp(276., limit);
            } else {
                s.agent_w = width.clamp(334., limit);
            }
            if d.phase == Phase::Up {
                s.motion.grab = None;
            }
            tx.instant();
        });
    if t > 0.001 {
        rail = rail.child(
            rect(
                4.5,
                (h - length) / 2.,
                3.,
                length,
                1.5,
                if held { LINK } else { MUTED },
            )
            .key(format!("split-grip-{id}"))
            .layer_opacity(t * if held { 1. } else { 0.76 }),
        );
    }
    rail
}
pub fn assistant_limit(w: f32, library: f32) -> f32 {
    if w < 1110. {
        (w * 0.48).clamp(345., 515.)
    } else {
        (w - library - 574.).clamp(334., 620.)
    }
}
pub fn horizontal(s: &Desk, w: f32, plain: bool) -> (f32, f32, bool) {
    let narrow = w < 1110.;
    let inset = if plain {
        library::left(s, w)
    } else {
        work::RAIL
    };
    let page = s.state();
    let open = if narrow { page.drawer } else { page.agent };
    let progress = s.motion.chat.read(open);
    let width = s.agent_w.clamp(334., assistant_limit(w, inset));
    let inner = w - inset - if narrow { 0. } else { (width + 12.) * progress };
    (inner, width, open)
}
pub fn draw(s: &Desk, mut screen: El, w: f32, h: f32, plain: bool, width: f32, open: bool) -> El {
    let narrow = w < 1110.;
    let t = s.motion.chat.read(open);
    let limit = assistant_limit(
        w,
        if plain {
            library::left(s, w)
        } else {
            work::RAIL
        },
    );
    if t > 0. {
        if narrow {
            let dim = hit("dismiss-narrow", "收起对话", w, h, |s| {
                s.active().drawer = false
            })
            .fill(c(SCRIM).alpha(t * 0.52))
            .absolute(0., 0.);
            screen = screen.child(dim);
        }
        let x = (w - (width + 12.) * t).round();
        let mut panel = agent::sidebar(s, width, h - 24.)
            .absolute(x, 12.)
            .layer_opacity((t * 2.3).min(1.));
        if !open {
            panel = panel.inert();
        }
        screen = screen.child(panel);
        if t > 0.98 && open {
            screen = screen.child(divider(s, 1, h - 72., limit, width).absolute(x - 7., 36.));
        }
    }
    if !open || t < 0.15 {
        let view = plain || s.stage() == Stage::Graph;
        let b = hit("agent-on", "与 AI 对话", 123., 36., move |s| {
            s.active().agent = true;
            s.active().drawer = narrow;
        })
        .fill(c(SURF))
        .gradient(Color::TRANSPARENT, c(art::SHIMMER).alpha(0.12))
        .border(1., c(SLOT))
        .radius(18.)
        .hover(c(HOVER))
        .press_scale(0.976)
        .child(icon("assistant", 18., BRAND).absolute(15., 9.))
        .child(txt("与 AI 对话", 13.5, INK, 41., 8.))
        .absolute(
            if view { w - 136. } else { w - 245. },
            if view { h - 48. } else { 13. },
        )
        .layer_opacity((1. - t * 2.2).clamp(0., 1.));
        screen = screen.child(if open { b.inert() } else { b });
    }
    screen
}
