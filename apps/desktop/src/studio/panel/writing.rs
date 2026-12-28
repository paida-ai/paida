//! Text cards use the same catalog as chat. Writing and handing off are separate actions.
use super::*;
use crate::canvas::TextPaper;
use paida_feature_composer_input::ModelChoice;
use paida_service::{Operation, operations::Text};
use paida_ui::{
    appearance::Elevation,
    controls::{self as kit, Style},
    tokens::{font, metrics, radius, space},
};

const PAPERS: [(&str, TextPaper); 5] = [
    ("默认", TextPaper::Default),
    ("暖黄", TextPaper::Yellow),
    ("浅蓝", TextPaper::Blue),
    ("青绿", TextPaper::Green),
    ("浅红", TextPaper::Red),
];

pub(in crate::studio) fn paper(choice: TextPaper) -> tone::Swatch {
    match choice {
        TextPaper::Default => tone::CANVAS_CARD,
        TextPaper::Yellow => tone::STICKY,
        TextPaper::Blue => tone::ACCENT_SOFT,
        TextPaper::Green => tone::SUCCESS_BG,
        TextPaper::Red => tone::DANGER_BG,
    }
}

pub(super) fn toolbar(s: &Studio, n: &Node, x: f32, y: f32) -> El {
    let bar = row()
        .key("shot-tools")
        .size(metrics::WRITING_BAR, metrics::COMMAND)
        .absolute(x, y)
        .padding(space::XXS)
        .items_center()
        .gap(space::XXS)
        .radius(radius::MENU)
        .fill(c(tone::SURF))
        .border(space::HAIR, c(tone::EDGE_SOFT))
        .elevation(tone::BUTTON_SHADOW)
        .child(
            kit::action(
                "node-paper",
                "背景色",
                72.,
                metrics::HIT,
                |s: &mut Studio, _| {
                    s.draft.toggle_popover(NodePopover::Paper);
                },
            )
            .a11y_selected(s.draft.popover == Some(NodePopover::Paper))
            .radius(radius::ELEMENT)
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .child(
                row()
                    .size(72., metrics::HIT)
                    .center()
                    .gap(space::XXS)
                    .child(
                        el().size(font::SECTION, font::SECTION)
                            .radius(radius::CHIP)
                            .fill(c(paper(n.paper)))
                            .border(space::HAIR, c(tone::EDGE)),
                    )
                    .child(label("背景色", font::BODY, tone::INK)),
            ),
        )
        .child(el().size(space::HAIR, space::SM).fill(c(tone::EDGE)))
        .child(expand("text-expand", false, metrics::HIT));
    bar.child(download(s, metrics::HIT))
}
pub(super) fn download(s: &Studio, size: f32) -> El {
    let text = s.draft.input.text.clone();
    kit::scaled_tool(
        "download",
        "save-file",
        "导出文本文件",
        [size; 2],
        font::SECTION,
        if text.is_empty() {
            Style::Disabled
        } else {
            Style::Plain
        },
        move |_: &mut Studio, tx| {
            let contents = text.clone();
            let options = FileDialogOptions {
                title: "导出文本文件".into(),
                ..Default::default()
            };
            tx.save_file(options, move |s: &mut Studio, result, tx| {
                use std::io::Write;
                let message = match result {
                    Ok(Some(mut path)) => {
                        if path.extension().is_none() {
                            path.set_extension("txt");
                        }
                        match std::fs::File::create_new(&path)
                            .and_then(|mut out| out.write_all(contents.as_bytes()))
                        {
                            Ok(()) => "文本已导出".to_owned(),
                            Err(e) => format!("未导出文本：{e}"),
                        }
                    }
                    Ok(None) => return,
                    Err(e) => format!("未导出文本：{e}"),
                };
                s.session.jobs.note(message);
                tx.instant();
            });
        },
    )
}

pub(super) fn expand(key: &'static str, expanded: bool, size: f32) -> El {
    kit::scaled_tool(
        key,
        if expanded {
            "float-hide"
        } else {
            "float-expand"
        },
        if expanded {
            "收起编辑器"
        } else {
            "展开编辑器"
        },
        [size; 2],
        if size < metrics::HIT {
            font::CONTROL
        } else {
            font::SECTION
        },
        Style::Plain,
        move |s: &mut Studio, tx| {
            if key == "text-expand"
                && s.shell.enabled
                && let Some(id) = s.draft.owner
            {
                s.edit_text_card(id, true, tx);
                return;
            }
            s.draft.expanded = !expanded;
            s.draft.close_popover();
            tx.focus("node-prompt", false);
        },
    )
}

pub(super) fn paper_menu(n: &Node, x: f32, y: f32) -> El {
    let node_id = n.id;
    let mut menu = row()
        .key("node-paper-menu")
        .role("menu")
        .label("背景色")
        .absolute(x, y)
        .size(192., 48.)
        .radius(radius::MENU)
        .elevation(tone::POPOVER_SHADOW)
        .fill(c(tone::MENU))
        .border(space::HAIR, c(tone::EDGE))
        .center()
        .gap(space::XXS);
    for (i, (name, color)) in PAPERS.into_iter().enumerate() {
        let key = format!("node-paper-{i}");
        let selected = n.paper == color;
        let mut btn = kit::action(
            &key,
            name,
            metrics::HIT,
            metrics::HIT,
            move |s: &mut Studio, _| {
                s.draft.close_popover();
                if !selected {
                    s.edit(Operation::Text(Text {
                        shot: None,
                        node_id,
                        title: None,
                        prompt: None,
                        asset_role: None,
                        paper: Some(color),
                        tag: None,
                        ..Default::default()
                    }));
                }
            },
        )
        .center()
        .a11y_selected(selected)
        .radius(radius::ELEMENT)
        .border(space::HAIR, c(tone::EDGE_STRONG))
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .fill(c(paper(color)));
        if selected {
            btn = btn.child(paida_ui::glyph::scaled("check", font::SECTION, tone::INK));
        }
        menu = menu.child(paida_ui::hint::<Studio>(btn, &key, name));
    }
    menu
}

pub(super) fn bottom(s: &Studio, n: &Node, pw: f32, ph: f32, stop_in_panel: bool, panel: El) -> El {
    use crate::studio::services::SettingsSection;
    let id = n.id;
    let (models, selected) = s.writing_models(id);
    let model = models.get(selected);
    let label_text = model.map_or("配置文本模型", ModelChoice::display_model);
    let open = s.draft.popover == Some(NodePopover::Model);
    let configured = model.is_some();
    let drama = s.drama_canvas();
    let y = ph
        - if drama {
            metrics::HIT + super::drama::gap(ph)
        } else if ph >= 180. {
            48.
        } else {
            40.
        };
    let (x, panel) = if drama {
        (
            space::MD + 68.,
            panel.child(super::drama::reference_tools(s, id).absolute(space::MD, y)),
        )
    } else {
        (space::MD, panel)
    };
    let controls = if s.separate_instruction(n) { 3. } else { 2. };
    let width = (paida_ui::tabs::measure(label_text) + space::XXL + space::XS).clamp(
        88.,
        (pw - controls * metrics::COMMAND - space::MD - x).max(88.),
    );
    let level = model
        .and_then(|m| s.writing_level(id, m))
        .map(str::to_owned);
    let title = s.text_model_tooltip("切换文本模型", model, level.as_deref(), label_text);
    let picker = kit::action(
        "pick-provider",
        &title,
        width,
        metrics::HIT,
        move |s: &mut Studio, _| {
            if configured {
                s.draft.toggle_popover(NodePopover::Model);
            } else {
                s.open_settings(SettingsSection::TextModels);
            }
        },
    )
    .radius(radius::ELEMENT)
    .hover(c(tone::ROW.hover))
    .press(c(tone::ROW.pressed))
    .a11y_selected(open)
    .child(
        row()
            .size(width, metrics::HIT)
            .px(space::XS)
            .items_center()
            .gap(space::XXS)
            .child(
                label(label_text, font::BODY, tone::INK)
                    .max_w(width - space::XXL)
                    .single_line()
                    .truncate_fade(),
            )
            .child(paida_ui::glyph::scaled(
                if open { "up" } else { "drop" },
                font::CAPTION,
                tone::LESS,
            )),
    );
    let model_key = model.map(|m| (m.service_id.clone(), m.model_id.clone(), level));
    if s.separate_instruction(n) {
        let panel =
            panel.child(paida_ui::hint::<Studio>(picker, "pick-provider", &title).absolute(x, y));
        return super::text_card::buttons(s, n, pw, y, model_key, stop_in_panel, panel);
    }
    let enabled = !s.draft.input.text.trim().is_empty() && !s.session.director_busy();
    let tip = if s.session.director_busy() {
        "请等待当前回复完成"
    } else if enabled {
        "将文本与相连参考加入导演助手草稿"
    } else {
        "请先输入文本"
    };
    let submit = kit::tool(
        "node-to-director",
        "send",
        tip,
        metrics::HIT,
        metrics::HIT,
        if enabled {
            Style::Plain
        } else {
            Style::Disabled
        },
        move |s: &mut Studio, tx| {
            s.draft.expanded = false;
            s.start_writing_chat(id, model_key.clone(), tx);
        },
    )
    .fill(c(if enabled {
        tone::ACCENT_ACTIVE
    } else {
        tone::OUTLINE
    }))
    .radius(radius::TILE);
    panel
        .child(paida_ui::hint::<Studio>(picker, "pick-provider", &title).absolute(x, y))
        .child(submit.absolute(pw - 48., y))
}

#[cfg(test)]
mod tests;
