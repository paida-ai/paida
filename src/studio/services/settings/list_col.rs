//! Middle provider list column with search, filter chips, status dots, and preset trigger.
use super::super::{Form, Studio, widgets};
use paida_generation::{Capability, Credential, Profile};
use paida_ui::{controls::ButtonExt, paint::*, tokens::*};
use rune::{Cursor, El, TextStyle, Tx, el, row, text_input};

fn matches_filter(p: &Profile, query: &str, filter: usize) -> bool {
    let pass_filter = match filter {
        1 => p.capabilities.iter().any(|c| !c.video()),
        2 => p.capabilities.iter().any(|c| c.video()),
        3 => p.enabled,
        _ => true,
    };
    if !pass_filter {
        return false;
    }
    if query.is_empty() {
        return true;
    }
    let q = query.to_ascii_lowercase();
    p.name.to_ascii_lowercase().contains(&q)
        || p.id.to_ascii_lowercase().contains(&q)
        || p.model.to_ascii_lowercase().contains(&q)
        || p.driver.label().to_ascii_lowercase().contains(&q)
}

fn dot_tone(p: &Profile) -> Swatch {
    if !p.enabled {
        return DIM;
    }
    match p.credential.as_ref().map(Credential::status) {
        Some(s) if !s.usable() => DANGER,
        _ if p.capabilities.contains(&Capability::Image)
            || p.capabilities.contains(&Capability::Video) =>
        {
            SUCCESS
        }
        _ => WARNING,
    }
}

pub(super) fn render(s: &Studio, w: f32, h: f32, managed: bool) -> El {
    let reg = &s.session.services;
    let editor = s.gen_ui.editor.as_ref();
    let active_id = editor.map(|e| e.profile.id.as_str()).unwrap_or("");
    let query = s.gen_ui.provider_search.text.trim();
    let filter = s.gen_ui.provider_filter;

    let filtered: Vec<&Profile> = reg
        .profiles()
        .iter()
        .filter(|p| matches_filter(p, query, filter))
        .collect();
    let total = filtered.len();
    let mut list = el()
        .size(w, h)
        .radius(radius::TILE)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE))
        .child(
            label(format!("模型供应商  ·  {total}"), font::BODY, LESS)
                .absolute(14., 12.),
        );

    // Search input
    list = list.child(
        el().size(w - 20., 32.)
            .absolute(10., 36.)
            .radius(radius::ELEMENT)
            .fill(c(INPUT))
            .border(space::HAIR, c(EDGE))
            .child(
                text_input(
                    &s.gen_ui.provider_search,
                    TextStyle::new(font::BODY, font::NORMAL),
                )
                .key("provider-search")
                .label("搜索供应商")
                .on_edit(|s: &mut Studio| &mut s.gen_ui.provider_search)
                .color(c(INK))
                .placeholder("搜索供应商或模型…", c(PLACEHOLDER))
                .caret(c(BLUE), c(SELECTION))
                .size(w - 36., 24.)
                .absolute(8., 4.),
            ),
    );

    // Filter chips
    let fw = (w - 32.) / 4.;
    for (i, caption_text) in ["全部", "图片", "视频", "启用"].into_iter().enumerate() {
        list = list.child(
            widgets::small_chip(
                &format!("provider-filter-{i}"),
                caption_text,
                fw,
                24.,
                filter == i,
                move |s| {
                    s.gen_ui.provider_filter = i;
                    s.gen_ui.top = 0;
                },
            )
            .absolute(10. + i as f32 * (fw + 4.), 74.),
        );
    }

    let list_top = 108.;
    let footer_h = if managed { 42. } else { 88. };
    let visible = ((h - list_top - footer_h) / 58.).floor().max(2.) as usize;
    let top = s.gen_ui.top.min(total.saturating_sub(visible));

    if total == 0 {
        list = list
            .child(label("暂无匹配服务", font::BODY, INK).absolute(14., list_top + 14.))
            .child(
                label("离线编辑与播放不受影响", font::CAPTION, LESS)
                    .absolute(14., list_top + 38.),
            );
    }

    for (i, service) in filtered.iter().skip(top).take(visible).enumerate() {
        let id = service.id.clone();
        let selected = active_id == id;
        let model_tag = if !service.models.is_empty() {
            format!("{} 个模型", service.models.len())
        } else if service.enabled {
            service.driver.label().to_owned()
        } else {
            "已停用".into()
        };
        list = list.child(
            el().key(format!("service-entry-{i}"))
                .label(service.name.clone())
                .button_role()
                .absolute(10., list_top + i as f32 * 58.)
                .size(w - 20., 52.)
                .radius(radius::CONTROL)
                .fill(c(if selected { ACCENT_SOFT } else { PANEL }))
                .hover(c(ROW.hover))
                .cursor(Cursor::Pointer)
                .child(widgets::status_dot(7., dot_tone(service)).absolute(10., 14.))
                .child(
                    caption(
                        &service.name,
                        font::BODY,
                        if selected { font::MEDIUM } else { font::NORMAL },
                        if selected { BLUE } else { INK },
                    )
                    .size(w - 50., 20.)
                    .absolute(24., 7.)
                    .truncate(),
                )
                .child(
                    label(model_tag, font::CAPTION, LESS)
                        .size(w - 50., 16.)
                        .absolute(24., 28.)
                        .truncate(),
                )
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.edit_service(id.clone());
                    tx.instant();
                }),
        );
    }

    if total > visible {
        let py = h - footer_h - 4.;
        list = list
            .child(
                widgets::icon_btn("cfg-prev", "left", "前一页", false, move |s, _| {
                    s.gen_ui.top = top.saturating_sub(visible);
                })
                .absolute(10., py - 32.),
            )
            .child(
                widgets::icon_btn("cfg-next", "right", "后一页", false, move |s, _| {
                    s.gen_ui.top = (top + visible).min(total - visible);
                })
                .absolute(46., py - 32.),
            );
    }

    if !managed {
        let bw = (w - 26.) * 0.5;
        list = list.child(
            row()
                .key("cfg-preset-open")
                .label("从预设添加")
                .button_role()
                .size(w - 20., 33.)
                .absolute(10., h - 78.)
                .gap(6.)
                .center()
                .radius(radius::CONTROL)
                .fill(c(PAPER))
                .border(space::HAIR, c(EDGE_STRONG))
                .hover(c(ROW.hover))
                .cursor(Cursor::Pointer)
                .child(paida_ui::glyph::icon("plus", 14., BLUE))
                .child(label("添加预设", font::BODY, BLUE))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.gen_ui.preset_menu = !s.gen_ui.preset_menu;
                    tx.instant();
                }),
        );
        list = list.child(
            widgets::secondary("cfg-new", "空白新建", bw, 30., |s, _| {
                s.gen_ui.editor = Some(Form::blank());
                s.gen_ui.preset_menu = false;
            })
            .absolute(10., h - 38.),
        );
        list = list.child(
            widgets::secondary("cfg-new-preset", "预设表", bw, 30., |s, _| {
                s.gen_ui.preset_menu = true;
            })
            .absolute(16. + bw, h - 38.),
        );
    }
    list
}
