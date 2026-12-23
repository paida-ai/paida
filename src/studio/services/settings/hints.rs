//! Live endpoint validation hints and credential status banners.
use paida_generation::{CredentialStatus, Driver, endpoint_hint};
use paida_ui::{glyph::icon, paint::*, tokens::*};
use rune::{El, row};

pub(super) fn endpoint_banner(driver: Driver, raw_url: &str, w: f32) -> Option<El> {
    let message = endpoint_hint(driver, raw_url)?;
    Some(
        row()
            .size(w, 24.)
            .radius(radius::SMALL)
            .fill(c(WARNING_BG))
            .px(8.)
            .gap(6.)
            .items_center()
            .child(icon("warning", 13., WARNING))
            .child(label(message, font::DETAIL, WARNING).truncate().size(w - 36., 16.)),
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

fn el_badge(text: &str, w: f32, fg: Swatch, bg: Swatch) -> El {
    rune::el()
        .size(w, 20.)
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
    let ok = message.starts_with("已连接");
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
            .child(label(display, font::CAPTION, fg).truncate().size(w - 40., 18.)),
    )
}
