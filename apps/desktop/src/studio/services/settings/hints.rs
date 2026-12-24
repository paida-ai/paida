//! Live protocol-aware endpoint hints, credential status badges, onboarding
//! checklist pills, and safe plugin fingerprint indicators.
use super::super::{Studio, discovery};
use paida_feature_settings::{endpoint_protocol_hint, short_sha256};
use paida_generation::{CredentialStatus, Driver, chat::ChatProtocol};
use paida_ui::{glyph::icon, paint::*, tokens::*};
use rune::{El, col, el, row};

pub(super) fn endpoint_banner(
    driver: Driver,
    raw_url: &str,
    protocol: Option<ChatProtocol>,
    w: f32,
) -> Option<El> {
    let message = endpoint_protocol_hint(discovery::to_driver_choice(driver), raw_url, protocol)?;
    let is_info = message.starts_with("已包含 /v1")
        || message.starts_with("Messages 协议")
        || message.starts_with("插件将在")
        || message.starts_with("将保留自定义");
    let (fg, bg, ic) = if is_info {
        (LESS, CARD, "compass")
    } else {
        (WARNING, WARNING_BG, "warning")
    };
    Some(
        row()
            .size(w, 24.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .fill(c(bg))
            .px(8.)
            .gap(6.)
            .items_center()
            .child(icon(ic, 13., fg))
            .child(
                label(message, font::DETAIL, fg)
                    .truncate()
                    .size((w - 36.).max(40.), 16.),
            ),
    )
}

pub(super) fn credential_badge(status: CredentialStatus) -> El {
    let (fg, bg) = match status {
        CredentialStatus::Available => (SUCCESS, SUCCESS_BG),
        CredentialStatus::None => (LESS, CARD),
        CredentialStatus::KeychainUnavailable | CredentialStatus::CredentialUnreadable => {
            (DANGER, DANGER_BG)
        }
        CredentialStatus::MissingEnv | CredentialStatus::MissingFile => (WARNING, WARNING_BG),
    };
    let text = status.label();
    let chars = text.chars().fold(0.0_f32, |acc, ch| {
        acc + if ch.is_ascii() { 6.2 } else { 10.6 }
    });
    let w = (chars + 14.).min(260.);
    el_badge(text, w, fg, bg)
}

pub(super) fn fingerprint_badge(key: &str, sha256: &str) -> El {
    let text = format!("SHA-256 {}", short_sha256(sha256));
    let chars = text.chars().fold(0.0_f32, |acc, ch| {
        acc + if ch.is_ascii() { 6.2 } else { 10.6 }
    });
    let tip = format!("完整 SHA-256：{sha256}");
    let badge = el_badge(&text, (chars + 16.).min(260.), LESS, CARD)
        .key(key.to_owned())
        .label(tip.clone());
    paida_ui::hint::<Studio>(badge, key, &tip)
}

pub(super) fn read_only_banner(w: f32) -> El {
    row()
        .key("cfg-managed-banner")
        .w(w)
        .h(30.)
        .shrink_by(0.)
        .radius(radius::SMALL)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE_SOFT))
        .px(10.)
        .gap(7.)
        .items_center()
        .child(icon("lock", 13., MUTED))
        .child(
            label(
                "由部署配置文件管理（只读），修改后请重启拍嗒。",
                font::CAPTION,
                LESS,
            )
            .size((w - 40.).max(40.), 16.)
            .truncate(),
        )
}

pub(super) fn issue_banner(message: &str, w: f32) -> El {
    row()
        .key("cfg-issue-banner")
        .w(w)
        .h(30.)
        .shrink_by(0.)
        .radius(radius::SMALL)
        .fill(c(WARNING_BG))
        .border(space::HAIR, c(EDGE_SOFT))
        .px(10.)
        .gap(7.)
        .items_center()
        .child(icon("warning", 13., WARNING))
        .child(
            label(message, font::CAPTION, WARNING)
                .size((w - 40.).max(40.), 16.)
                .truncate(),
        )
}

pub(super) fn read_only_badge(key: &'static str) -> El {
    let badge = row()
        .key(key)
        .label("部署配置只读")
        .h(22.)
        .shrink_by(0.)
        .px(8.)
        .gap(4.)
        .items_center()
        .radius(radius::CHIP)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE_SOFT))
        .child(icon("lock", 11., MUTED))
        .child(caption("只读", font::DETAIL, font::MEDIUM, LESS));
    paida_ui::hint::<Studio>(badge, key, "由部署配置文件管理，请在文件中修改后重启拍嗒")
}

pub(super) fn readonly_field_box(
    key: String,
    caption_text: &str,
    value_text: &str,
    placeholder: &str,
    w: f32,
    input_h: f32,
    tip: &str,
) -> El {
    let shown = if value_text.trim().is_empty() {
        placeholder
    } else {
        value_text
    };
    let tone = if value_text.trim().is_empty() {
        DISABLED
    } else {
        MUTED
    };
    let box_el = row()
        .key(key.clone())
        .label(format!("{caption_text}（只读）：{shown}"))
        .disabled(true)
        .size(w, input_h)
        .shrink_by(0.)
        .px(11.)
        .gap(6.)
        .items_center()
        .fill(c(INPUT))
        .border(space::HAIR, c(EDGE_SOFT))
        .radius(radius::ELEMENT)
        .child(
            label(shown, font::BODY, tone)
                .size((w - 40.).max(40.), 18.)
                .truncate(),
        )
        .child(el().grow(1.))
        .child(icon("lock", 12., DISABLED));
    let full_tip = if value_text.trim().is_empty() {
        tip.to_owned()
    } else {
        format!("{value_text} · {tip}")
    };
    col()
        .w(w)
        .shrink_by(0.)
        .gap(5.)
        .child(label(caption_text, font::CAPTION, MUTED).h(16.))
        .child(paida_ui::hint::<Studio>(box_el, &key, &full_tip))
}

fn el_badge(text: &str, w: f32, fg: Swatch, bg: Swatch) -> El {
    el().size(w, 20.)
        .shrink_by(0.)
        .radius(radius::CHIP)
        .fill(c(bg))
        .center()
        .child(caption(text, font::DETAIL, font::MEDIUM, fg).truncate())
}

pub(super) fn probe_banner(message: &str, hint: Option<&str>, w: f32) -> Option<El> {
    if message.is_empty() && hint.is_none() {
        return None;
    }
    let ok = message.starts_with("已连接")
        || message.starts_with("已发现")
        || message.starts_with("插件目录返回");
    let (fg, bg) = if ok {
        (SUCCESS, SUCCESS_BG)
    } else {
        (WARNING, WARNING_BG)
    };
    let display = if let Some(h) = hint {
        h.to_owned()
    } else {
        message.to_owned()
    };
    Some(
        row()
            .size(w, 28.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .fill(c(bg))
            .px(10.)
            .gap(6.)
            .items_center()
            .child(icon(if ok { "done" } else { "warning" }, 14., fg))
            .child(
                label(display, font::CAPTION, fg)
                    .truncate()
                    .size((w - 40.).max(40.), 18.),
            ),
    )
}
