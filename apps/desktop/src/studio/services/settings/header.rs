//! Detail pane header (inline rename, enable switch, overflow button)
//! and overflow action menu popover for Model Settings.
use super::super::{Field, Form, SettingsAction, Studio, widgets};
use super::{hints, list_col, toast::ToastKind};
use paida_ui::{
    appearance::Elevation, controls, controls::ButtonExt, glyph::icon, paint::*, tokens::*,
};
use rune::{Cursor, El, TextStyle, Tx, col, el, row, text_input};

fn menu_item(
    mw: f32,
    key: &'static str,
    ic: Option<&'static str>,
    text_val: &'static str,
    checked: bool,
    danger: bool,
    act: Box<dyn Fn(&mut Studio, &mut Tx)>,
) -> El {
    let fg = if danger { DANGER } else { INK };
    let ic_tone = if danger { DANGER } else { LESS };
    let leading = if checked {
        icon("check", 14., INK)
    } else if let Some(name) = ic {
        icon(name, 14., ic_tone)
    } else {
        el().size(14., 14.).shrink_by(0.)
    };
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
        .gap(8.)
        .items_center()
        .cursor(Cursor::Pointer)
        .child(leading)
        .child(
            caption(
                text_val,
                font::BODY,
                if checked { font::MEDIUM } else { font::NORMAL },
                fg,
            )
            .truncate(),
        )
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s, tx);
            tx.instant();
        })
}

pub(super) fn overflow_menu_overlay(
    f: &Form,
    managed: bool,
    win_w: f32,
    win_h: f32,
    anchor_right: f32,
    anchor_y: f32,
) -> El {
    let mw = 196.;
    // Bridge: keep `cfg-advanced-open` until Task 5 moves advanced settings into a bottom collapsible.
    let show_delete = f.existing && !managed;
    let rows = if managed { 2 } else { 4 + usize::from(show_delete) };
    let divider_h = if show_delete { 9. } else { 0. };
    let mh = rows as f32 * 34.
        + (rows.saturating_sub(1) + usize::from(show_delete)) as f32 * 2.
        + divider_h
        + 12.;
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

    if !managed {
        panel = panel
            .child(menu_item(
                mw,
                "cfg-rename",
                Some("pencil"),
                "重命名",
                false,
                false,
                Box::new(|s, tx| {
                    if let Some(edit) = s.gen_ui.editor.as_mut() {
                        edit.overflow_menu = false;
                        edit.deleting = false;
                        edit.begin_rename();
                    }
                    tx.focus("cfg-rename-input", false);
                }),
            ))
            .child(menu_item(
                mw,
                "cfg-default",
                None,
                if f.default_for {
                    "取消默认服务"
                } else {
                    "设为默认服务"
                },
                f.default_for,
                false,
                Box::new(|s, tx| {
                    if let Some(edit) = s.gen_ui.editor.as_mut() {
                        edit.default_for = !edit.default_for;
                        edit.changed_default = true;
                        edit.overflow_menu = false;
                        edit.deleting = false;
                    }
                    s.maybe_autosave(tx);
                }),
            ));
    }

    panel = panel
        .child(menu_item(
            mw,
            "cfg-test-menu",
            Some("plug"),
            "测试连接",
            false,
            false,
            Box::new(|s, tx| {
                if let Some(edit) = s.gen_ui.editor.as_mut() {
                    edit.overflow_menu = false;
                    edit.deleting = false;
                }
                s.apply_connection(SettingsAction::Test, tx);
            }),
        ))
        .child(menu_item(
            mw,
            "cfg-advanced-open",
            Some("sliders"),
            "高级接口与工作流",
            f.show_advanced,
            false,
            Box::new(|s, _| {
                if let Some(edit) = s.gen_ui.editor.as_mut() {
                    edit.show_advanced = !edit.show_advanced;
                    edit.overflow_menu = false;
                    edit.deleting = false;
                }
            }),
        ));

    if show_delete {
        panel = panel
            .child(
                el().size(mw - 12., 9.)
                    .shrink_by(0.)
                    .center()
                    .child(widgets::hairline(mw - 24., HAIRLINE)),
            )
            .child(menu_item(
                mw,
                "cfg-delete",
                Some("trash"),
                if f.deleting {
                    "再次点击确认删除"
                } else {
                    "删除供应商"
                },
                false,
                true,
                Box::new(|s, tx| {
                    let close = s.gen_ui.saving.is_none()
                        && s.gen_ui.editor.as_ref().is_some_and(|e| e.deleting);
                    s.apply_connection(SettingsAction::Remove, tx);
                    if close && let Some(edit) = s.gen_ui.editor.as_mut() {
                        edit.overflow_menu = false;
                    }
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

pub(super) fn editor_header(f: &Form, inner: f32, managed: bool) -> El {
    let title_text = if f.value(Field::Name).is_empty() {
        "新供应商"
    } else {
        f.value(Field::Name)
    };
    // 20 (icon) + 8 (gap) + 8 (gap) + 32 (switch) + 8 (gap) + 24 (more) + 8 (slack) = 108
    let title_reserve = if managed { 168. } else { 108. };
    let title_w = (inner - title_reserve).max(60.);

    let title_el = if f.renaming && !managed {
        let has_err = f.field_errors.contains_key(&Field::Name);
        row()
            .size(title_w, 32.)
            .shrink_by(0.)
            .px(8.)
            .items_center()
            .radius(radius::ELEMENT)
            .fill(c(PANEL))
            .border(space::HAIR, c(if has_err { DANGER } else { EDGE_STRONG }))
            .child(
                text_input(&f.rename_edit, TextStyle::new(font::SECTION, font::BOLD))
                    .key("cfg-rename-input")
                    .label("供应商名称")
                    .on_edit_opt(|s: &mut Studio| {
                        s.gen_ui.editor.as_mut().map(|v| &mut v.rename_edit)
                    })
                    .single_line()
                    .color(c(INK))
                    .placeholder("输入供应商名称", c(PLACEHOLDER))
                    .caret(c(BLUE), c(SELECTION))
                    .size((title_w - 16.).max(40.), 20.)
                    .on_submit(|s: &mut Studio, tx: &mut Tx| {
                        let outcome = s.gen_ui.editor.as_mut().map(|ed| {
                            let ok = ed.commit_rename();
                            let err = if ok {
                                None
                            } else {
                                ed.field_errors.get(&Field::Name).cloned()
                            };
                            (ok, err)
                        });
                        match outcome {
                            Some((true, _)) => {
                                s.maybe_autosave(tx);
                            }
                            Some((false, Some(err))) => {
                                s.gen_ui.toasts.push_now(ToastKind::Error, err, None);
                            }
                            _ => {}
                        }
                        tx.instant();
                    }),
            )
    } else {
        caption(title_text, font::SECTION, font::BOLD, INK)
            .size(title_w, 22.)
            .truncate()
    };

    let mut header = row()
        .key("cfg-detail-header")
        .w(inner)
        .h(32.)
        .shrink_by(0.)
        .items_center()
        .gap(8.)
        .child(icon(
            list_col::provider_icon(&f.profile),
            20.,
            if managed { MUTED } else { INK },
        ))
        .child(title_el);

    if managed {
        header = header.child(hints::read_only_badge("cfg-card-readonly"));
    }

    header
        .child(el().grow(1.))
        .child(paida_ui::hint::<Studio>(
            controls::switch(
                "cfg-enabled",
                if managed {
                    "启用状态（部署配置只读）"
                } else {
                    "启用供应商"
                },
                [32., 18.],
                f.profile.enabled,
                !managed,
                |s: &mut Studio, tx: &mut Tx| {
                    if let Some(edit) = s.gen_ui.editor.as_mut() {
                        edit.profile.enabled = !edit.profile.enabled;
                    }
                    s.maybe_autosave(tx);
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
            controls::action("cfg-more", "更多操作", 24., 24., |s: &mut Studio, tx: &mut Tx| {
                s.gen_ui.preset_menu = false;
                if let Some(edit) = s.gen_ui.editor.as_mut() {
                    edit.overflow_menu = !edit.overflow_menu;
                    edit.driver_menu = false;
                    if !edit.overflow_menu {
                        edit.deleting = false;
                    }
                }
                tx.instant();
            })
            .radius(radius::SMALL)
            .fill(c(if f.overflow_menu { RAIL_ACTIVE } else { PANEL }))
            .hover_fill(c(ROW.hover))
            .press_fill(c(ROW.pressed))
            .center()
            .child(icon("more", 15., if f.overflow_menu { INK } else { LESS })),
            "cfg-more",
            "更多操作",
        ))
}
