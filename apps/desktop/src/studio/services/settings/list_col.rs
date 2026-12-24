//! Minimal left provider navigation column inside `providers-split-card`.
//! Groups profiles into `预设` / `自定义` (plus any unsaved draft) using clean
//! outline-only active states and Paida semantic tokens.
use super::super::{ApiFormat, Field, Studio, widgets};
use paida_generation::{Capability, Credential, CredentialStatus, Driver, Profile, ProviderKind};
use paida_ui::{
    controls::ButtonExt,
    glyph::icon,
    paint::*,
    provider_logo::{ProviderBrand, logo as brand_logo},
    tokens::*,
};
use rune::{Color, Cursor, El, Tx, col, el, row};

pub(super) fn status_dot_tone(p: &Profile) -> Swatch {
    if !p.enabled {
        return DISABLED;
    }
    if let Some(status) = p.credential.as_ref().map(Credential::status) {
        return match status {
            CredentialStatus::KeychainUnavailable | CredentialStatus::CredentialUnreadable => {
                DANGER
            }
            CredentialStatus::MissingEnv | CredentialStatus::MissingFile => WARNING,
            CredentialStatus::Available => SUCCESS,
            CredentialStatus::None => {
                if p.capabilities.is_empty() {
                    WARNING
                } else {
                    SUCCESS
                }
            }
        };
    }
    if p.capabilities.is_empty() {
        WARNING
    } else {
        SUCCESS
    }
}

pub(super) fn provider_brand(p: &Profile) -> Option<ProviderBrand> {
    ProviderBrand::resolve(p.preset_id.as_deref(), &p.base_url, &p.name).or(match p.driver {
        Driver::Comfyui => Some(ProviderBrand::ComfyUi),
        Driver::Tela => Some(ProviderBrand::Tela),
        _ => None,
    })
}

pub(super) fn provider_visual(p: &Profile, size: f32, fallback_tone: Swatch) -> El {
    if let Some(brand) = provider_brand(p) {
        brand_logo(brand, size)
    } else {
        icon(provider_icon(p), size, fallback_tone)
    }
}

pub(super) fn provider_icon(p: &Profile) -> &'static str {
    if p.effective_kind() == ProviderKind::Text {
        return "bubble";
    }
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

struct NavEntry<'a> {
    profile: &'a Profile,
    display_name: &'a str,
    is_draft: bool,
}

pub(super) fn render(s: &Studio, kind: ProviderKind, w: f32, h: f32) -> El {
    let reg = &s.session.services;
    let active_id = s
        .gen_ui
        .editor
        .as_ref()
        .filter(|e| e.domain == kind)
        .map(|e| e.profile.id.as_str())
        .unwrap_or("");
    let picking = s.gen_ui.picking_template;

    let mut presets: Vec<NavEntry<'_>> = Vec::new();
    let mut custom: Vec<NavEntry<'_>> = Vec::new();

    for p in reg.profiles().iter().filter(|p| p.effective_kind() == kind) {
        let entry = NavEntry {
            profile: p,
            display_name: if p.name.trim().is_empty() {
                "未命名供应商"
            } else {
                p.name.as_str()
            },
            is_draft: false,
        };
        if p.preset_id.is_some() {
            presets.push(entry);
        } else {
            custom.push(entry);
        }
    }

    if let Some(ed) = s.gen_ui.editor.as_ref().filter(|ed| {
        ed.domain == kind
            && !ed.existing
            && !reg.profiles().iter().any(|p| p.id == ed.profile.id)
    }) {
        let raw_name = ed.value(Field::Name);
        let display_name = if !raw_name.is_empty() {
            raw_name
        } else if !ed.profile.name.trim().is_empty() {
            ed.profile.name.as_str()
        } else {
            "新供应商"
        };
        let draft = NavEntry {
            profile: &ed.profile,
            display_name,
            is_draft: true,
        };
        if ed.profile.preset_id.is_some() {
            presets.push(draft);
        } else {
            custom.push(draft);
        }
    }

    let inner_w = (w - 16.).max(80.);
    let mut scroll = col()
        .key("provider-list-scroll")
        .size(w, h)
        .padding(8.)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .gap(12.);

    if presets.is_empty() && custom.is_empty() {
        scroll = scroll.child(
            col()
                .key("provider-list-empty")
                .size(inner_w, 60.)
                .shrink_by(0.)
                .px(8.)
                .pt(8.)
                .gap(4.)
                .child(label("暂无供应商", font::BODY, INK))
                .child(label("点击右上「添加供应商」", font::CAPTION, MUTED)),
        );
    }

    let mut entry_idx = 0usize;
    for (group_label, items) in [("预设", presets), ("自定义", custom)] {
        if items.is_empty() {
            continue;
        }
        let mut group = col()
            .key(format!("provider-group-{group_label}"))
            .w(inner_w)
            .shrink_by(0.)
            .gap(2.)
            .child(
                row()
                    .size(inner_w, 28.)
                    .shrink_by(0.)
                    .px(8.)
                    .items_center()
                    .child(caption(group_label, font::CAPTION, font::MEDIUM, MUTED)),
            );
        for entry in items {
            let service = entry.profile;
            let idx = entry_idx;
            entry_idx += 1;
            let id = service.id.clone();
            let is_draft = entry.is_draft;
            let selected = active_id == id && !picking;
            let display = entry.display_name;
            let key = format!("service-entry-{idx}");
            let fmt_label = ApiFormat::from_profile(service).label();
            let tip = if is_draft {
                format!("{display}（草稿）· {fmt_label}")
            } else if !service.enabled {
                format!("{display}（已停用）· {fmt_label}")
            } else {
                format!("{display} · {fmt_label}")
            };
            let draft_reserve = if is_draft { 96. } else { 64. };
            // Non-draft: px(16) + icon(16) + 3 gaps(24) + dot(8) = 64.
            // Draft: adds 1 gap(8) + "草稿"(24) = 96.
            let name_w = (inner_w - draft_reserve).max(40.);
            let mut item = row()
                .key(key.clone())
                .label(tip.clone())
                .button_role()
                .a11y_selected(selected)
                .size(inner_w, 32.)
                .shrink_by(0.)
                .radius(radius::ELEMENT)
                .px(8.)
                .gap(8.)
                .items_center()
                .cursor(Cursor::Pointer)
                .child(
                    provider_visual(service, 16., if selected { INK } else { LESS }).shrink_by(0.),
                )
                .child(
                    caption(
                        display,
                        font::BODY,
                        font::MEDIUM,
                        if selected { INK } else { SECONDARY },
                    )
                    .size(name_w, 18.)
                    .truncate(),
                )
                .child(el().grow(1.));
            if is_draft {
                item = item.child(
                    label("草稿", font::DETAIL, MUTED)
                        .key("provider-draft-tag")
                        .shrink_by(0.),
                );
            }
            item = item
                .child(
                    widgets::status_dot(8., status_dot_tone(service))
                        .key(format!("service-dot-{idx}")),
                )
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    let already_active =
                        s.gen_ui.editor.as_ref().is_some_and(|e| e.profile.id == id);
                    s.gen_ui.picking_template = false;
                    if let Some(edit) = s.gen_ui.editor.as_mut() {
                        edit.driver_menu = false;
                        edit.overflow_menu = false;
                        edit.deleting = false;
                    }
                    if already_active {
                        tx.instant();
                    } else {
                        s.switch_provider(id.clone(), tx);
                    }
                });
            if selected {
                item = item
                    .fill(c(PANEL))
                    .border(space::HAIR, c(EDGE_STRONG))
                    .hover_border(c(EDGE_STRONG));
            } else {
                item = item
                    .fill(Color::TRANSPARENT)
                    .border(space::HAIR, Color::TRANSPARENT)
                    .hover_border(c(EDGE))
                    .press_fill(c(HOVER_SOFT))
                    .press_border(c(EDGE_STRONG));
            }
            if !service.enabled {
                item = item.layer_opacity(0.6);
            }
            group = group.child(paida_ui::hint::<Studio>(item, &key, &tip));
        }
        scroll = scroll.child(group);
    }

    el().key("providers-nav-col").size(w, h).child(scroll)
}
