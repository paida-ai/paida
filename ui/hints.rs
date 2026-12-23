//! Hints use the previous rendered target rect. No stored global coordinates
//! get stale when the user resizes a panel, moves a tab or changes window scale.
use crate::{Window, appearance::Elevation, motion::Slide, paint::*, tokens::*};
use rune::{Cx, El, Tx};
use std::time::Duration;

#[derive(Default)]
pub struct Hints {
    current: Option<Hint>,
    alpha: Slide,
    show_at: Option<f64>,
}
struct Hint {
    key: String,
    name: String,
    leaving: bool,
}

impl Hints {
    pub fn clear(&mut self) {
        self.current = None;
        self.show_at = None;
        self.alpha.snap(0.);
    }

    /// Share the normal tooltip delay with controls that own their hover
    /// handler, such as a truncated title that also reveals a close button.
    pub fn enter(&mut self, key: &str, name: &str, over: bool) {
        if over {
            let immediate = self.alpha.at() > 0.15;
            self.current = Some(Hint {
                key: key.to_owned(),
                name: name.to_owned(),
                leaving: false,
            });
            // Base the delay on the first poll after entry. The window may
            // have been completely idle for hours before this pointer event.
            self.show_at = None;
            if !immediate {
                self.alpha.snap(0.);
            }
        } else if let Some(hint) = &mut self.current
            && hint.key == key
        {
            hint.leaving = true;
        }
    }

    /// Call from the window poll. A settled hint never asks for another frame.
    pub fn poll(&mut self, clock: f64, reduce: bool, tx: &mut Tx) -> bool {
        let Some(hint) = self.current.as_ref() else {
            return false;
        };
        if !hint.leaving {
            let delay = if self.alpha.at() > 0.15 {
                duration::QUICK_HINT
            } else {
                duration::WAIT
            };
            let show = self.show_at.get_or_insert(clock + delay);
            if *show > clock {
                tx.wake_after(Duration::from_secs_f64(*show - clock));
                return false;
            }
        }
        let changed = self
            .alpha
            .step(clock, !hint.leaving, duration::TOOLTIP, reduce);
        if hint.leaving && self.alpha.at() == 0. {
            self.clear();
        }
        if changed {
            tx.wake_after(duration::FRAME);
            tx.instant();
        }
        changed
    }

    pub fn layer<S: 'static>(&self, cx: &mut Cx<S>, page: El) -> El {
        let Some(t) = &self.current else { return page };
        let a = self.alpha.at();
        let (w, h) = cx.window_size();
        if a <= 0. || w < 80. || h < 48. {
            return page;
        }
        let Some([x, y, tw, th]) = cx.layout(&t.key) else {
            return page;
        };
        let width = (t
            .name
            .chars()
            .map(|ch| if ch.is_ascii() { 6.7 } else { 12.3 })
            .sum::<f32>()
            + 31.)
            .clamp(51., w - space::XL);
        let top = if y > metrics::TITLE_BAR + 52. {
            y - 44. + (1. - a) * 3.
        } else {
            y + th + space::XS - (1. - a) * 3.
        };
        let left = (x + tw * 0.5 - width * 0.5).clamp(space::XS, w - width - space::XS);
        let tip = rect(
            left,
            top.clamp(space::XXS, h - metrics::COMMAND),
            width,
            metrics::ROW,
            radius::ELEMENT,
            HINT_BG,
        )
        .key("action-hint")
        .role("tooltip")
        .label(t.name.clone())
        .center()
        .elevation(HINT_SHADOW)
        .child(
            caption(&t.name, font::CAPTION, font::NORMAL, HINT_LABEL)
                .single_line()
                .max_w(width - space::MD)
                .truncate(),
        )
        .layer_opacity(a);
        page.child(tip)
    }
}

pub fn hint<S: Window>(control: El, key: &str, label: &str) -> El {
    let name = label.to_owned();
    let key = key.to_owned();
    control.on_hover_change(move |s: &mut S, over, tx| {
        s.hints().enter(&key, &name, over);
        tx.wake_after(Duration::ZERO);
        tx.instant();
    })
}

pub fn palette([x, y, tw, th]: [f32; 4], reveal: f32) -> El {
    let tint = GLASS_TINT;
    box_at(x + tw - 5., y - 15., 155., th + 30.)
        .key("palette-hints")
        .child(
            box_at(0., 0., 118., th + 30.)
                .backdrop_blur(11. * reveal)
                .radius(21.),
        )
        .linear_gradient(
            std::f32::consts::FRAC_PI_2,
            [
                (0., c(tint).alpha(0.96)),
                (0.41, c(tint).alpha(0.85)),
                (0.68, c(tint).alpha(0.68)),
                (1., c(tint).alpha(0.)),
            ],
        )
        .layer_opacity(reveal)
}
