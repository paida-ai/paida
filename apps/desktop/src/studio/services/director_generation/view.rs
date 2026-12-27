//! Optional per-proposal settings and local cost preview.
use super::{
    Dialog, GenerationReview, Menu, Parameter, Studio, generation_destination, generation_sources,
    shot_ui,
};
use crate::studio::tasks::sanitize_text;
use paida_core::director::GenerationSource;
use paida_ui::{
    controls::{self, Style},
    glyph::icon,
    paint::{c, caption, label},
    tokens::*,
};
use rune::{Cursor, El, ScrollSpec, SurfaceFit, TextStyle, col, el, row, text_input};

fn option_button(key: &str, title: &str, text: &str, w: f32, menu: Menu) -> El {
    controls::action(
        key,
        format!("选择{title}，当前为{text}"),
        w,
        56.,
        move |s: &mut Studio, tx| {
            if let Some(dialog) = s.gen_ui.generation.as_mut() {
                dialog.menu = Some(menu);
            }
            tx.blur();
        },
    )
    .radius(radius::CONTROL)
    .fill(c(SURF))
    .hover_fill(c(ROW.hover))
    .press_fill(c(ROW.pressed))
    .child(label(title, font::CAPTION, LESS).absolute(space::SM, space::XS))
    .child(
        caption(text, font::CONTROL, font::MEDIUM, INK)
            .max_w(w - 2. * space::XL)
            .single_line()
            .truncate_fade()
            .absolute(space::SM, 27.),
    )
    .child(icon("drop", font::CONTROL, SECONDARY).absolute(w - space::XXL, 21.))
}

fn provider_controls(dialog: &Dialog, w: f32) -> El {
    let current = dialog.provider();
    let name = dialog
        .review
        .as_ref()
        .map(|r| r.service_name.as_str())
        .or_else(|| current.map(|p| p.name.as_str()))
        .unwrap_or("选择生成服务");
    let model = dialog
        .model
        .as_deref()
        .map(|id| {
            current
                .and_then(|p| p.models.iter().find(|m| m.0 == id))
                .map(|m| m.1.as_str())
                .filter(|label| !label.is_empty())
                .unwrap_or(id)
        })
        .unwrap_or(if current.is_some() {
            "服务默认模型"
        } else {
            "请先选择服务"
        });
    let half = (w - space::SM) * 0.5;
    row()
        .size(w, 56.)
        .gap(space::SM)
        .shrink_by(0.)
        .child(option_button(
            "director-generation-service",
            "服务",
            name,
            half,
            Menu::Services,
        ))
        .child(option_button(
            "director-generation-model",
            "模型",
            model,
            half,
            Menu::Models,
        ))
}

fn picker(dialog: &Dialog, menu: Menu, width: f32, height: f32) -> El {
    let (heading, key_part, rows, selected) = match menu {
        Menu::Services => (
            "选择生成服务",
            "service",
            dialog
                .providers
                .iter()
                .map(|p| (p.id.clone(), p.name.clone()))
                .collect(),
            dialog.service.clone(),
        ),
        Menu::Models => (
            "选择模型",
            "model",
            dialog
                .provider()
                .map_or_else(Vec::new, |p| p.models.clone()),
            dialog.model.clone(),
        ),
        Menu::Parameter(field) => (
            field.title(),
            field.key(),
            field.choices(dialog),
            Some(field.value(&dialog.parameters)),
        ),
    };
    let inner = width - 2. * space::XL;
    let mut list = col()
        .key("director-generation-choices")
        .size(inner, height - 144.)
        .gap(space::XXS)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::CONTROL)
        .absolute(space::XL, 68.);
    if rows.is_empty() {
        let reason = if menu == Menu::Models && dialog.service.is_none() {
            "请先返回选择生成服务。"
        } else {
            "没有兼容的选项。请在「设置 · 媒体模型」中配置服务或模型。"
        };
        list = list.child(label(reason, font::BODY, SECONDARY).max_w(inner).wrap());
    }
    for (i, (id, name)) in rows.into_iter().enumerate() {
        let checked = selected.as_ref() == Some(&id);
        let text = if name.is_empty() {
            id.clone()
        } else if name == id || menu != Menu::Models {
            name
        } else {
            format!("{name} · {id}")
        };
        let key = format!("director-generation-{key_part}-{i}");
        let item = controls::action(
            key,
            &text,
            inner,
            metrics::COMMAND,
            move |s: &mut Studio, tx| {
                if let Some(dialog) = s.gen_ui.generation.as_mut() {
                    dialog.choose(menu, id.clone(), &mut s.session);
                }
                tx.focus("director-generation-recheck", true);
            },
        )
        .a11y_selected(checked)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(if checked { ACCENT_SOFT } else { PAPER }))
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .child(
            caption(
                text,
                font::BODY,
                font::MEDIUM,
                if checked { BLUE } else { INK },
            )
            .max_w(inner - space::XL * 2.)
            .single_line()
            .truncate_fade()
            .absolute(space::SM, space::SM),
        );
        list = list.child(if checked {
            item.child(icon("check", font::CONTROL, BLUE).absolute(inner - space::XXL, space::SM))
        } else {
            item
        });
    }
    el().key("director-generation-picker")
        .role("dialog")
        .label(heading)
        .size(width, height)
        .radius(radius::PANEL)
        .fill(c(PANEL))
        .child(caption(heading, font::TITLE, font::BOLD, INK).absolute(space::XL, space::LG))
        .child(list)
        .child(
            controls::button(
                "director-generation-picker-back",
                "返回生成参数",
                108.,
                metrics::ROW,
                false,
                true,
                |s: &mut Studio, _| {
                    if let Some(dialog) = s.gen_ui.generation.as_mut() {
                        dialog.menu = None;
                    }
                },
            )
            .absolute(width - 108. - space::XL, height - metrics::ROW - space::LG),
        )
}

fn source_tile(s: &Studio, source: &GenerationSource) -> El {
    let mut tile = el()
        .size(58., 38.)
        .radius(radius::SMALL)
        .fill(c(SURF))
        .center();
    if let Some(node) = s.board.get(source.node_id) {
        let path = match source.kind.as_str() {
            "stage3d" => node.stage.as_ref().and_then(|st| st.poster.clone()),
            "image" => node.image.clone(),
            "video" => node
                .roll
                .main()
                .filter(|c| Some(c.id) == source.take_id)
                .map(|c| c.poster()),
            _ => None,
        };
        if let Some(path) = path {
            let picture = s.source_picture(&path, 160.);
            tile = tile
                .clip_rounded(radius::SMALL)
                .pixels_fit(picture.pixels(), SurfaceFit::Fit);
        } else {
            tile = tile.child(icon(
                if source.kind == "audio" {
                    "volume"
                } else {
                    "text"
                },
                font::SECTION,
                LESS,
            ));
        }
    }
    tile
}

fn parameter_controls(s: &Studio, d: &Dialog, width: f32) -> El {
    if let Some((profile, model, cap)) = d.shot_context(&s.session.services) {
        let info = d.counts().spec(profile, model, cap).map_or_else(
            || "当前模型不支持这组素材".into(),
            |spec| shot_ui::compact(&d.shot_values(), &spec),
        );
        let mode = d
            .preview
            .video_mode
            .map(|v| v.label())
            .unwrap_or(cap.label());
        return controls::action(
            "director-generation-parameters",
            "镜头参数",
            width,
            56.,
            |s: &mut Studio, tx| {
                if let Some(d) = &mut s.gen_ui.generation {
                    d.parameters_open = true;
                }
                tx.blur();
            },
        )
        .radius(radius::CONTROL)
        .shrink_by(0.)
        .fill(c(SURF))
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .child(
            label(format!("{mode} · 镜头参数"), font::CAPTION, LESS).absolute(space::SM, space::XS),
        )
        .child(
            caption(info, font::CONTROL, font::MEDIUM, INK)
                .max_w(width - 2. * space::XL)
                .single_line()
                .truncate_fade()
                .absolute(space::SM, 27.),
        )
        .child(icon("drop", font::CONTROL, SECONDARY).absolute(width - space::XXL, 21.));
    }
    let mut fields = vec![Parameter::Ratio, Parameter::Resolution];
    if d.preview.kind == "video" {
        fields.push(Parameter::Seconds);
        if d.parameters.generate_audio.is_some()
            || d.constraints
                .as_ref()
                .is_some_and(|options| options.supports_audio_toggle)
        {
            fields.push(Parameter::Audio);
        }
    }
    let size = (width + space::XS) / fields.len() as f32 - space::XS;
    let mut options = row().size(width, 56.).gap(space::XS).shrink_by(0.);
    for field in fields {
        let value = field.value(&d.parameters);
        let title = if value != field.value(&d.original) {
            format!("{} · 已改", field.title())
        } else {
            field.title().to_string()
        };
        options = options.child(option_button(
            &format!("director-generation-{}", field.key()),
            &title,
            &field.label(&value),
            size,
            Menu::Parameter(field),
        ));
    }
    options
}

fn parameters(r: &GenerationReview) -> String {
    let estimate = &r.estimate;
    if let Some(plan) = estimate.workflow.as_ref() {
        return shot_ui::plan_lines(plan).join("\n");
    }
    let mut labels = vec![estimate.capability.label().to_string()];
    if let Some(ratio) = &estimate.aspect_ratio {
        labels.push(ratio.clone());
    }
    if let Some(resolution) = &estimate.resolution {
        labels.push(resolution.clone());
    }
    if let Some(size) = estimate.size {
        labels.push(format!("{} × {}", size.width, size.height));
    } else if estimate.aspect_ratio.is_none() && estimate.resolution.is_none() {
        labels.push("默认画幅".into());
    }
    if estimate.capability.video() {
        labels.push(
            estimate
                .seconds
                .map_or_else(|| "默认时长".into(), |d| format!("{d} 秒")),
        );
        labels.push(
            match estimate.generate_audio {
                Some(true) => "有声",
                Some(false) => "静音",
                None => "默认音频",
            }
            .into(),
        );
    }
    labels.join("  ·  ")
}

fn body(s: &Studio, dialog: &Dialog, w: f32, h: f32) -> El {
    let preview = &dialog.preview;
    let compact = h < 400.;
    let prompt_h = if compact { 62. } else { 70. };
    let reviewed = dialog
        .review
        .as_ref()
        .filter(|_| dialog.stale(s).is_none() && dialog.conflict().is_none());
    let inner = w - space::XS;
    let mut body = col()
        .key("director-generation-body")
        .size(w, h)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .gap(if compact { space::XS } else { space::SM })
        .clip_rounded(radius::ELEMENT)
        .child(provider_controls(dialog, inner))
        .child(parameter_controls(s, dialog, inner));
    if let Some(r) = reviewed {
        body = body.child(
            label(parameters(r), font::BODY, SECONDARY)
                .max_w(inner)
                .wrap()
                .shrink_by(0.),
        );
    }
    let input = text_input(&dialog.prompt, TextStyle::new(font::CONTROL, font::NORMAL))
        .key("director-generation-prompt")
        .label("本次生成提示词")
        .wrap()
        .return_inserts_newline(true)
        .color(c(INK))
        .caret(c(BLUE), c(SELECTION))
        .placeholder("描述本次生成要求", c(PLACEHOLDER))
        .on_edit_opt(|s: &mut Studio| {
            s.gen_ui.generation.as_mut().map(|d| {
                d.error = None;
                &mut d.prompt
            })
        })
        .size(inner - space::XL, prompt_h - 2. * space::XS)
        .absolute(space::SM, space::XS);
    body = body
        .child(caption("提示词 · 仅修改本次请求", font::BODY, font::MEDIUM, INK).shrink_by(0.))
        .child(
            el().size(inner, prompt_h)
                .radius(radius::CONTROL)
                .fill(c(SURF))
                .border(
                    space::HAIR,
                    c(if dialog.prompt.focused {
                        FIELD.active
                    } else {
                        EDGE_SOFT
                    }),
                )
                .cursor(Cursor::Text)
                .shrink_by(0.)
                .child(input),
        );
    let scope = if preview.sources.is_empty() {
        "仅发送提示词与生成参数".to_string()
    } else {
        format!(
            "将发送 {} 张图片、{} 段视频、{} 段音频、{} 条正文",
            preview.reference_ids.len(),
            preview.video_reference_ids.len(),
            preview.audio_reference_ids.len(),
            preview.text_reference_ids.len()
        )
    };
    body = body.child(caption(scope, font::BODY, font::MEDIUM, INK).shrink_by(0.));
    for (index, summary) in generation_sources(preview).into_iter().enumerate() {
        let mut line = row()
            .key(format!("director-generation-source-{index}"))
            .label(&summary)
            .w(inner)
            .gap(space::SM)
            .items_center()
            .shrink_by(0.);
        if let Some(src) = reviewed.and_then(|r| r.preview.sources.get(index)) {
            line = line.child(source_tile(s, src));
        }
        body = body.child(
            line.child(
                label(summary, font::BODY, SECONDARY)
                    .max_w(inner - 76.)
                    .wrap()
                    .shrink_by(0.),
            ),
        );
    }
    if !preview.video_reference_ids.is_empty() {
        body = body.child(
            label(
                "动作视频只发送画面，音轨仅来自单独指定的参考音频。",
                font::CAPTION,
                LESS,
            )
            .max_w(inner)
            .wrap()
            .shrink_by(0.),
        );
    }
    if preview.sources.iter().any(|v| {
        preview.reference_ids.contains(&v.node_id) && matches!(v.kind.as_str(), "video" | "stage3d")
    }) {
        body = body.child(
            label(
                "作为图片引用的预演或 3D 导演台只发送封面，场景文件仍在本机。",
                font::CAPTION,
                LESS,
            )
            .max_w(inner)
            .wrap()
            .shrink_by(0.),
        );
    }
    if let Some(r) = reviewed {
        body = body
            .child(
                controls::action(
                    "director-generation-wire-heading",
                    "查看完整提示词",
                    inner,
                    metrics::HIT,
                    |s: &mut Studio, tx| {
                        if let Some(d) = s.gen_ui.generation.as_mut() {
                            d.wire_open = true;
                        }
                        tx.focus("director-wire-back", true);
                        tx.instant();
                    },
                )
                .radius(radius::ELEMENT)
                .hover_fill(c(ROW.hover))
                .press_fill(c(ROW.pressed))
                .child(
                    row()
                        .size(inner, metrics::HIT)
                        .items_center()
                        .child(caption("外发提示词全文", font::BODY, font::MEDIUM, INK))
                        .child(el().grow(1.))
                        .child(label(
                            format!("展开查看 · {} 字", r.wire_prompt.chars().count()),
                            font::CAPTION,
                            BLUE,
                        )),
                )
                .shrink_by(0.),
            )
            .child(
                label(&r.wire_prompt, font::BODY, SECONDARY)
                    .key("director-generation-wire")
                    .w(inner)
                    .wrap_anywhere()
                    .shrink_by(0.),
            );
        if let Some(detail) = r
            .estimate
            .estimate
            .as_ref()
            .and_then(|e| e.detail.as_deref())
            && !detail.trim().is_empty()
        {
            let note = format!("计费依据 · {}", sanitize_text(detail));
            body = body.child(
                label(note, font::BODY, SECONDARY)
                    .max_w(inner)
                    .wrap()
                    .shrink_by(0.),
            );
        }
    }
    body.child(el().size(inner, space::XS).shrink_by(0.))
}

fn scroll_hint() -> El {
    controls::action(
        "director-generation-scroll",
        "向下滚动核对素材与外发正文",
        172.,
        metrics::HIT,
        |_: &mut Studio, tx| {
            tx.blur();
            // Centre the heading so the first lines are visible even when
            // the heading was already at the bottom edge of a short window.
            tx.scroll_center("director-generation-wire-heading");
            tx.instant();
        },
    )
    .radius(radius::CONTROL)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .center()
    .child(
        row()
            .items_center()
            .gap(space::XXS)
            .child(label("向下滚动核对素材和正文", font::CAPTION, BLUE))
            .child(icon("drop", font::CAPTION, BLUE)),
    )
}

fn footer(s: &Studio, d: &Dialog, w: f32) -> El {
    let stale = d.stale(s);
    let conflict = d.conflict();
    let reviewed = d
        .review
        .as_ref()
        .filter(|_| stale.is_none() && conflict.is_none());
    let unknown = reviewed.is_some_and(Dialog::unknown_cost);
    let invalid = d.error.as_deref().or(stale).or(conflict.as_deref());
    let note = if let Some(err) = invalid {
        err.to_owned()
    } else if let Some(plan) = reviewed {
        let fee = plan
            .estimate
            .estimate
            .as_ref()
            .filter(|_| !unknown)
            .map_or_else(
                || "费用未知，服务商未提供报价".to_owned(),
                |q| format!("预估 {} {}", q.amount, q.unit),
            );
        format!("{fee}  ·  由服务商实际计费，停止接收仍可能产生费用")
    } else {
        "生成时将检查参数和费用，外部服务可能计费。".to_string()
    };
    let warning = if invalid.is_some() {
        DANGER
    } else if unknown {
        WARNING
    } else {
        SECONDARY
    };
    let key = d.key.clone();
    let ready = !d.prompt.is_composing()
        && d.error.is_none()
        && conflict.is_none()
        && !d.context_changed(&s.session);
    el().size(w, 98.)
        .child(el().size(w, space::HAIR).fill(c(EDGE_SOFT)))
        .child(
            label(&note, font::BODY, warning)
                .key("director-generation-cost")
                .label(&note)
                .max_w(w)
                .max_lines(2)
                .wrap()
                .absolute(0., space::SM),
        )
        .child(
            controls::button(
                "director-generation-cancel",
                "返回提案",
                96.,
                metrics::ROW,
                false,
                true,
                |s: &mut Studio, _| s.close_service_dialog(),
            )
            .absolute(0., 58.),
        )
        .child(
            controls::button(
                "director-generation-recheck",
                "刷新估价",
                104.,
                metrics::ROW,
                false,
                !d.prompt.is_composing(),
                |s: &mut Studio, tx| {
                    if let Some(dialog) = s.gen_ui.generation.as_mut() {
                        dialog.check(&mut s.session);
                    }
                    tx.blur();
                },
            )
            .absolute(w - 286., 58.),
        )
        .child(
            controls::button(
                "director-generation-submit",
                "生成",
                170.,
                metrics::ROW,
                true,
                ready,
                move |s: &mut Studio, tx| {
                    if tx.key_repeat() {
                        return;
                    }
                    s.submit_generation_settings(&key);
                    tx.wake_after(std::time::Duration::from_millis(60));
                },
            )
            .absolute(w - 170., 58.),
        )
}

pub(in crate::studio) fn generation_view(s: &Studio, w: f32, h: f32) -> El {
    let dialog = s
        .gen_ui
        .generation
        .as_ref()
        .expect("director generation settings");
    let width = metrics::MODEL_DIALOG_WIDTH.min(w - 2. * space::MD);
    let height = 744_f32.min(h - 2. * space::MD);
    let inner = width - 2. * space::XL;
    let base = el().size(w, h).fill(c(BG)).center();
    if dialog.wire_open
        && let Some(r) = dialog.review.as_ref()
    {
        return shot_ui::wire_sheet("director-wire", &r.wire_prompt, None, w, h, |s, tx| {
            if let Some(d) = s.gen_ui.generation.as_mut() {
                d.wire_open = false;
            }
            tx.focus("director-generation-wire-heading", true);
            tx.instant();
        });
    }
    if dialog.parameters_open {
        return base.child(shot_editor(s, dialog, width, height));
    }
    if let Some(menu) = dialog.menu {
        return base.child(picker(dialog, menu, width, height));
    }
    let title = if dialog.preview.kind == "video" {
        "视频生成参数"
    } else {
        "图片生成参数"
    };
    let mut sheet = el()
        .key("director-generation-settings")
        .role("dialog")
        .label(title)
        .size(width, height)
        .radius(radius::PANEL)
        .fill(c(PANEL))
        .child(caption(title, font::TITLE, font::BOLD, INK).absolute(space::XL, space::LG))
        .child(
            label(
                generation_destination(&dialog.preview),
                font::BODY,
                SECONDARY,
            )
            .max_w(inner - metrics::HIT)
            .single_line()
            .truncate_fade()
            .absolute(space::XL, 50.),
        )
        .child(
            controls::tool(
                "director-generation-close",
                "close",
                "返回提案",
                metrics::HIT,
                metrics::HIT,
                Style::Plain,
                |s: &mut Studio, _| s.close_service_dialog(),
            )
            .absolute(width - space::MD - metrics::HIT, space::MD),
        )
        .child(body(s, dialog, inner, height - 204.).absolute(space::XL, 80.))
        .child(footer(s, dialog, inner).absolute(space::XL, height - 116.));
    if let Some(r) = &dialog.review
        && dialog.stale(s).is_none()
        && dialog.conflict().is_none()
    {
        let long_prompt = r.wire_prompt.chars().count() > 120 || r.wire_prompt.lines().count() > 3;
        let count = r.preview.sources.len();
        if height < 640. || (count >= 2 && height < 720.) || count > 2 || long_prompt {
            sheet = sheet
                .child(scroll_hint().absolute(width - space::MD - metrics::HIT - 180., space::MD));
        }
    }
    base.child(sheet)
}

fn shot_editor(s: &Studio, d: &Dialog, w: f32, h: f32) -> El {
    let width = w.min(418.);
    let height = h.min(542.);
    let inner = width - space::XL * 2.;
    let content = if let Some((p, model, cap)) = d.shot_context(&s.session.services) {
        shot_ui::panel(
            p,
            model,
            cap,
            d.counts(),
            d.shot_values(),
            inner,
            height - 136.,
            false,
            |s, v| {
                if let Some(d) = &mut s.gen_ui.generation {
                    d.invalidate(&mut s.session);
                    d.parameters = shot_ui::tuple(&v);
                    d.seed = v.seed;
                }
            },
        )
    } else {
        label("模型已变化，请返回重新核对。", font::CAPTION, WARNING)
    };
    el().key("director-parameters-panel")
        .role("dialog")
        .label("镜头参数")
        .size(width, height)
        .radius(radius::PANEL)
        .fill(c(PANEL))
        .child(caption("镜头参数", font::TITLE, font::BOLD, INK).absolute(space::XL, space::LG))
        .child(content.absolute(space::XL, 60.))
        .child(
            controls::button(
                "director-parameters-back",
                "返回提案",
                118.,
                metrics::ROW,
                false,
                true,
                |s: &mut Studio, tx| {
                    if let Some(d) = &mut s.gen_ui.generation {
                        d.parameters_open = false;
                    }
                    tx.instant();
                },
            )
            .absolute(width - space::XL - 118., height - 60.),
        )
}
