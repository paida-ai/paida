//! Bottom collapsible "高级设置" section tailored per domain:
//! - Text models: custom auth header override only (default matches API format).
//! - Media models: auth header, allowed HTTPS download origins, extra JSON options
//!   (OpenAI/Tela), plus model-less fallback defaults & media capabilities strictly
//!   when Custom / ComfyUI / Tela has no declared models.
use super::super::{Field, Form, Studio, discovery};
use super::editor_protocol::proto_input;
use paida_feature_settings::{AUTH_HEADER_PRESETS, safe_provider_summary, validate_auth_header};
use paida_generation::{Capability, Driver, ProviderKind};
use paida_ui::{controls::ButtonExt, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, Tx, col, el, row};

const READONLY_TIP: &str = "部署配置为只读，请在配置文件中修改后重启拍嗒";

fn change(s: &mut Studio) -> &mut Form {
    s.gen_ui.editor.as_mut().expect("service editor open")
}

fn show_defaults(f: &Form) -> bool {
    f.shows_media_fallback() && (f.profile.driver != Driver::Comfyui || f.show_shared_graph)
}

pub(super) fn render_advanced_collapse(
    f: &Form,
    w: f32,
    managed: bool,
    reg_issue: Option<&str>,
) -> El {
    let summary_hint = match f.domain {
        ProviderKind::Text => "自定义鉴权请求头",
        ProviderKind::Media if show_defaults(f) => "鉴权头、域名白名单、默认规格与能力",
        ProviderKind::Media if f.profile.driver == Driver::Comfyui => "鉴权头与下载白名单",
        ProviderKind::Media => "鉴权头、下载白名单与扩展参数",
    };
    let toggle = row()
        .key("cfg-advanced-toggle")
        .label("高级设置")
        .button_role()
        .a11y_selected(f.show_advanced)
        .size(w, 32.)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .px(6.)
        .gap(6.)
        .items_center()
        .cursor(Cursor::Pointer)
        .child(icon(
            if f.show_advanced { "drop" } else { "right" },
            13.,
            LESS,
        ))
        .child(caption("高级设置", font::BODY, font::MEDIUM, LESS))
        .child(el().grow(1.))
        .child(label(summary_hint, font::DETAIL, MUTED).truncate())
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            change(s).show_advanced = !change(s).show_advanced;
            tx.instant();
        });

    let mut wrap = col()
        .key("cfg-advanced-wrap")
        .w(w)
        .shrink_by(0.)
        .gap(8.)
        .child(toggle);
    if !f.show_advanced {
        return wrap;
    }

    let inner = (w - 28.).max(120.);
    let mut section = col()
        .key("cfg-advanced-section")
        .w(w)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE_SOFT))
        .padding(14.)
        .gap(12.);

    // 1. Custom auth header preset chips + input
    let live_hdr_err = (!f.value(Field::AuthHeader).is_empty())
        .then(|| validate_auth_header(f.value(Field::AuthHeader)).err())
        .flatten();
    let mut hdr_chips = row()
        .key("cfg-proto-hdr-row")
        .w(inner)
        .shrink_by(0.)
        .gap(6.)
        .items_center()
        .child(label(
            "鉴权请求头",
            font::CAPTION,
            if managed { MUTED } else { LESS },
        ));
    for (i, &(_, h, _)) in AUTH_HEADER_PRESETS.iter().enumerate() {
        let on = f.value(Field::AuthHeader).eq_ignore_ascii_case(h)
            || (f.value(Field::AuthHeader).is_empty() && i == 0);
        let chip_w = (h.len() as f32 * 6.5 + 18.).max(60.);
        if managed {
            hdr_chips = hdr_chips.child(
                el().key(format!("header-{i}"))
                    .label(format!("{h}（只读）"))
                    .disabled(true)
                    .a11y_selected(on)
                    .size(chip_w, 24.)
                    .shrink_by(0.)
                    .radius(radius::SMALL)
                    .fill(c(if on { CARD } else { PANEL }))
                    .border(space::HAIR, c(EDGE_SOFT))
                    .center()
                    .child(caption(
                        h,
                        font::DETAIL,
                        if on { font::MEDIUM } else { font::NORMAL },
                        if on { MUTED } else { DISABLED },
                    )),
            );
        } else {
            hdr_chips = hdr_chips.child(
                el().key(format!("header-{i}"))
                    .label(h)
                    .button_role()
                    .a11y_selected(on)
                    .size(chip_w, 24.)
                    .shrink_by(0.)
                    .radius(radius::SMALL)
                    .fill(c(if on { RAIL_ACTIVE } else { PANEL }))
                    .border(space::HAIR, c(if on { EDGE_STRONG } else { EDGE_SOFT }))
                    .hover(c(ROW.hover))
                    .press(c(ROW.pressed))
                    .cursor(Cursor::Pointer)
                    .center()
                    .child(caption(
                        h,
                        font::DETAIL,
                        if on { font::MEDIUM } else { font::NORMAL },
                        if on { INK } else { LESS },
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        change(s).set_auth_header(h);
                        s.maybe_autosave(tx);
                        tx.instant();
                    }),
            );
        }
    }
    section = section
        .child(
            col()
                .w(inner)
                .shrink_by(0.)
                .gap(6.)
                .child(hdr_chips)
                .child(
                    proto_input(
                        managed,
                        f,
                        Field::AuthHeader,
                        "cfg-auth-header",
                        "自定义鉴权请求头（支持 Authorization / x-api-key / api-key / X-*）",
                        "Authorization",
                        inner,
                        32.,
                        live_hdr_err.as_deref(),
                    )
                    .key("cfg-proto-auth-hdr"),
                ),
        );

    if f.domain == ProviderKind::Media {
        // 2. Allowed download origins (media assets from external CDNs)
        section = section.child(
            proto_input(
                managed,
                f,
                Field::Origins,
                "cfg-origins",
                "额外授权下载来源（HTTPS，英文逗号分隔）",
                "默认仅从原服务下载",
                inner,
                32.,
                None,
            )
            .key("cfg-proto-origins"),
        );

        // 3. Extra JSON options for OpenAI-compatible & Tela media endpoints
        if matches!(f.profile.driver, Driver::Openai | Driver::Tela) {
            section = section.child(
                proto_input(
                    managed,
                    f,
                    Field::Extra,
                    "cfg-options",
                    "额外请求参数 JSON（禁止填密钥/模型/提示词）",
                    "{}",
                    inner,
                    32.,
                    None,
                )
                .key("cfg-proto-options"),
            );
        }

        // 4. Model-less fallback specs & capabilities (Custom / ComfyUI / Tela with 0 models only)
        if show_defaults(f) {
            let quarter = ((inner - 24.) / 4.).max(40.);
            section = section
                .child(
                    row()
                        .key("cfg-proto-defaults")
                        .w(inner)
                        .shrink_by(0.)
                        .gap(8.)
                        .child(proto_input(
                            managed,
                            f,
                            Field::Width,
                            "cfg-width",
                            "默认宽",
                            "自动",
                            quarter,
                            32.,
                            None,
                        ))
                        .child(proto_input(
                            managed,
                            f,
                            Field::Height,
                            "cfg-height",
                            "默认高",
                            "自动",
                            quarter,
                            32.,
                            None,
                        ))
                        .child(proto_input(
                            managed,
                            f,
                            Field::Seconds,
                            "cfg-seconds",
                            "秒数",
                            "自动",
                            quarter,
                            32.,
                            None,
                        ))
                        .child(proto_input(
                            managed,
                            f,
                            Field::Limit,
                            "cfg-limit",
                            "参考上限",
                            "默认",
                            quarter,
                            32.,
                            None,
                        )),
                )
                .child(render_capabilities_grid(f, inner, managed));
        }
    }

    // 6. Quiet credential-free summary line
    let status = reg_issue.unwrap_or(&f.status);
    let note = if !status.is_empty() {
        status.to_owned()
    } else if managed {
        format!("服务 ID {} · 仅可在部署配置文件中变更", f.profile.id)
    } else if f.existing || f.profile.plugin.is_some() {
        safe_provider_summary(
            &f.profile.id,
            discovery::to_driver_choice(f.profile.driver),
            f.value(Field::AuthHeader),
            f.profile.plugin.as_ref().map(|p| p.sha256.as_str()),
        )
    } else {
        "仅接入外部生成服务；拍嗒不下载权重或启动推理进程。".into()
    };
    section = section.child(
        label(
            note,
            font::DETAIL,
            if status.is_empty() { MUTED } else { WARNING },
        )
        .key("cfg-footer-note")
        .size(inner, 16.)
        .shrink_by(0.)
        .truncate(),
    );

    wrap = wrap.child(section);
    wrap
}

fn render_capabilities_grid(f: &Form, inner: f32, managed: bool) -> El {
    let disabled = managed;
    let cols = if inner >= 360. { 4 } else { 2 };
    let cw = ((inner - (cols - 1) as f32 * 6.) / cols as f32).max(52.);
    let mut grid = col()
        .key("cfg-cap-grid")
        .w(inner)
        .shrink_by(0.)
        .gap(6.)
        .child(label(
            "默认开放能力（未添加模型列表时生效）",
            font::CAPTION,
            if disabled { MUTED } else { LESS },
        ));
    let caps = Capability::MEDIA;
    let mut r = 0;
    while r * cols < caps.len() {
        let mut line = row()
            .key(format!("cfg-cap-row-{r}"))
            .w(inner)
            .shrink_by(0.)
            .gap(6.);
        for c_idx in 0..cols {
            let i = r * cols + c_idx;
            if let Some(&capa) = caps.get(i) {
                let on = f.profile.capabilities.contains(&capa);
                let key = format!("cap-{i}");
                let checkbox = el()
                    .size(13., 13.)
                    .shrink_by(0.)
                    .radius(3.)
                    .fill(c(if on {
                        if disabled { MUTED } else { INK }
                    } else {
                        PANEL
                    }))
                    .border(
                        space::HAIR,
                        c(if on {
                            if disabled { EDGE_SOFT } else { INK }
                        } else if disabled {
                            EDGE_SOFT
                        } else {
                            EDGE
                        }),
                    )
                    .center()
                    .child(if on {
                        icon("check", 9., if disabled { PANEL } else { ON_PRIMARY })
                    } else {
                        el().size(9., 9.).shrink_by(0.)
                    });
                let chip = row()
                    .key(key.clone())
                    .size(cw, 26.)
                    .shrink_by(0.)
                    .px(8.)
                    .gap(6.)
                    .items_center()
                    .radius(radius::SMALL)
                    .fill(c(if on {
                        if disabled { CARD } else { RAIL_ACTIVE }
                    } else {
                        PANEL
                    }))
                    .border(
                        space::HAIR,
                        c(if on && !disabled {
                            EDGE_STRONG
                        } else {
                            EDGE_SOFT
                        }),
                    )
                    .child(checkbox)
                    .child(
                        caption(
                            capa.label(),
                            font::DETAIL,
                            if on { font::MEDIUM } else { font::NORMAL },
                            if disabled {
                                if on { MUTED } else { DISABLED }
                            } else if on {
                                INK
                            } else {
                                LESS
                            },
                        )
                        .truncate(),
                    );
                if disabled {
                    let ro = chip
                        .label(format!("{}（只读）", capa.label()))
                        .disabled(true)
                        .a11y_selected(on);
                    line = line.child(paida_ui::hint::<Studio>(ro, &key, READONLY_TIP));
                } else {
                    line = line.child(
                        chip.label(capa.label())
                            .button_role()
                            .a11y_selected(on)
                            .hover(c(ROW.hover))
                            .press(c(ROW.pressed))
                            .cursor(Cursor::Pointer)
                            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                                let list = &mut change(s).profile.capabilities;
                                if list.contains(&capa) {
                                    if list.len() > 1 {
                                        list.retain(|c| *c != capa);
                                    }
                                } else {
                                    list.push(capa);
                                }
                                s.maybe_autosave(tx);
                                tx.instant();
                            }),
                    );
                }
            }
        }
        grid = grid.child(line);
        r += 1;
    }
    grid
}
