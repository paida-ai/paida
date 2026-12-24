//! Inner left provider list column (transparent on `BG`, NO outer border box).
//! Grouped into `内置预设` / `自定义供应商` with elevated neutral active pill.
use super::super::{Studio, widgets};
use paida_generation::{Capability, Credential, CredentialStatus, Driver, Profile};
use paida_ui::{appearance::Elevation, controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, TextStyle, Tx, col, el, row, text_input};

fn matches_query(p: &Profile, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let q = query.to_ascii_lowercase();
    p.name.to_ascii_lowercase().contains(&q)
        || p.id.to_ascii_lowercase().contains(&q)
        || p.model.to_ascii_lowercase().contains(&q)
        || p.driver.label().to_ascii_lowercase().contains(&q)
        || p.preset_id
            .as_deref()
            .is_some_and(|pid| pid.to_ascii_lowercase().contains(&q))
        || p.models.iter().any(|m| {
            m.id.to_ascii_lowercase().contains(&q) || m.label.to_ascii_lowercase().contains(&q)
        })
}

pub(super) fn status_dot_tone(p: &Profile) -> Swatch {
    if let Some(status) = p.credential.as_ref().map(Credential::status) {
        return match status {
            CredentialStatus::KeychainUnavailable | CredentialStatus::CredentialUnreadable => {
                DANGER
            }
            CredentialStatus::MissingEnv | CredentialStatus::MissingFile => WARNING,
            CredentialStatus::Available if p.enabled => SUCCESS,
            CredentialStatus::Available | CredentialStatus::None => WARNING,
        };
    }
    if !p.enabled || p.capabilities.is_empty() {
        WARNING
    } else {
        SUCCESS
    }
}

pub(super) fn provider_icon(p: &Profile) -> &'static str {
    match p.driver {
        Driver::Comfyui => "cubes",
        Driver::Plugin => "toolkit",
        Driver::Openai | Driver::Tela | Driver::Custom => {
            if !p.capabilities.is_empty() && p.capabilities.iter().all(|c| *c == Capability::Chat) {
                "bubble"
            } else if !p.capabilities.is_empty() && p.capabilities.iter().all(|c| c.audio()) {
                "audio"
            } else if !p.capabilities.is_empty() && p.capabilities.iter().all(|c| c.video()) {
                "video"
            } else if !p.capabilities.is_empty()
                && p.capabilities.iter().all(|c| c.picture() && !c.video())
            {
                "image"
            } else {
                "model"
            }
        }
    }
}

pub(super) fn render(s: &Studio, w: f32, h: f32) -> El {
    let reg = &s.session.services;
    let active_id = s
        .gen_ui
        .editor
        .as_ref()
        .map(|e| e.profile.id.as_str())
        .unwrap_or("");
    let query = s.gen_ui.provider_search.text.trim();

    let presets: Vec<&Profile> = reg
        .profiles()
        .iter()
        .filter(|p| p.preset_id.is_some() && matches_query(p, query))
        .collect();
    let custom: Vec<&Profile> = reg
        .profiles()
        .iter()
        .filter(|p| p.preset_id.is_none() && matches_query(p, query))
        .collect();

    let search = row()
        .size(w, 32.)
        .absolute(0., 0.)
        .px(10.)
        .gap(6.)
        .items_center()
        .radius(radius::ELEMENT)
        .fill(c(INPUT))
        .border(
            space::HAIR,
            c(if s.gen_ui.provider_search.focused {
                FIELD.focus
            } else {
                EDGE_SOFT
            }),
        )
        .child(icon("search", 13., MUTED))
        .child(
            text_input(
                &s.gen_ui.provider_search,
                TextStyle::new(font::CAPTION, font::NORMAL),
            )
            .key("provider-search")
            .label("筛选供应商")
            .on_edit(|s: &mut Studio| &mut s.gen_ui.provider_search)
            .single_line()
            .color(c(INK))
            .placeholder("筛选供应商…", c(PLACEHOLDER))
            .caret(c(BLUE), c(SELECTION))
            .size((w - 38.).max(40.), 14.5),
        );

    let list_top = 42.;
    let scroll_h = (h - list_top).max(60.);
    let mut scroll = col()
        .key("provider-list-scroll")
        .size(w, scroll_h)
        .absolute(0., list_top)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .gap(2.);

    if presets.is_empty() && custom.is_empty() {
        let empty_title = if reg.profiles().is_empty() {
            "暂无供应商"
        } else {
            "无匹配供应商"
        };
        let empty_note = if reg.profiles().is_empty() {
            "点击右上「+ 添加供应商」"
        } else {
            "离线编辑不受影响"
        };
        scroll = scroll.child(
            col()
                .size(w, 60.)
                .shrink_by(0.)
                .px(8.)
                .pt(12.)
                .gap(4.)
                .child(label(empty_title, font::BODY, INK))
                .child(label(empty_note, font::CAPTION, MUTED)),
        );
    }

    let mut entry_idx = 0usize;
    for (group_label, items) in [("内置预设", presets), ("自定义供应商", custom)] {
        if items.is_empty() {
            continue;
        }
        let header_pad = if entry_idx == 0 { 4. } else { 12. };
        scroll = scroll.child(
            el().size(w, header_pad + 18.)
                .shrink_by(0.)
                .child(label(group_label, font::DETAIL, MUTED).absolute(8., header_pad)),
        );
        for service in items {
            let idx = entry_idx;
            entry_idx += 1;
            let id = service.id.clone();
            let selected = active_id == id;
            let display = if service.name.trim().is_empty() {
                "未命名供应商"
            } else {
                service.name.as_str()
            };
            let key = format!("service-entry-{idx}");
            let tip = format!("{display} · {}", service.driver.label());
            let mut item = row()
                .key(key.clone())
                .label(tip.clone())
                .button_role()
                .a11y_selected(selected)
                .size(w, 38.)
                .shrink_by(0.)
                .radius(radius::ELEMENT)
                .px(10.)
                .gap(8.)
                .items_center()
                .cursor(Cursor::Pointer)
                .hover(c(if selected { PANEL } else { HOVER_SOFT }))
                .press(c(ROW.pressed))
                .child(icon(
                    provider_icon(service),
                    15.,
                    if selected { INK } else { SECONDARY },
                ))
                .child(
                    caption(
                        display,
                        font::BODY,
                        if selected { font::MEDIUM } else { font::NORMAL },
                        if selected { INK } else { SECONDARY },
                    )
                    .size((w - 60.).max(40.), 18.)
                    .truncate(),
                )
                .child(el().grow(1.))
                .child(widgets::status_dot(7., status_dot_tone(service)))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.edit_service(id.clone());
                    tx.instant();
                });
            if selected {
                item = item
                    .fill(c(PANEL))
                    .border(space::HAIR, c(EDGE_SOFT))
                    .elevation(BUTTON_SHADOW);
            }
            scroll = scroll.child(paida_ui::hint::<Studio>(item, &key, &tip));
        }
    }

    el().size(w, h).child(search).child(scroll)
}
