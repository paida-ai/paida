//! Single-card provider settings panes matching Reference Screenshot 1.
//! Reused by both the full-window Settings switch (`shell/preferences.rs`)
//! and the compact fallback (`settings_view`, used by `Studio::demo()` / review return).
pub(super) mod autosave;
mod editor_basic;
mod editor_models;
mod editor_protocol;
mod hints;
mod list_col;
mod model_add_drawer;
mod model_drafts;
mod model_drawer;
mod presets;
pub(super) mod state;
pub(super) mod toast;

use super::{Form, SettingsAction, Studio, discovery, widgets};
use paida_feature_settings::safe_provider_summary;
use paida_generation::Driver;
use paida_ui::{
    appearance::Elevation, controls, controls::ButtonExt, glyph::icon, paint::*, tokens::*,
};
use rune::{Cursor, El, Tx, col, el, row};

impl Studio {
    /// Close active provider settings dropdowns or collapsible drawers before leaving Settings.
    pub(in crate::studio) fn close_settings_transient(&mut self) -> bool {
        if self.gen_ui.picking_template {
            self.gen_ui.picking_template = false;
            return true;
        }
        if self.gen_ui.preset_menu {
            self.gen_ui.preset_menu = false;
            return true;
        }
        if let Some(edit) = self.gen_ui.editor.as_mut() {
            return edit.close_transient();
        }
        false
    }
}

fn overflow_menu_overlay(
    f: &Form,
    managed: bool,
    win_w: f32,
    win_h: f32,
    anchor_right: f32,
    anchor_y: f32,
) -> El {
    let mw = 192.;
    let rows = 3 + usize::from(f.existing && !managed);
    let divider_h = if f.existing && !managed { 9. } else { 0. };
    let mh = rows as f32 * 34. + (rows.saturating_sub(1)) as f32 * 2. + divider_h + 12.;
    let mx = (anchor_right - mw).clamp(12., (win_w - mw - 12.).max(12.));
    let my = anchor_y.clamp(12., (win_h - mh - 12.).max(12.));

    let mut panel = col()
        .key("cfg-overflow-menu")
        .role("menu")
        .label("供应商更多操作")
        .hit()
        .size(mw, mh)
        .absolute(mx, my)
        .padding(6.)
        .gap(2.)
        .radius(radius::MENU)
        .fill(c(MENU))
        .border(space::HAIR, c(OUTLINE))
        .elevation(POPOVER_SHADOW);

    let item = |key: &'static str,
                text_val: &'static str,
                checked: bool,
                danger: bool,
                act: Box<dyn Fn(&mut Studio, &mut Tx)>| {
        row()
            .key(key)
            .label(text_val)
            .button_role()
            .a11y_selected(checked)
            .size(mw - 12., 34.)
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .hover(c(if danger { DANGER_BG } else { ROW.hover }))
            .press(c(ROW.pressed))
            .px(10.)
            .items_center()
            .cursor(Cursor::Pointer)
            .child(
                caption(
                    text_val,
                    font::BODY,
                    if checked { font::MEDIUM } else { font::NORMAL },
                    if danger { DANGER } else { INK },
                )
                .truncate(),
            )
            .child(el().grow(1.))
            .child(if checked {
                icon("check", 13., INK)
            } else {
                el().size(13., 13.)
            })
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                act(s, tx);
                tx.instant();
            })
    };

    panel = panel
        .child(item(
            "cfg-meta-open",
            "编辑名称与默认能力",
            f.editing_meta,
            false,
            Box::new(|s, _| {
                if let Some(edit) = s.gen_ui.editor.as_mut() {
                    edit.editing_meta = !edit.editing_meta;
                    edit.overflow_menu = false;
                }
            }),
        ))
        .child(item(
            "cfg-default",
            if f.default_for {
                "取消默认服务"
            } else {
                "设为默认服务"
            },
            f.default_for,
            false,
            Box::new(move |s, _| {
                if !managed && let Some(edit) = s.gen_ui.editor.as_mut() {
                    edit.default_for = !edit.default_for;
                    edit.changed_default = true;
                    edit.overflow_menu = false;
                }
            }),
        ))
        .child(item(
            "cfg-advanced-open",
            "高级接口与工作流",
            f.show_advanced,
            false,
            Box::new(|s, _| {
                if let Some(edit) = s.gen_ui.editor.as_mut() {
                    edit.show_advanced = !edit.show_advanced;
                    edit.overflow_menu = false;
                }
            }),
        ));

    if f.existing && !managed {
        panel = panel
            .child(
                el().size(mw - 12., 9.)
                    .shrink_by(0.)
                    .center()
                    .child(widgets::hairline(mw - 24., HAIRLINE)),
            )
            .child(item(
                "cfg-delete",
                if f.deleting {
                    "确认删除供应商"
                } else {
                    "删除供应商"
                },
                false,
                true,
                Box::new(|s, tx| {
                    s.apply_connection(SettingsAction::Remove, tx);
                }),
            ));
    }

    el().size(win_w, win_h)
        .absolute(0., 0.)
        .child(
            el().size(win_w, win_h)
                .absolute(0., 0.)
                .hit()
                .fill(c(SCRIM).alpha(0.01))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    if let Some(edit) = s.gen_ui.editor.as_mut() {
                        edit.overflow_menu = false;
                        edit.deleting = false;
                    }
                    tx.instant();
                }),
        )
        .child(panel)
}

fn editor_card(s: &Studio, w: f32, h: f32, managed: bool, compact: bool) -> (El, f32, f32, f32) {
    let f = s.gen_ui.editor.as_ref().unwrap();
    let reg = &s.session.services;
    let pad = if compact { 14. } else { 24. };
    let input_h = if compact { 32. } else { 38. };
    let inner = (w - pad * 2.).max(180.);
    let title_text = if f.value(super::Field::Name).is_empty() {
        "新供应商"
    } else {
        f.value(super::Field::Name)
    };

    let show_ready_tag = !managed && (!f.existing || f.profile.driver == Driver::Plugin);
    let title_reserve = if managed {
        112.
    } else if show_ready_tag && inner >= 360. {
        286.
    } else {
        220.
    };
    let mut header = row()
        .w(inner)
        .h(32.)
        .shrink_by(0.)
        .items_center()
        .gap(8.)
        .child(icon(
            list_col::provider_icon(&f.profile),
            18.,
            if managed { MUTED } else { INK },
        ))
        .child(
            caption(title_text, font::SECTION, font::BOLD, INK)
                .size((inner - title_reserve).max(56.), 22.)
                .truncate(),
        );
    if managed {
        header = header.child(hints::read_only_badge("cfg-card-readonly"));
    } else if show_ready_tag && inner >= 360. {
        let check = paida_feature_settings::build_onboarding_checklist(
            discovery::to_driver_choice(f.profile.driver),
            f.value(super::Field::Address),
            f.value(super::Field::AuthHeader),
            discovery::auth_mode_from_form(f.auth),
            discovery::form_has_credential(f),
            !f.profile.models.is_empty() || !f.profile.model.trim().is_empty(),
            f.profile.plugin.is_some(),
        );
        header = header.child(widgets::muted_tag(
            &format!("就绪 {}/4", check.done_count()),
            if check.complete() { SUCCESS } else { MUTED },
            if check.complete() { SUCCESS_BG } else { CARD },
        ));
    }
    header = header.child(el().grow(1.));

    if !managed {
        header = header.child(widgets::solid_action(
            "cfg-save",
            "保存",
            None,
            52.,
            28.,
            |s, tx| s.apply_connection(SettingsAction::Save, tx),
        ));
    }
    header = header
        .child(paida_ui::hint::<Studio>(
            controls::switch(
                "cfg-enabled",
                if managed {
                    "启用状态（部署配置只读）"
                } else {
                    "启用供应商"
                },
                [42., 24.],
                f.profile.enabled,
                !managed,
                |s: &mut Studio, _| {
                    if let Some(edit) = s.gen_ui.editor.as_mut() {
                        edit.profile.enabled = !edit.profile.enabled;
                    }
                },
            ),
            "cfg-enabled",
            if managed {
                "部署配置为只读，无法切换启用状态"
            } else {
                "启用或停用此供应商"
            },
        ))
        .child(paida_ui::hint::<Studio>(
            controls::action(
                "cfg-more",
                "更多操作",
                30.,
                30.,
                |s: &mut Studio, tx| {
                    s.gen_ui.preset_menu = false;
                    if let Some(edit) = s.gen_ui.editor.as_mut() {
                        edit.overflow_menu = !edit.overflow_menu;
                        edit.driver_menu = false;
                        if !edit.overflow_menu {
                            edit.deleting = false;
                        }
                    }
                    tx.instant();
                },
            )
            .radius(radius::ELEMENT)
            .fill(c(if f.overflow_menu { RAIL_ACTIVE } else { PANEL }))
            .hover_fill(c(ROW.hover))
            .center()
            .child(icon("more", 16., if f.overflow_menu { INK } else { LESS })),
            "cfg-more",
            "更多操作",
        ));

    let body_top = pad + 32. + if compact { 8. } else { 18. };
    let scroll_h = (h - body_top - pad).max(120.);
    let drawer_open = f.adding_model || f.editing_model.is_some();
    let mut content = col()
        .key("cfg-card-scroll")
        .size(inner, scroll_h)
        .absolute(pad, body_top)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .gap(if compact { 10. } else { 18. });

    if managed {
        content = content.child(hints::read_only_banner(inner));
    }

    let show_protocol = matches!(
        f.profile.driver,
        Driver::Custom | Driver::Comfyui | Driver::Plugin
    ) || f.show_advanced;
    let prioritize_plugin_preview =
        f.profile.driver == Driver::Plugin && f.settings_state.staged_plugin.is_some();

    if prioritize_plugin_preview && show_protocol {
        content = content.child(
            el().key("cfg-slot-protocol")
                .w(inner)
                .shrink_by(0.)
                .child(editor_protocol::render(f, inner, managed)),
        );
    }

    let basic = editor_basic::render(f, inner, input_h, compact, managed);
    content = content.child(
        el().key("cfg-slot-basic")
            .w(inner)
            .shrink_by(0.)
            .child(basic),
    );

    if show_protocol && !prioritize_plugin_preview {
        content = content.child(
            el().key("cfg-slot-protocol")
                .w(inner)
                .shrink_by(0.)
                .child(editor_protocol::render(f, inner, managed)),
        );
    }

    let models = editor_models::render(f, inner, managed, drawer_open);
    content = content.child(
        el().key("cfg-slot-models")
            .w(inner)
            .shrink_by(0.)
            .child(models),
    );

    // Quiet credential-free status / summary footer (avoid repeating managed banner text)
    let status = reg.issue.as_deref().unwrap_or(&f.status);
    let note = if !status.is_empty() {
        status.to_owned()
    } else if managed {
        format!("服务 ID {} · 仅可在部署配置文件中变更", f.profile.id)
    } else if f.existing || f.profile.plugin.is_some() {
        safe_provider_summary(
            &f.profile.id,
            discovery::to_driver_choice(f.profile.driver),
            f.value(super::Field::AuthHeader),
            f.profile.plugin.as_ref().map(|p| p.sha256.as_str()),
        )
    } else {
        "仅接入外部生成服务；拍嗒不下载权重或启动推理进程。".into()
    };
    content = content.child(
        label(
            note,
            font::DETAIL,
            if status.is_empty() { MUTED } else { WARNING },
        )
        .key("cfg-footer-note")
        .size(inner, 18.)
        .shrink_by(0.)
        .truncate(),
    );

    let mut card = el()
        .key("provider-editor-card")
        .size(w, h)
        .radius(radius::PANEL)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE_SOFT))
        .clip_rounded(radius::PANEL)
        .child(header.absolute(pad, pad))
        .child(if drawer_open {
            content.inert()
        } else {
            content
        });

    // Docked Add/Edit model drawer overlays the card body slot so key actions
    // (Save/Apply, Cancel, Close) are immediately visible above the fold at 840x560.
    let drawer_h = (h - body_top - 4.).max(160.);
    if let Some(idx) = f.editing_model
        && let Some(model) = f.profile.models.get(idx)
    {
        card = card.child(
            model_drawer::render_edit_drawer(f, model, idx, w - 2., drawer_h, pad, managed)
                .absolute(1., body_top),
        );
    } else if f.adding_model && !managed {
        card = card.child(
            model_add_drawer::render_add_drawer(f, w - 2., drawer_h, pad).absolute(1., body_top),
        );
    }

    let driver_y_in_card = body_top
        + if managed {
            30. + if compact { 10. } else { 18. }
        } else {
            0.
        }
        + (if compact { 19. } else { 22. } + input_h)
        + if compact { 8. } else { 14. }
        + (if compact { 19. } else { 22. } + input_h)
        + 4.;
    (card, pad, driver_y_in_card, body_top)
}

#[allow(clippy::too_many_arguments)]
fn render_overlays(
    s: &Studio,
    w: f32,
    h: f32,
    managed: bool,
    preset_ax: f32,
    preset_ay: f32,
    driver_ax: f32,
    driver_ay: f32,
    driver_w: f32,
    more_right: f32,
    more_ay: f32,
) -> Option<El> {
    let mut layer = el().size(w, h).absolute(0., 0.);
    let mut any = false;
    if let Some(f) = s.gen_ui.editor.as_ref() {
        if f.driver_menu {
            layer = layer.child(editor_basic::driver_menu_overlay(
                f, w, h, driver_ax, driver_ay, driver_w,
            ));
            any = true;
        }
        if f.overflow_menu {
            layer = layer.child(overflow_menu_overlay(f, managed, w, h, more_right, more_ay));
            any = true;
        }
    }
    if s.gen_ui.preset_menu {
        layer = layer.child(presets::overlay(s, w, h, preset_ax, preset_ay));
        any = true;
    }
    if s.gen_ui.saving.is_some() {
        layer = layer.child(
            el().absolute(0., 0.)
                .size(w, h)
                .hit()
                .center()
                .fill(c(SHADE).alpha(0.32))
                .child(
                    row()
                        .size(186., 40.)
                        .radius(radius::MENU)
                        .fill(c(MENU))
                        .border(space::HAIR, c(OUTLINE))
                        .elevation(POPOVER_SHADOW)
                        .center()
                        .gap(8.)
                        .child(icon("refresh", 14., BLUE))
                        .child(label("正在处理服务设置…", font::BODY, INK)),
                ),
        );
        any = true;
    }
    any.then_some(layer)
}

/// Embedded right main area for full-window `shell/preferences.rs` Settings view.
pub(in crate::studio) fn providers_pane(s: &Studio, w: f32, h: f32) -> El {
    let reg = &s.session.services;
    let managed = reg.managed || reg.issue.is_some();
    let top_y = if cfg!(target_os = "macos") { 50. } else { 22. };
    let side_pad = if w < 720. { 20. } else { 36. };
    let cw = (w - side_pad * 2.)
        .clamp(480., 920.)
        .min((w - 24.).max(320.));
    let cx = (w - cw) * 0.5;
    let list_w = (cw * 0.27).clamp(184., 236.);
    let gap = if cw < 620. { 14. } else { 20. };
    let card_w = (cw - list_w - gap).max(260.);
    let header_btn_y = top_y + 34.;
    let divider_y = top_y + 78.;
    let body_y = divider_y + 18.;
    let body_h = (h - body_y - if h < 620. { 14. } else { 20. }).max(260.);

    let mut heading_row =
        row()
            .items_center()
            .gap(10.)
            .child(caption("模型设置", 26., font::BOLD, INK));
    if managed {
        heading_row = heading_row.child(hints::read_only_badge("cfg-page-readonly"));
    }

    let mut pane = el()
        .key("providers-settings-pane")
        .size(w, h)
        .child(heading_row.absolute(cx, top_y))
        .child(
            label(
                if managed {
                    "由部署配置文件管理（只读），修改后请重启拍嗒。"
                } else {
                    "管理外部对话、图像、视频、独立音频供应商与受限 JS 插件。"
                },
                font::BODY,
                LESS,
            )
            .size((cw - 170.).max(180.), 20.)
            .truncate()
            .absolute(cx, top_y + 40.),
        )
        .child(widgets::hairline(cw, EDGE_SOFT).absolute(cx, divider_y));

    let test_btn = widgets::square_icon_btn(
        "cfg-test",
        "refresh",
        "测试连接（只读检查，不发起生成）",
        34.,
        false,
        |s, tx| s.apply_connection(SettingsAction::Test, tx),
    );
    pane = pane.child(test_btn.absolute(cx + cw - if managed { 34. } else { 156. }, header_btn_y));
    if !managed {
        pane = pane.child(
            widgets::solid_action(
                "cfg-preset-open",
                "添加供应商",
                Some("add"),
                114.,
                34.,
                |s, _| {
                    s.gen_ui.preset_menu = !s.gen_ui.preset_menu;
                    if let Some(edit) = s.gen_ui.editor.as_mut() {
                        edit.driver_menu = false;
                        edit.overflow_menu = false;
                    }
                },
            )
            .absolute(cx + cw - 114., header_btn_y),
        );
    }

    pane = pane.child(list_col::render(s, list_w, body_h).absolute(cx, body_y));

    let card_x = cx + list_w + gap;
    let mut overlay_anchor = (card_x + 24., body_y + 180., card_w - 48., body_y + 60.);
    if s.gen_ui.editor.is_some() {
        let (card, pad, driver_y, body_top) = editor_card(s, card_w, body_h, managed, h < 620.);
        pane = pane.child(card.absolute(card_x, body_y));
        overlay_anchor = (
            card_x + pad,
            body_y + driver_y,
            card_w - pad * 2.,
            body_y + body_top - 4.,
        );
    }

    if let Some(toast_stack) = toast::render_toasts(s.gen_ui.toasts.items(), (card_w - 32.).min(420.))
    {
        let tw = (card_w - 32.).min(420.).max(200.);
        let th = s.gen_ui.toasts.items().len() as f32 * 52.;
        pane = pane.child(toast_stack.absolute(card_x + card_w - tw - 16., (body_y + body_h - th - 12.).max(body_y)));
    }
    if let Some(overlays) = render_overlays(
        s,
        w,
        h,
        managed,
        cx + cw - 376.,
        header_btn_y + 40.,
        overlay_anchor.0,
        overlay_anchor.1,
        overlay_anchor.2,
        card_x + card_w - 16.,
        overlay_anchor.3,
    ) {
        pane = pane.child(overlays);
    }
    pane
}

/// Standalone full-window provider editor used by `Studio::demo()` and review return.
pub(in crate::studio) fn settings_view(s: &Studio, w: f32, h: f32) -> El {
    let reg = &s.session.services;
    let managed = reg.managed || reg.issue.is_some();
    let pad_x = 18.;
    let inner_w = (w - pad_x * 2.).max(520.);
    let list_w = (inner_w * 0.25).clamp(184., 236.);
    let gap = 16.;
    let card_w = (inner_w - list_w - gap).max(300.);
    let body_y = 64.;
    let body_h = (h - body_y - 12.).max(280.);
    let compact = h < 640.;

    let mut page = el().key("service-settings").size(w, h).fill(c(BG));
    let back_label = if s.shell.home_visible {
        "返回首页"
    } else if s.gen_ui.review.is_some() {
        "返回确认"
    } else {
        "返回画布"
    };
    page = page
        .child(
            widgets::soft_btn("cfg-close", back_label, Some("back"), 96., 32., |s, _| {
                s.close_service_dialog();
            })
            .absolute(pad_x, 12.),
        )
        .child(caption("模型设置", font::TITLE, font::BOLD, INK).absolute(pad_x + 112., 16.))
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
        .child(
            widgets::square_icon_btn(
                "cfg-test",
                "refresh",
                "测试连接（只读检查，不发起生成）",
                32.,
                false,
                |s, tx| s.apply_connection(SettingsAction::Test, tx),
            )
            .absolute(w - pad_x - if managed { 32. } else { 152. }, 12.),
        );
    if !managed {
        page = page.child(
            widgets::solid_action(
                "cfg-preset-open",
                "添加供应商",
                Some("add"),
                112.,
                32.,
                |s, _| s.gen_ui.preset_menu = !s.gen_ui.preset_menu,
            )
            .absolute(w - pad_x - 112., 12.),
        );
    }
    page = page
        .child(widgets::hairline(inner_w, EDGE_SOFT).absolute(pad_x, 52.))
        .child(list_col::render(s, list_w, body_h).absolute(pad_x, body_y));

    let card_x = pad_x + list_w + gap;
    let mut overlay_anchor = (card_x + 16., body_y + 150., card_w - 32., body_y + 52.);
    if s.gen_ui.editor.is_some() {
        let (card, pad, driver_y, body_top) = editor_card(s, card_w, body_h, managed, compact);
        page = page.child(card.absolute(card_x, body_y));
        overlay_anchor = (
            card_x + pad,
            body_y + driver_y,
            card_w - pad * 2.,
            body_y + body_top - 4.,
        );
    }

    if let Some(toast_stack) = toast::render_toasts(s.gen_ui.toasts.items(), (card_w - 32.).min(420.))
    {
        let tw = (card_w - 32.).min(420.).max(200.);
        let th = s.gen_ui.toasts.items().len() as f32 * 52.;
        page = page.child(toast_stack.absolute(card_x + card_w - tw - 16., (body_y + body_h - th - 12.).max(body_y)));
    }
    if let Some(overlays) = render_overlays(
        s,
        w,
        h,
        managed,
        w - pad_x - 376.,
        50.,
        overlay_anchor.0,
        overlay_anchor.1,
        overlay_anchor.2,
        card_x + card_w - 16.,
        overlay_anchor.3,
    ) {
        page = page.child(overlays);
    }
    page
}

#[cfg(test)]
mod state_regression_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod tests;
