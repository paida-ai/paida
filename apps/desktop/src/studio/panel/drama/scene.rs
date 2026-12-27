//! The stage hands a visible instruction and linked references to the
//! director. Audio submits the parameters displayed on this node.
use super::*;
use crate::studio::services::SettingsSection;
use draw::{action, item_text, symbol, toggle};
use footer::{submit, trigger};

pub(in crate::studio::panel) fn reference_tools(s: &Studio, id: Id) -> El {
    let which = NodePopover::RefPicker;
    row()
        .size(68., metrics::HIT)
        .items_center()
        .child(
            action(
                "add-ref",
                "从本机添加参考图片",
                metrics::HIT,
                metrics::HIT,
                false,
                None,
                move |s, tx| {
                    if s.current() == Some(id) {
                        s.draft.close_popover();
                        composer::open_reference_files(id, s, tx);
                    }
                },
            )
            .center()
            .child(symbol("plus", font::TITLE, ink::INK)),
        )
        .child(
            action(
                "node-ref-mention",
                "引用画布素材",
                metrics::HIT,
                metrics::HIT,
                s.draft.popover == Some(which),
                None,
                move |s, tx| toggle(s, which, tx),
            )
            .center()
            .child(symbol("at", font::TITLE, ink::INK)),
        )
}

pub(super) fn stage_choices(s: &Studio, id: Id) -> (&'static str, &'static str) {
    let prefs = s.draft.prefs_for(id);
    (
        prefs.and_then(|p| p.stage_cast).unwrap_or("简易人模"),
        prefs
            .and_then(|p| p.stage_ratio)
            .or_else(|| s.drama_ratio())
            .unwrap_or("16:9"),
    )
}

fn status(panel: El, x: f32, y: f32, text: &str, description: &str) -> El {
    let fee = row()
        .key("shot-price")
        .size(82., metrics::HIT)
        .gap(space::XXS)
        .items_center()
        .child(symbol("price", font::CONTROL, ink::INK))
        .child(item_text(text, font::CAPTION, ink::INK));
    panel.child(paida_ui::hint::<Studio>(fee, "shot-price", description).absolute(x - 83., y))
}

fn stage_chat(s: &mut Studio, id: Id, tx: &mut Tx) {
    if s.current() != Some(id)
        || s.board.get(id).is_none_or(|n| n.kind != Kind::Stage3D)
        || s.session.director_busy()
        || s.prompt_composing()
        || s.shell.work.message.is_composing()
    {
        return;
    }
    let (models, index) = s.writing_models(id);
    let model = models.get(index).map(|m| {
        (
            m.service_id.clone(),
            m.model_id.clone(),
            s.writing_level(id, m).map(str::to_owned),
        )
    });
    let (cast, ratio) = stage_choices(s, id);
    s.sync_text();
    let prompt = s.draft.input.text.trim();
    if prompt.is_empty() && s.board.inputs(id).is_empty() {
        s.session.jobs.note("请说明场景或连接参考图");
        return;
    }
    let prompt = if prompt.is_empty() {
        "根据相连参考图安排场景。"
    } else {
        prompt
    };
    let instruction =
        format!("请为 3D 导演台拟定场景和机位方案。人物：{cast}，画幅：{ratio}。\n{prompt}");
    s.start_writing_chat(id, model, tx);
    let field = &mut s.shell.work.message;
    if !field.text.contains(&instruction) {
        field.set_caret(field.text.len());
        if !field.text.trim().is_empty() && !field.text.ends_with('\n') {
            field.insert("\n");
        }
        field.insert(&instruction);
    }
    tx.focus("director-input", false);
    tx.instant();
}

pub(in crate::studio::panel) fn stage_footer(
    s: &Studio,
    n: &Node,
    w: f32,
    h: f32,
    mut panel: El,
) -> El {
    let y = h - metrics::HIT - gap(h);
    let tiny = w < 465.;
    let margin = if tiny { space::XS } else { space::MD };
    let right = w - margin - metrics::HIT;
    let id = n.id;
    let (models, index) = s.writing_models(id);
    let model = models.get(index);
    let choices = stage_choices(s, id);
    let cast_w = if tiny { 62. } else { 97. };
    let ratio_w = if tiny { 46. } else { 72. };
    let title = model.map_or("配置导演模型", |m| m.display_model());
    let cap = (paida_ui::tabs::measure(title) * 0.89 + 30.).clamp(101., 209.);
    let provider_w = (right - margin - space::XXS - 68. - cast_w - ratio_w).clamp(55., cap);
    let provider = if model.is_some() {
        trigger(
            s,
            "pick-provider",
            title,
            provider_w,
            NodePopover::Model,
            tiny,
        )
    } else {
        action(
            "pick-provider",
            "在设置中配置导演助手的文本模型",
            provider_w,
            metrics::HIT,
            false,
            None,
            |s, _| s.open_settings(SettingsSection::TextModels),
        )
        .center()
        .child(item_text(title, font::CAPTION, ink::INK).max_w(provider_w - space::XS))
    };
    let line = row()
        .absolute(margin, y)
        .h(metrics::HIT)
        .items_center()
        .child(reference_tools(s, id))
        .child(provider)
        .child(trigger(
            s,
            Menu::StageCast.key(),
            choices.0,
            cast_w,
            NodePopover::Drama(Menu::StageCast),
            tiny,
        ))
        .child(trigger(
            s,
            Menu::StageRatio.key(),
            choices.1,
            ratio_w,
            NodePopover::Drama(Menu::StageRatio),
            tiny,
        ));
    let why = if s.session.director_busy() {
        Some("请等待导演助手回复")
    } else if s.draft.input.text.trim().is_empty() && s.board.inputs(id).is_empty() {
        Some("请说明场景或连接参考图")
    } else {
        None
    };
    let send = submit(
        "node-to-director",
        "带到导演助手，核对后再发送",
        false,
        why,
        move |s, tx| stage_chat(s, id, tx),
    );
    if w >= 640. {
        panel = status(
            panel,
            right,
            y,
            if model.is_some() {
                "费用未知"
            } else {
                "未选模型"
            },
            "加入导演助手草稿，点发送后才会提交",
        );
    }
    panel.child(line).child(send.absolute(right, y))
}

fn audio_parameter(key: &str, title: &str, width: f32) -> El {
    action(
        key,
        title,
        width,
        metrics::HIT,
        false,
        Some("当前模型接口没有此选项，实际值由生成服务决定"),
        |_, _| {},
    )
    .child(
        row()
            .size(width, metrics::HIT)
            .center()
            .gap(space::XXS)
            .child(item_text(title, font::CAPTION, ink::PLACEHOLDER))
            .child(symbol("down-small", font::CONTROL, ink::PLACEHOLDER)),
    )
}

pub(in crate::studio::panel) fn audio_footer(
    s: &Studio,
    n: &Node,
    w: f32,
    h: f32,
    mut panel: El,
) -> El {
    let id = n.id;
    let y = h - metrics::HIT - gap(h);
    let audio_task = s.session.jobs.generating_audio(id);
    let pending = audio_task.is_some();
    let tiny = w < 470.;
    let margin = if tiny { space::XS } else { space::MD };
    let right = w - margin - metrics::HIT;
    let ra = composer::resolve_audio(s, n);
    let provider = ra
        .model
        .as_ref()
        .map(|m| m.display_name())
        .filter(|name| !name.is_empty())
        .or_else(|| ra.profile.map(|p| p.name.as_str()))
        .unwrap_or("选择音频模型");
    let kind = match ra.cap {
        AudioCapabilityKind::Speech => ra
            .voice
            .map(|v| format!("音色 · {v}"))
            .unwrap_or_else(|| "音色".into()),
        AudioCapabilityKind::SoundEffect => ra
            .seconds
            .map(|v| format!("音效 · {v}s"))
            .unwrap_or_else(|| "音效".into()),
        AudioCapabilityKind::Music => ra
            .seconds
            .map(|v| format!("配乐 · {v}s"))
            .unwrap_or_else(|| "配乐".into()),
    };
    let reserve = if w >= 605. { 160. } else { 0. };
    let budget = (right - margin - metrics::HIT - reserve - space::XS).max(110.);
    let voice_w = (paida_ui::tabs::measure(&kind) + 30.).clamp(72., 138.);
    let provider_w = (paida_ui::tabs::measure(provider) * 0.89 + 30.).clamp(105., 192.);
    let params_width = (budget * 0.38).clamp(62., voice_w);
    let model_width = (budget - params_width).clamp(48., provider_w);
    let mut line = row()
        .h(metrics::HIT)
        .absolute(margin, y)
        .items_center()
        .child(
            action(
                "replace",
                "从本机导入音频",
                metrics::HIT,
                metrics::HIT,
                false,
                pending.then_some("正在生成，请先等待完成或停止"),
                move |s, tx| {
                    if s.current() == Some(id) && s.session.jobs.generating_audio(id).is_none() {
                        s.draft.close_popover();
                        s.pick(Some(id), tx);
                    }
                },
            )
            .center()
            .child(symbol("plus", font::TITLE, ink::INK)),
        );
    for (key, which, title, width) in [
        ("pick-provider", NodePopover::Model, provider, model_width),
        (
            "node-params-trigger",
            NodePopover::Params,
            kind.as_str(),
            params_width,
        ),
    ] {
        let control = if pending {
            action(
                key,
                title,
                width,
                metrics::HIT,
                false,
                Some("正在生成，请先等待完成或停止"),
                |_, _| {},
            )
            .center()
            .child(item_text(title, font::CAPTION, ink::MUTED).max_w(width - space::XS))
        } else {
            trigger(s, key, title, width, which, tiny)
        };
        line = line.child(control);
    }
    if reserve > 0. {
        line = line
            .child(audio_parameter("audio-rate", "采样率", 86.))
            .child(audio_parameter("audio-format", "格式", 68.));
    }
    let why = (!pending && s.draft.input.text.trim().is_empty())
        .then_some("请先输入台词、音效或配乐描述");
    let send = submit(
        "generate",
        if pending {
            "停止生成音频"
        } else {
            "生成音频"
        },
        pending,
        why,
        move |s, tx| {
            if s.current() == Some(id) && s.session.jobs.generating_audio(id) == audio_task {
                if pending {
                    s.stop_audio_generation(id);
                } else {
                    s.generate_audio_now(id);
                }
                tx.instant();
            }
        },
    );
    if w >= 700. {
        panel = status(
            panel,
            right,
            y,
            if ra.model.is_some() {
                "费用未知"
            } else {
                "未选模型"
            },
            "发送所填文本和音频参数，费用以服务实际计费为准",
        );
    }
    panel.child(line).child(send.absolute(right, y))
}
