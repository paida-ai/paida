//! Inline provider template picker rendered inside the right pane of
//! `providers-split-card`. Zero credentials, zero network calls, zero auto-exec.
use super::super::Studio;
use super::state::TemplateChoice;
use paida_feature_settings::{CHAT_PRESETS, chat_protocol_short_label};
use paida_generation::{Driver, PROVIDER_PRESETS, ProviderKind};
use paida_ui::{
    controls::ButtonExt,
    glyph::icon,
    paint::*,
    provider_logo::{ProviderBrand, logo as brand_logo},
    tokens::*,
};
use rune::{Cursor, El, Tx, col, el, row};

fn media_preset_icon(driver: Driver, id: &str) -> &'static str {
    match driver {
        Driver::Comfyui => "cubes",
        Driver::Tela => "model",
        Driver::Plugin => "toolkit",
        _ if id.contains("video") || id.contains("kling") || id.contains("veo") => "video",
        _ => "image",
    }
}

fn template_card(
    key: String,
    lead: El,
    name: &'static str,
    subtitle: String,
    tip: &'static str,
    card_w: f32,
    on_click: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    // 24 (px) + 32 (tile) + 10 (gap) + 10 (gap) + 14 (chevron) = 90
    let text_w = (card_w - 90.).max(40.);
    let card = row()
        .key(key.clone())
        .label(format!("{name}，{subtitle}"))
        .button_role()
        .size(card_w, 60.)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE_SOFT))
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .px(12.)
        .gap(10.)
        .items_center()
        .cursor(Cursor::Pointer)
        .child(
            el().size(32., 32.)
                .shrink_by(0.)
                .radius(radius::ELEMENT)
                .fill(c(PANEL))
                .border(space::HAIR, c(EDGE_SOFT))
                .center()
                .child(lead),
        )
        .child(
            col()
                .w(text_w)
                .shrink_by(0.)
                .gap(2.)
                .child(
                    caption(name, font::BODY, font::MEDIUM, INK)
                        .size(text_w, 18.)
                        .truncate(),
                )
                .child(
                    label(subtitle, font::CAPTION, MUTED)
                        .size(text_w, 16.)
                        .truncate(),
                ),
        )
        .child(el().grow(1.))
        .child(icon("right", 14., DIM))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            on_click(s, tx);
            tx.instant();
        });
    paida_ui::hint::<Studio>(card, &key, tip)
}

fn two_col_section(group: &'static str, inner_w: f32, cards: Vec<El>) -> El {
    let card_w = ((inner_w - 8.) * 0.5).max(120.);
    let mut section = col()
        .w(inner_w)
        .shrink_by(0.)
        .gap(8.)
        .child(caption(group, font::BODY, font::MEDIUM, LESS).h(18.));
    let mut iter = cards.into_iter();
    let mut row_idx = 0usize;
    while let Some(first) = iter.next() {
        let mut line = row()
            .key(format!("template-row-{group}-{row_idx}"))
            .w(inner_w)
            .shrink_by(0.)
            .gap(8.)
            .child(first);
        if let Some(second) = iter.next() {
            line = line.child(second);
        } else {
            line = line.child(el().size(card_w, 60.).shrink_by(0.));
        }
        section = section.child(line);
        row_idx += 1;
    }
    section
}

pub(super) fn inline_picker(
    kind: ProviderKind,
    w: f32,
    h: f32,
    pad: f32,
    compact: bool,
) -> El {
    let inner = (w - pad * 2.).max(180.);
    let card_w = ((inner - 8.) * 0.5).max(120.);

    let back_btn = paida_ui::hint::<Studio>(
        el().key("template-back")
            .label("返回供应商详情")
            .button_role()
            .size(24., 24.)
            .shrink_by(0.)
            .radius(radius::SMALL)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .cursor(Cursor::Pointer)
            .center()
            .child(icon("back", 14., LESS))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                s.gen_ui.picking_template = false;
                tx.instant();
            }),
        "template-back",
        "返回供应商详情",
    );

    let title_text = match kind {
        ProviderKind::Text => "添加文本模型供应商",
        ProviderKind::Media => "添加媒体模型供应商",
    };

    let header = row()
        .w(inner)
        .h(32.)
        .shrink_by(0.)
        .items_center()
        .gap(8.)
        .child(back_btn)
        .child(caption(title_text, font::SECTION, font::BOLD, INK));

    let body_top = pad + 32. + if compact { 8. } else { 14. };
    let scroll_h = (h - body_top).max(120.);
    let mut scroll = col()
        .key("template-picker-scroll")
        .size(inner, scroll_h)
        .absolute(pad, body_top)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .gap(16.)
        .child(
            label("仅预填接口地址与默认协议，不含密钥", font::CAPTION, LESS)
                .size(inner, 18.)
                .shrink_by(0.)
                .truncate(),
        );

    match kind {
        ProviderKind::Text => {
            let chat_cards: Vec<El> = CHAT_PRESETS
                .iter()
                .filter(|preset| preset.id != "custom-chat")
                .map(|preset| {
                    let id = preset.id;
                    let key = format!("cfg-add-chat-preset-{id}");
                    let subtitle = format!("{} 协议", chat_protocol_short_label(preset.protocol));
                    let lead = ProviderBrand::from_preset_id(id)
                        .map(|brand| brand_logo(brand, 18.))
                        .unwrap_or_else(|| icon("bubble", 16., SECONDARY));
                    template_card(
                        key,
                        lead,
                        preset.name,
                        subtitle,
                        preset.note,
                        card_w,
                        move |s, tx| {
                            s.select_template(TemplateChoice::ChatPreset(id), tx);
                        },
                    )
                })
                .collect();
            let custom_cards = vec![template_card(
                "cfg-add-blank".into(),
                icon("add", 16., SECONDARY),
                "空白自定义供应商",
                "手动填写 Base URL、API 格式与 API Key".into(),
                "从空白表单手动填写对话服务地址、协议与模型",
                card_w,
                |s, tx| {
                    s.select_template(TemplateChoice::Blank(ProviderKind::Text), tx);
                },
            )];
            scroll = scroll
                .child(two_col_section("对话供应商预设", inner, chat_cards))
                .child(two_col_section("自定义", inner, custom_cards));
        }
        ProviderKind::Media => {
            let media_cards: Vec<El> = PROVIDER_PRESETS
                .iter()
                .map(|preset| {
                    let id = preset.id;
                    let key = format!("cfg-add-preset-{id}");
                    let ic = media_preset_icon(preset.driver, id);
                    let lead = ProviderBrand::from_preset_id(id)
                        .map(|brand| brand_logo(brand, 18.))
                        .unwrap_or_else(|| icon(ic, 16., SECONDARY));
                    template_card(
                        key,
                        lead,
                        preset.name,
                        preset.driver.label().to_owned(),
                        if preset.driver == Driver::Comfyui {
                            "连接服务后添加模型，在模型里配置工作流和参数"
                        } else {
                            preset.note
                        },
                        card_w,
                        move |s, tx| {
                            s.select_template(TemplateChoice::MediaPreset(id), tx);
                        },
                    )
                })
                .collect();
            let custom_cards = vec![
                template_card(
                    "cfg-add-blank".into(),
                    icon("add", 16., SECONDARY),
                    "空白自定义服务",
                    "手动填写地址、接入方式与媒体模型".into(),
                    "从空白表单手动填写 Base URL、接入方式与模型列表",
                    card_w,
                    |s, tx| {
                        s.select_template(TemplateChoice::Blank(ProviderKind::Media), tx);
                    },
                ),
                template_card(
                    "cfg-import-plugin-new".into(),
                    icon("import", 16., SECONDARY),
                    "导入 JS 插件…",
                    "受限脚本，先预览权限与 SHA-256 再确认".into(),
                    "导入受限 JS 插件（≤128 KiB），先预览名称、权限与 SHA-256 摘要，需确认后应用，不自动联网",
                    card_w,
                    |s, tx| {
                        s.gen_ui.picking_template = false;
                        s.import_plugin_script(false, tx);
                    },
                ),
            ];
            scroll = scroll
                .child(two_col_section("图像与视频预设", inner, media_cards))
                .child(two_col_section("自定义与插件", inner, custom_cards));
        }
    }

    scroll = scroll.child(el().size(inner, 88.).shrink_by(0.));

    el().key("provider-template-picker")
        .size(w, h)
        .child(header.absolute(pad, pad))
        .child(scroll)
}
