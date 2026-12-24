//! Bottom toast notification queue and renderer for Model Settings.
//! Uses Paida semantic tokens and self-drawn icons exclusively.
use super::super::{SettingsAction, Studio};
use paida_ui::{appearance::Elevation, controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, Tx, col, el, row};
use std::time::{Duration, Instant};

const SUCCESS_TTL: Duration = Duration::from_millis(3500);
const ERROR_TTL: Duration = Duration::from_millis(8000);
const MAX_TOASTS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio::services) enum ToastKind {
    Pending,
    Success,
    ConnectivitySuccess,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::studio::services) enum ToastRetry {
    Save,
    TestProvider,
    TestModel(String),
    Catalog,
}

#[derive(Clone, Debug)]
pub(in crate::studio::services) struct SettingsToast {
    pub id: u64,
    pub kind: ToastKind,
    pub message: String,
    pub retry: Option<ToastRetry>,
    pub expires_at: Option<Instant>,
}

#[derive(Default)]
pub(in crate::studio::services) struct ToastQueue {
    items: Vec<SettingsToast>,
    next_id: u64,
}

impl ToastQueue {
    pub fn items(&self) -> &[SettingsToast] {
        &self.items
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn push(
        &mut self,
        kind: ToastKind,
        message: impl Into<String>,
        retry: Option<ToastRetry>,
        now: Instant,
    ) -> u64 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let id = self.next_id;
        let expires_at = match kind {
            ToastKind::Pending => None,
            ToastKind::Success | ToastKind::ConnectivitySuccess => Some(now + SUCCESS_TTL),
            ToastKind::Error => Some(now + ERROR_TTL),
        };
        if self.items.len() >= MAX_TOASTS {
            if let Some(pos) = self
                .items
                .iter()
                .position(|t| !matches!(t.kind, ToastKind::Pending))
            {
                self.items.remove(pos);
            } else {
                self.items.remove(0);
            }
        }
        self.items.push(SettingsToast {
            id,
            kind,
            message: message.into(),
            retry,
            expires_at,
        });
        id
    }

    pub fn push_now(
        &mut self,
        kind: ToastKind,
        message: impl Into<String>,
        retry: Option<ToastRetry>,
    ) -> u64 {
        self.push(kind, message, retry, Instant::now())
    }

    pub fn clear_pending(&mut self) {
        self.items.retain(|t| !matches!(t.kind, ToastKind::Pending));
    }

    pub fn dismiss(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|t| t.id != id);
        self.items.len() != before
    }

    /// Removes expired toasts and returns the shortest wait until the next
    /// timed toast expires, or `None` when no timed toasts remain.
    pub fn prune_expired(&mut self, now: Instant) -> Option<Duration> {
        self.items
            .retain(|t| t.expires_at.is_none_or(|exp| exp > now));
        self.items
            .iter()
            .filter_map(|t| t.expires_at.map(|exp| exp.saturating_duration_since(now)))
            .min()
    }
}

impl Studio {
    pub(super) fn retry_toast(&mut self, toast_id: u64, retry: ToastRetry, tx: &mut Tx) {
        self.gen_ui.toasts.dismiss(toast_id);
        match retry {
            ToastRetry::Save => {
                self.maybe_autosave(tx);
            }
            ToastRetry::TestProvider => {
                self.apply_connection(SettingsAction::Test, tx);
            }
            ToastRetry::TestModel(model_id) => {
                self.test_model(&model_id, tx);
            }
            ToastRetry::Catalog => {
                self.apply_connection(SettingsAction::Catalog, tx);
            }
        }
    }
}

pub(super) fn render_toasts(toasts: &[SettingsToast], w: f32) -> Option<El> {
    if toasts.is_empty() {
        return None;
    }
    let width = w.max(200.);
    let mut stack = col().key("cfg-toasts").w(width).gap(8.);
    for t in toasts {
        let (fill, border, ic_name, ic_tone, fg) = match t.kind {
            ToastKind::Pending => (MENU, OUTLINE, "refresh", LESS, INK),
            ToastKind::Success => (MENU, OUTLINE, "done", SUCCESS, INK),
            ToastKind::ConnectivitySuccess => (SUCCESS_BG, SUCCESS, "done", SUCCESS, SUCCESS),
            ToastKind::Error => (DANGER_BG, DANGER, "warning", DANGER, DANGER),
        };
        let tid = t.id;
        let retry = t
            .retry
            .as_ref()
            .filter(|_| matches!(t.kind, ToastKind::Error))
            .cloned();
        let retry_reserve = if retry.is_some() { 54. } else { 0. };
        let text_w = (width - 24. - 16. - 8. - 24. - 8. - retry_reserve).max(60.);

        let mut item = row()
            .key(format!("cfg-toast-{tid}"))
            .w(width)
            .min_h(44.)
            .shrink_by(0.)
            .radius(radius::MENU)
            .px(12.)
            .pt(10.)
            .pb(10.)
            .gap(8.)
            .items_center()
            .fill(c(fill))
            .border(space::HAIR, c(border))
            .elevation(POPOVER_SHADOW)
            .child(icon(ic_name, 15., ic_tone))
            .child(
                label(t.message.clone(), font::CAPTION, fg)
                    .w(text_w)
                    .wrap(),
            )
            .child(el().grow(1.));

        if let Some(retry_op) = retry {
            let rkey = format!("cfg-toast-retry-{tid}");
            item = item.child(
                el().key(rkey)
                    .label("重试")
                    .button_role()
                    .size(46., 24.)
                    .shrink_by(0.)
                    .radius(radius::SMALL)
                    .hover(c(ROW.hover))
                    .press(c(ROW.pressed))
                    .cursor(Cursor::Pointer)
                    .center()
                    .child(caption("重试", font::DETAIL, font::MEDIUM, fg))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.retry_toast(tid, retry_op.clone(), tx);
                        tx.instant();
                    }),
            );
        }

        let close_key = format!("cfg-toast-close-{tid}");
        let close_btn = el()
            .key(close_key.clone())
            .label("关闭提示")
            .button_role()
            .size(24., 24.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(icon("close", 12., LESS))
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                s.gen_ui.toasts.dismiss(tid);
                tx.instant();
            });
        item = item.child(paida_ui::hint::<Studio>(close_btn, &close_key, "关闭提示"));
        stack = stack.child(item);
    }
    Some(stack)
}
