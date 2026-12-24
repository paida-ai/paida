//! Merged split-card Model Settings shell matching ADR 0008 and Paida Day/Night tokens.
//! Reused by both the full-window Settings switch (`shell/preferences.rs`)
//! and the standalone fallback (`settings_view`, used by `Studio::demo()` / review return).
pub(super) mod autosave;
mod catalog_dialog;
mod editor_advanced;
mod editor_basic;
mod editor_models;
mod editor_protocol;
pub(super) mod fingerprint;
mod header;
mod hints;
mod list_col;
mod model_dialog;
mod model_dialog_media;
mod presets;
pub(super) mod state;
pub(super) mod toast;

use super::{SettingsAction, Studio, widgets};
use paida_generation::{Driver, ProviderKind};
use paida_ui::{controls, controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, Tx, col, el, row};

impl Studio {
    /// Close active provider settings modals, pickers, menus, or inline editors before leaving Settings.
    pub(in crate::studio) fn close_settings_transient(&mut self) -> bool {
        if self.gen_ui.picking_template {
            self.gen_ui.picking_template = false;
            return true;
        }
        if let Some(edit) = self.gen_ui.editor.as_mut() {
            return edit.close_transient();
        }
        false
    }
}

fn compact_refresh_btn(tip: &str) -> El {
    let btn = controls::action::<Studio>("cfg-test", tip, 28., 28., |s, tx| {
        s.apply_connection(SettingsAction::Test, tx);
    })
    .radius(radius::ELEMENT)
    .fill(c(PANEL))
    .border(space::HAIR, c(EDGE))
    .hover_fill(c(ROW.hover))
    .press_fill(c(ROW.pressed))
    .center()
    .child(icon("refresh", 14., LESS));
    paida_ui::hint::<Studio>(btn, "cfg-test", tip)
}

fn add_provider_btn() -> El {
    row()
        .key("cfg-preset-open")
        .label("添加供应商")
        .button_role()
        .size(110., 28.)
        .shrink_by(0.)
        .gap(5.)
        .center()
        .radius(radius::ELEMENT)
        .fill(c(ACTION.normal))
        .hover(c(ACTION.hover))
        .press(c(ACTION.pressed))
        .cursor(Cursor::Pointer)
        .child(icon("add", 13., ON_PRIMARY))
        .child(caption("添加供应商", font::CAPTION, font::MEDIUM, ON_PRIMARY))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            let next = !s.gen_ui.picking_template;
            if let Some(edit) = s.gen_ui.editor.as_mut() {
                edit.driver_menu = false;
                edit.overflow_menu = false;
                edit.deleting = false;
                if next {
                    edit.cancel_rename();
                }
            }
            if next {
                let _ = s.maybe_autosave(tx);
            }
            s.gen_ui.picking_template = next;
            tx.instant();
        })
}

fn editor_card(s: &Studio, w: f32, h: f32, managed: bool, compact: bool) -> (El, f32, f32, f32) {
    let f = s.gen_ui.editor.as_ref().unwrap();
    let reg = &s.session.services;
    let pad = if compact { 16. } else { 24. };
    let input_h = 32.;
    let inner = (w - pad * 2.).max(180.);
    let body_top = pad + 32. + if compact { 10. } else { 18. };
    let scroll_h = (h - body_top).max(120.);
    let scroll_gap = if compact { 10. } else { 18. };
    let modal_open = f.catalog_modal.is_some() || f.model_modal.is_some();

    let mut content = col()
        .key("cfg-card-scroll")
        .size(inner, scroll_h)
        .absolute(pad, body_top)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .gap(scroll_gap);

    if let Some(issue) = reg.issue.as_deref() {
        content = content.child(hints::issue_banner(issue, inner));
    } else if managed {
        content = content.child(hints::read_only_banner(inner));
    }

    let prioritize_plugin_preview =
        f.profile.driver == Driver::Plugin && f.settings_state.staged_plugin.is_some();
    let driver_required = editor_protocol::render_driver_required(f, inner, managed);
    let mut top_protocol_h = 0.;

    if prioritize_plugin_preview && let Some(proto_card) = driver_required {
        top_protocol_h = editor_protocol::driver_required_height_estimate(f, managed) + scroll_gap;
        content = content.child(
            el().key("cfg-slot-protocol")
                .w(inner)
                .shrink_by(0.)
                .child(proto_card),
        );
        let basic = editor_basic::render(f, inner, input_h, compact, managed);
        content = content.child(
            el().key("cfg-slot-basic")
                .w(inner)
                .shrink_by(0.)
                .child(basic),
        );
    } else {
        let basic = editor_basic::render(f, inner, input_h, compact, managed);
        content = content.child(
            el().key("cfg-slot-basic")
                .w(inner)
                .shrink_by(0.)
                .child(basic),
        );
        if let Some(proto_card) = driver_required {
            content = content.child(
                el().key("cfg-slot-protocol")
                    .w(inner)
                    .shrink_by(0.)
                    .child(proto_card),
            );
        }
    }

    let models = editor_models::render(f, inner, managed, reg.issue.is_some());
    content = content
        .child(
            el().key("cfg-slot-models")
                .w(inner)
                .shrink_by(0.)
                .child(models),
        )
        .child(editor_advanced::render_advanced_collapse(
            f,
            inner,
            managed,
            reg.issue.as_deref(),
        ))
        .child(el().size(inner, 88.).shrink_by(0.));

    let card = el()
        .key("provider-editor-card")
        .size(w, h)
        .fill(c(PANEL))
        .child(header::editor_header(f, inner, managed).absolute(pad, pad))
        .child(if modal_open {
            content.inert()
        } else {
            content
        });

    let driver_y_in_card = body_top
        + if managed { 30. + scroll_gap } else { 0. }
        + top_protocol_h
        + editor_basic::driver_dropdown_y_offset(f, inner, input_h, compact, managed);
    (card, pad, driver_y_in_card, pad + 36.)
}

struct SplitAnchors {
    detail_x: f32,
    detail_y: f32,
    detail_w: f32,
    detail_h: f32,
    driver_ax: f32,
    driver_ay: f32,
    driver_w: f32,
    more_right: f32,
    more_ay: f32,
}

fn split_card(
    s: &Studio,
    kind: ProviderKind,
    card_x: f32,
    card_y: f32,
    cw: f32,
    body_h: f32,
    managed: bool,
    compact: bool,
) -> (El, SplitAnchors) {
    let nav_w = if cw < 620. { 176. } else { 224. };
    let inner_h = (body_h - 2.).max(180.);
    let detail_w = (cw - nav_w - 3.).max(260.);
    let detail_x = card_x + 2. + nav_w;
    let detail_y = card_y + 1.;
    let pad = if compact { 16. } else { 24. };

    let mut card = el()
        .key("providers-split-card")
        .size(cw, body_h)
        .radius(radius::MENU)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE_SOFT))
        .clip_rounded(radius::MENU)
        .child(list_col::render(s, kind, nav_w, inner_h).absolute(1., 1.))
        .child(
            el().key("providers-split-divider")
                .size(space::HAIR, inner_h)
                .fill(c(HAIRLINE))
                .absolute(1. + nav_w, 1.),
        );

    let (driver_ax, driver_ay, driver_w, more_right, more_ay) = if s.gen_ui.picking_template {
        card = card.child(
            presets::inline_picker(kind, detail_w, inner_h, pad, compact).absolute(2. + nav_w, 1.),
        );
        (
            detail_x + pad,
            detail_y + 160.,
            detail_w - pad * 2.,
            detail_x + detail_w - pad,
            detail_y + pad + 36.,
        )
    } else if s.gen_ui.editor.is_some() {
        let (detail, dpad, driver_y, more_y) =
            editor_card(s, detail_w, inner_h, managed, compact);
        card = card.child(detail.absolute(2. + nav_w, 1.));
        (
            detail_x + dpad,
            detail_y + driver_y,
            detail_w - dpad * 2.,
            detail_x + detail_w - dpad,
            detail_y + more_y,
        )
    } else {
        (
            detail_x + pad,
            detail_y + 160.,
            detail_w - pad * 2.,
            detail_x + detail_w - pad,
            detail_y + pad + 36.,
        )
    };

    (
        card,
        SplitAnchors {
            detail_x,
            detail_y,
            detail_w,
            detail_h: inner_h,
            driver_ax,
            driver_ay,
            driver_w,
            more_right,
            more_ay,
        },
    )
}

/// Full-window modal overlay for Catalog Selection or Add/Edit Model dialogs.
/// Mounted at the top level of `settings-view` and standalone `settings_view`
/// so the scrim covers the entire window (including the left settings sidebar).
pub(in crate::studio) fn settings_modal_overlay(s: &Studio, w: f32, h: f32) -> Option<El> {
    if !s.gen_ui.settings() && !s.shell.settings_section.is_providers() {
        return None;
    }
    if s.gen_ui.picking_template {
        return None;
    }
    let reg = &s.session.services;
    let managed = reg.managed || reg.issue.is_some();
    let f = s.gen_ui.editor.as_ref()?;
    if f.catalog_modal.is_some() {
        Some(catalog_dialog::render(f, w, h))
    } else if f.model_modal.is_some() {
        Some(model_dialog::render(f, w, h, managed))
    } else {
        None
    }
}

fn render_overlays(
    s: &Studio,
    w: f32,
    h: f32,
    managed: bool,
    layout: &SplitAnchors,
) -> Option<El> {
    if s.gen_ui.picking_template {
        return None;
    }
    let mut layer = el().size(w, h).absolute(0., 0.);
    let mut any = false;
    if let Some(f) = s.gen_ui.editor.as_ref() {
        if f.catalog_modal.is_some() || f.model_modal.is_some() {
            return None;
        }
        if f.driver_menu {
            layer = layer.child(editor_basic::driver_menu_overlay(
                f,
                w,
                h,
                layout.driver_ax,
                layout.driver_ay,
                layout.driver_w,
            ));
            any = true;
        }
        if f.overflow_menu {
            layer = layer.child(header::overflow_menu_overlay(
                f,
                managed,
                w,
                h,
                layout.more_right,
                layout.more_ay,
            ));
            any = true;
        }
    }
    any.then_some(layer)
}

fn mount_toasts(page: El, s: &Studio, layout: &SplitAnchors) -> El {
    let modal_open = !s.gen_ui.picking_template
        && s.gen_ui
            .editor
            .as_ref()
            .is_some_and(|e| e.catalog_modal.is_some() || e.model_modal.is_some());
    if modal_open {
        return page;
    }
    let toast_w = (layout.detail_w - 32.).clamp(200., 420.);
    if let Some(stack) = toast::render_toasts(s.gen_ui.toasts.items(), toast_w) {
        let th = s.gen_ui.toasts.items().len() as f32 * 52.;
        let tx = layout.detail_x + layout.detail_w - toast_w - 16.;
        let ty = (layout.detail_y + layout.detail_h - th - 12.).max(layout.detail_y);
        page.child(stack.absolute(tx, ty))
    } else {
        page
    }
}

/// Embedded right main area for full-window `shell/preferences.rs` Settings view.
pub(in crate::studio) fn providers_pane(s: &Studio, kind: ProviderKind, w: f32, h: f32) -> El {
    let reg = &s.session.services;
    let managed = reg.managed || reg.issue.is_some();
    let top_y = if cfg!(target_os = "macos") { 50. } else { 22. };
    let side_pad = if w < 720. { 20. } else { 36. };
    let cw = (w - side_pad * 2.)
        .clamp(480., 896.)
        .min((w - 24.).max(320.));
    let cx = (w - cw) * 0.5;
    let subtitle_y = top_y + 38.;
    let body_y = subtitle_y + 28. + 16.;
    let bottom_pad = if h < 620. { 14. } else { 20. };
    let body_h = (h - body_y - bottom_pad).max(260.);
    let compact = h < 620.;

    let title_text = match kind {
        ProviderKind::Text => "文本模型",
        ProviderKind::Media => "媒体模型",
    };
    let subtitle_text = if managed {
        "由部署配置文件管理（只读），修改后请重启拍嗒。"
    } else {
        match kind {
            ProviderKind::Text => "管理导演助手使用的外部对话模型供应商。",
            ProviderKind::Media => "管理图像、视频、独立音频生成服务、本地工作流与受限 JS 插件。",
        }
    };

    let mut heading_row = row()
        .items_center()
        .gap(10.)
        .child(caption(title_text, font::PAGE, font::BOLD, INK));
    if managed {
        heading_row = heading_row.child(hints::read_only_badge("cfg-page-readonly"));
    }

    let mut actions = row().items_center().gap(8.).child(compact_refresh_btn(
        "测试连接（只读检查，不发起生成）",
    ));
    if !managed {
        actions = actions.child(add_provider_btn());
    }
    let actions_w = if managed { 28. } else { 146. };

    let subtitle_row = row()
        .w(cw)
        .h(28.)
        .items_center()
        .gap(8.)
        .child(
            label(subtitle_text, font::BODY, LESS)
                .size((cw - actions_w - 12.).max(140.), 20.)
                .truncate(),
        )
        .child(el().grow(1.))
        .child(actions);

    let (card, layout) = split_card(s, kind, cx, body_y, cw, body_h, managed, compact);
    let mut pane = el()
        .key("providers-settings-pane")
        .size(w, h)
        .child(heading_row.absolute(cx, top_y))
        .child(subtitle_row.absolute(cx, subtitle_y))
        .child(card.absolute(cx, body_y));

    pane = mount_toasts(pane, s, &layout);
    if let Some(overlays) = render_overlays(s, w, h, managed, &layout) {
        pane = pane.child(overlays);
    }
    pane
}

/// Standalone full-window provider editor used by `Studio::demo()` and review return.
pub(in crate::studio) fn settings_view(s: &Studio, w: f32, h: f32) -> El {
    let reg = &s.session.services;
    let managed = reg.managed || reg.issue.is_some();
    let kind = s.gen_ui.active_kind;
    let pad_x = 18.;
    let cw = (w - pad_x * 2.).max(520.);
    let body_y = 60.;
    let body_h = (h - body_y - 14.).max(280.);
    let compact = h < 640.;

    let back_label = if s.shell.home_visible {
        "返回首页"
    } else if s.gen_ui.review.is_some() {
        "返回确认"
    } else {
        "返回画布"
    };
    let title_text = match kind {
        ProviderKind::Text => "文本模型",
        ProviderKind::Media => "媒体模型",
    };
    let mut actions = row().items_center().gap(8.).child(compact_refresh_btn(
        "测试连接（只读检查，不发起生成）",
    ));
    if !managed {
        actions = actions.child(add_provider_btn());
    }

    let (card, layout) = split_card(s, kind, pad_x, body_y, cw, body_h, managed, compact);
    let mut page = el()
        .key("service-settings")
        .size(w, h)
        .fill(c(BG))
        .child(
            widgets::soft_btn("cfg-close", back_label, Some("back"), 96., 32., |s, _| {
                s.close_service_dialog();
            })
            .absolute(pad_x, 12.),
        )
        .child(caption(title_text, font::TITLE, font::BOLD, INK).absolute(pad_x + 112., 16.))
        .child(
            label(
                if managed {
                    "部署配置 · 只读"
                } else {
                    "设备设置 · 不写入项目 JSON"
                },
                font::CAPTION,
                LESS,
            )
            .absolute(pad_x + 200., 21.),
        )
        .child(actions.absolute(w - pad_x - if managed { 28. } else { 146. }, 14.))
        .child(card.absolute(pad_x, body_y));

    page = mount_toasts(page, s, &layout);
    if let Some(overlays) = render_overlays(s, w, h, managed, &layout) {
        page = page.child(overlays);
    }
    if let Some(modal) = settings_modal_overlay(s, w, h) {
        page = page.child(modal);
    }
    page
}

#[cfg(test)]
mod dialogs_tests;
#[cfg(test)]
mod fields_tests;
#[cfg(test)]
mod models_tests;
#[cfg(test)]
mod shell_tests;
#[cfg(test)]
mod split_tests;
#[cfg(test)]
mod state_regression_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod tests;
