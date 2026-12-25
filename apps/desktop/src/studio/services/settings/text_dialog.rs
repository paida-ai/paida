//! Text model dialog. Keep the smart switch in view while the fields scroll.
use super::{
    super::Studio,
    model_dialog::{checkbox_chip, checkbox_glyph},
    model_dialog_media::READONLY_TIP,
    state::ModelModalState,
};
use paida_generation::{TextField, chat::ChatProtocol};
use paida_ui::{
    controls::{self, ButtonExt, Style},
    glyph::scaled as icon,
    paint::*,
    tokens::*,
};
use rune::{Cursor, El, TextEdit, TextStyle, Tx, col, row, text_input};

const SMART_HINT: &str = "根据模型 ID、服务地址和 API 格式匹配推荐值。手动修改的字段不再跟随推荐，其他字段继续更新。关闭后保留当前值。";
const CTX_HINT: &str =
    "模型单次请求可以处理的 Token 总数，包含输入和输出。请按供应商公布的上限填写。";
const MAX_HINT: &str =
    "单次回复允许生成的最大 Token 数，不可超过上下文窗口。导演助手还会根据本次请求的预算限制输出。";
const INPUT_HINT: &str = "文本为必选项。其余选项声明模型可接收的文件类型，不会自动上传素材。导演助手目前发送文字和经确认的图片或封面。";
const FEATURES_HINT: &str = "结构化输出支持 JSON Schema。原生联网搜索使用模型内置搜索。对话中系统消息允许中途插入系统指令。工具调用用于导演提案。声明能力不会自动发起操作。";
const LEVEL_HINT: &str =
    "按推理强度从低到高添加。点击名称可修改，按回车确认。导演助手的对话偏好只显示这里列出的等级。";
const MAPPING_HINT: &str = "用 CEL 将 reasoningLevel 映射为请求中的推理字段。返回 JSON 对象。留空按协议处理，未选等级时不附加参数。";

fn draft(s: &mut Studio) -> Option<&mut ModelModalState> {
    s.gen_ui.editor.as_mut()?.model_modal.as_mut()
}

fn heading(key: &'static str, name: &'static str, tip: &'static str, ink: Swatch) -> El {
    let help = controls::action(
        format!("cfg-model-help-{key}"),
        format!("{name}说明"),
        space::LG,
        space::LG,
        move |s: &mut Studio, tx| {
            if let Some(m) = draft(s) {
                m.language.help = if m.language.help == Some(key) {
                    None
                } else {
                    Some(key)
                };
                if m.language.help.is_some() {
                    tx.scroll_into_view("cfg-model-explanation");
                }
            }
        },
    )
    .center()
    .radius(radius::SMALL)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .child(icon("question", font::LEAD, MUTED));
    row()
        .h(space::LG)
        .gap(space::XXS)
        .items_center()
        .shrink_by(0.)
        .child(label(name, font::CONTROL, ink).single_line())
        .child(paida_ui::hint::<Studio>(
            help,
            &format!("cfg-model-help-{key}"),
            tip,
        ))
}

fn explain(m: &ModelModalState, key: &str, tip: &str, w: f32, group: El) -> El {
    if m.language.help != Some(key) {
        return group;
    }
    group.child(
        row()
            .w(w)
            .shrink_by(0.)
            .padding(space::XS)
            .radius(radius::ELEMENT)
            .fill(c(INPUT))
            .child(
                label(tip, font::CAPTION, LESS)
                    .key("cfg-model-explanation")
                    .w((w - space::MD).max(40.))
                    .wrap(),
            ),
    )
}

pub(super) fn smart(m: &ModelModalState, w: f32, managed: bool) -> El {
    let button = controls::switch::<Studio>(
        "cfg-model-smart",
        "智能配置",
        [32., 18.],
        m.language.settings.smart,
        !managed,
        |s, tx| {
            if let Some(modal) = draft(s) {
                modal.toggle_smart();
                tx.blur();
            }
        },
    )
    .hover(c(ROW.hover))
    .press(c(ROW.pressed));
    row()
        .key("cfg-model-smart-row")
        .size(w, metrics::HIT)
        .shrink_by(0.)
        .items_center()
        .gap(space::SM)
        .px(space::MD)
        .child(heading("smart", "智能配置", SMART_HINT, INK))
        .child(paida_ui::hint::<Studio>(
            button,
            "cfg-model-smart",
            if managed { READONLY_TIP } else { SMART_HINT },
        ))
}

fn number_field(
    m: &ModelModalState,
    w: f32,
    is_ctx: bool,
    hint: Option<u64>,
    managed: bool,
    enabled: bool,
) -> El {
    let (key, short, name, tip, edit) = if is_ctx {
        (
            "cfg-model-ctx",
            "context",
            "上下文窗口",
            CTX_HINT,
            &m.context_window_edit,
        )
    } else {
        (
            "cfg-model-max-out",
            "output",
            "最大输出 Token",
            MAX_HINT,
            &m.max_output_edit,
        )
    };
    let placeholder = hint.map(|n| n.to_string()).unwrap_or_default();
    let shown = if edit.text.is_empty() {
        &placeholder
    } else {
        &edit.text
    };
    let content = if managed || !enabled {
        let field = row()
            .key(key)
            .disabled(true)
            .label(format!("{name}  {shown}"))
            .size(w, metrics::HIT)
            .px(space::SM)
            .items_center()
            .radius(radius::ELEMENT)
            .border(space::HAIR, c(EDGE_SOFT))
            .fill(c(INPUT))
            .child(
                label(shown.clone(), font::CONTROL, DISABLED)
                    .single_line()
                    .truncate(),
            );
        paida_ui::hint::<Studio>(
            field,
            key,
            if managed {
                READONLY_TIP
            } else {
                "先填写上下文窗口，再设置最大输出"
            },
        )
    } else {
        row()
            .size(w, metrics::HIT)
            .px(space::SM)
            .items_center()
            .radius(radius::ELEMENT)
            .border(
                space::HAIR,
                c(if edit.focused { FIELD.focus } else { EDGE }),
            )
            .fill(c(PANEL))
            .child(
                text_input(edit, TextStyle::new(font::CONTROL, font::NORMAL))
                    .key(key)
                    .label(name)
                    .on_edit_opt(move |s: &mut Studio| {
                        let state = draft(s)?;
                        if is_ctx {
                            Some(&mut state.context_window_edit)
                        } else {
                            Some(&mut state.max_output_edit)
                        }
                    })
                    .single_line()
                    .color(c(INK))
                    .placeholder(placeholder, c(PLACEHOLDER))
                    .caret(c(BLUE), c(SELECTION))
                    .size(w - space::XL, space::LG),
            )
    };
    let group = col()
        .w(w)
        .shrink_by(0.)
        .gap(space::XXS)
        .child(heading(short, name, tip, LESS));
    explain(m, short, tip, w, group).child(content.shrink_by(0.))
}

fn fixed_text() -> El {
    let field = row()
        .key("cfg-model-text")
        .label("文本，必选")
        .role("checkbox")
        .checked(true)
        .a11y_selected(true)
        .disabled(true)
        .size(100., metrics::HIT)
        .px(space::SM)
        .gap(space::XS)
        .items_center()
        .fill(c(SELECTED))
        .border(space::HAIR, c(EDGE))
        .radius(radius::ELEMENT)
        .child(checkbox_glyph(space::MD, true, false))
        .child(label("文本", font::CONTROL, INK).single_line())
        .child(icon("lock", metrics::LABEL_ICON, MUTED));
    paida_ui::hint::<Studio>(field, "cfg-model-text", "文本是必选输入类型")
}

struct Flag(
    &'static str,
    &'static str,
    TextField,
    bool,
    f32,
    &'static str,
);

fn flags(m: &ModelModalState, w: f32, managed: bool, inputs: bool) -> El {
    let config = &m.language.settings;
    let (group, name, tip, options) = if inputs {
        (
            "inputs",
            "输入类型",
            INPUT_HINT,
            vec![
                Flag(
                    "vision",
                    "图片",
                    TextField::Image,
                    m.supports_vision,
                    78.,
                    "支持图片输入",
                ),
                Flag(
                    "video",
                    "视频",
                    TextField::Video,
                    config.supports_video,
                    78.,
                    "模型可直接接收视频文件",
                ),
                Flag(
                    "pdf",
                    "PDF",
                    TextField::Pdf,
                    config.supports_pdf,
                    76.,
                    "模型可直接接收 PDF 文档",
                ),
            ],
        )
    } else {
        (
            "abilities",
            "模型能力",
            FEATURES_HINT,
            vec![
                Flag(
                    "structured",
                    "结构化输出",
                    TextField::Structured,
                    config.structured_output,
                    120.,
                    "通过 JSON Schema 约束输出",
                ),
                Flag(
                    "web-search",
                    "原生联网搜索",
                    TextField::Search,
                    config.native_search,
                    134.,
                    "模型接口支持内置搜索",
                ),
                Flag(
                    "mid-system",
                    "对话中系统消息",
                    TextField::System,
                    config.mid_system_message,
                    148.,
                    "支持在对话中途插入系统指令",
                ),
                Flag(
                    "tools",
                    "工具调用",
                    TextField::Tools,
                    m.supports_tools,
                    108.,
                    "支持导演助手提出修改建议",
                ),
            ],
        )
    };
    let mut block = explain(
        m,
        group,
        tip,
        w,
        col()
            .w(w)
            .gap(space::XS)
            .shrink_by(0.)
            .child(heading(group, name, tip, LESS)),
    );
    let mut line = row().w(w).gap(space::XS).shrink_by(0.).items_center();
    let mut used = 0.;
    if inputs {
        line = line.child(fixed_text());
        used = 100. + space::XS;
    }
    for Flag(key, label, field, on, width, tooltip) in options {
        if used + width > w {
            block = block.child(line);
            line = row().w(w).gap(space::XS).shrink_by(0.).items_center();
            used = 0.;
        }
        line = line.child(checkbox_chip(
            format!("cfg-model-{key}"),
            label,
            on,
            width,
            managed,
            tooltip,
            move |s, _| {
                if let Some(m) = draft(s) {
                    m.toggle_text_field(field);
                }
            },
        ));
        used += width + space::XS;
    }
    block.child(line)
}

fn level_input(edit: &TextEdit, w: f32) -> El {
    row()
        .w(w)
        .h(metrics::HIT)
        .shrink_by(0.)
        .px(space::XS)
        .items_center()
        .fill(c(PANEL))
        .radius(radius::ELEMENT)
        .border(space::HAIR, c(FIELD.focus))
        .child(
            text_input(edit, TextStyle::new(font::BODY, font::NORMAL))
                .key("cfg-level-input")
                .label("推理等级名称")
                .on_edit_opt(|s: &mut Studio| Some(&mut draft(s)?.language.level_edit))
                .on_submit(|s: &mut Studio, tx: &mut Tx| {
                    if draft(s).is_some_and(|m| m.apply_level()) {
                        tx.focus("cfg-level-add", false);
                    }
                    tx.instant();
                })
                .single_line()
                .placeholder("输入等级", c(PLACEHOLDER))
                .size(w - space::MD, space::LG)
                .color(c(INK))
                .caret(c(BLUE), c(SELECTION)),
        )
}

fn level_chip(index: usize, name: &str, width: f32, managed: bool) -> El {
    let remove_w = if managed { 0. } else { 26. };
    let key = format!("cfg-level-{index}");
    let title = caption(
        name,
        font::BODY,
        font::MEDIUM,
        if managed { MUTED } else { INK },
    )
    .max_w(width - remove_w - space::MD)
    .single_line()
    .truncate_fade();
    let mut chip = row()
        .size(width, metrics::HIT)
        .items_center()
        .radius(radius::ELEMENT)
        .border(space::HAIR, c(EDGE))
        .fill(c(SLOT))
        .shrink_by(0.);
    if managed {
        return chip
            .key(key)
            .label(name)
            .disabled(true)
            .center()
            .child(title);
    }
    let edit = controls::action(
        key.clone(),
        format!("编辑推理等级 {name}"),
        width - remove_w,
        metrics::HIT,
        move |s: &mut Studio, tx| {
            if let Some(m) = draft(s) {
                m.begin_level(index);
            }
            tx.focus("cfg-level-input", true);
        },
    )
    .center()
    .radius(radius::ELEMENT)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .child(title);
    chip = chip.child(paida_ui::hint::<Studio>(
        edit,
        &key,
        &format!("编辑推理等级 {name}"),
    ));
    chip.child(controls::scaled_tool(
        format!("cfg-level-delete-{index}"),
        "close",
        &format!("删除推理等级 {name}"),
        [remove_w, metrics::HIT],
        metrics::LABEL_ICON,
        Style::Plain,
        move |s: &mut Studio, _| {
            if let Some(m) = draft(s) {
                m.delete_level(index);
            }
        },
    ))
}

fn levels(m: &ModelModalState, w: f32, managed: bool) -> El {
    let mut group = explain(
        m,
        "levels",
        LEVEL_HINT,
        w,
        col().w(w).gap(space::XS).shrink_by(0.).child(heading(
            "levels",
            "推理等级（从低到高）",
            LEVEL_HINT,
            LESS,
        )),
    );
    let list = &m.language.settings.reasoning_levels;
    let mut line = row().w(w).gap(space::XS).shrink_by(0.).items_center();
    let mut used = 0.;
    for index in 0..=list.len() {
        let (width, child) = if m.language.level_slot == Some(index) && !managed {
            (130., level_input(&m.language.level_edit, 130.))
        } else if let Some(name) = list.get(index) {
            let width = (name
                .chars()
                .map(|ch| if ch.is_ascii() { 8. } else { 14. })
                .sum::<f32>()
                + 48.)
                .clamp(72., 194.);
            (width, level_chip(index, name, width, managed))
        } else if managed {
            if list.is_empty() {
                return group.child(label("未配置", font::BODY, MUTED));
            }
            break;
        } else {
            let add = controls::scaled_tool(
                "cfg-level-add",
                "plus",
                "添加推理等级",
                [metrics::HIT; 2],
                metrics::TOOL_ICON,
                Style::Plain,
                move |s: &mut Studio, tx| {
                    if let Some(m) = draft(s) {
                        if !m.apply_level() {
                            return;
                        }
                        m.begin_level(m.language.settings.reasoning_levels.len());
                        tx.focus("cfg-level-input", false);
                        tx.scroll_into_view("cfg-level-input");
                    }
                },
            )
            .radius(radius::ELEMENT)
            .border(space::HAIR, c(EDGE));
            (metrics::HIT, add)
        };
        if used + width > w {
            group = group.child(line);
            line = row().w(w).gap(space::XS).shrink_by(0.).items_center();
            used = 0.;
        }
        used += width + space::XS;
        line = line.child(child);
    }
    group.child(line)
}

fn mapping(m: &ModelModalState, w: f32, managed: bool) -> El {
    let edit = &m.language.mapping;
    let placeholder = match m.protocol {
        ChatProtocol::ChatCompletions => r#"{"reasoning_effort": reasoningLevel}"#,
        ChatProtocol::Responses => r#"{"reasoning": {"effort": reasoningLevel}}"#,
        ChatProtocol::AnthropicMessages => r#"{"output_config": {"effort": reasoningLevel}}"#,
    };
    let group = explain(
        m,
        "mapping",
        MAPPING_HINT,
        w,
        col().w(w).gap(space::XS).shrink_by(0.).child(heading(
            "mapping",
            "推理参数映射",
            MAPPING_HINT,
            LESS,
        )),
    );
    let height = metrics::MODEL_MAPPING_HEIGHT;
    let mut area = col()
        .size(w, height)
        .shrink_by(0.)
        .padding(space::SM)
        .radius(radius::ELEMENT)
        .border(
            space::HAIR,
            c(if edit.focused { FIELD.focus } else { EDGE }),
        )
        .fill(c(if managed { INPUT } else { PANEL }));
    let field = if managed {
        label(
            if edit.text.is_empty() {
                "未配置"
            } else {
                &edit.text
            },
            font::BODY,
            MUTED,
        )
        .w(w - space::XL)
        .wrap()
        .disabled(true)
        .key("cfg-reasoning-map")
    } else {
        text_input(edit, TextStyle::new(font::BODY, font::NORMAL).mono())
            .key("cfg-reasoning-map")
            .label("推理参数映射，CEL 表达式")
            .on_edit_opt(|s: &mut Studio| Some(&mut draft(s)?.language.mapping))
            .color(c(INK))
            .caret(c(BLUE), c(SELECTION))
            .placeholder(if edit.focused { placeholder } else { "" }, c(PLACEHOLDER))
            .w(w - space::XL)
            .min_h(height - space::XL)
            .shrink_by(0.)
            .wrap()
    };
    area = area.child(
        col()
            .size(w - space::XL, height - space::XL)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .key("cfg-mapping-scroll")
            .clip_rounded(0.)
            .child(field),
    );
    group.child(area)
}

pub(super) fn text_fields(m: &ModelModalState, w: f32, managed: bool, compact: bool) -> El {
    let (ctx, out) = m.suggested_limits();
    let enabled = ctx.is_some()
        || !m.context_window_edit.text.trim().is_empty()
        || !m.max_output_edit.text.is_empty();
    let toggle = row()
        .key("cfg-model-adv-toggle")
        .label("高级配置")
        .button_role()
        .a11y_selected(m.show_advanced)
        .h(metrics::HIT)
        .shrink_by(0.)
        .items_center()
        .px(space::XS)
        .gap(space::XS)
        .radius(radius::ELEMENT)
        .cursor(Cursor::Pointer)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(icon(
            if m.show_advanced { "drop" } else { "right" },
            metrics::LABEL_ICON,
            INK,
        ))
        .child(label("高级配置", font::CONTROL, INK))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            if let Some(m) = draft(s) {
                m.show_advanced = !m.show_advanced;
                m.language.help = None;
            }
            tx.instant();
        });
    let mut form = col()
        .w(w)
        .gap(space::LG)
        .shrink_by(0.)
        .child(number_field(m, w, true, ctx, managed, true))
        .child(number_field(
            m,
            w,
            false,
            out.map(u64::from),
            managed,
            enabled,
        ))
        .child(row().w(w).child(toggle).shrink_by(0.));
    if m.show_advanced {
        form = form.child(
            col()
                .key("cfg-model-adv-body")
                .w(w)
                .shrink_by(0.)
                .gap(if compact { space::SM } else { space::MD })
                .child(flags(m, w, managed, true))
                .child(flags(m, w, managed, false))
                .child(levels(m, w, managed))
                .child(mapping(m, w, managed)),
        );
    }
    form
}

pub(super) fn smart_help(m: &ModelModalState, w: f32) -> Option<El> {
    (m.language.help == Some("smart")).then(|| {
        label(SMART_HINT, font::CAPTION, LESS)
            .key("cfg-model-explanation")
            .w(w)
            .wrap()
            .shrink_by(0.)
    })
}
