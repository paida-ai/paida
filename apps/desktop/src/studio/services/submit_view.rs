//! Optional generation parameters and canvas generate controls.
//! Reads solely from cached `Review` metadata; never invokes QuickJS during draw.
mod materials;
use super::media_options::{MediaConstraints, format_quote_for_count};
use super::submit::{Review, eligible_models};
use super::submit_sources;
use super::*;
use materials::{references, shot_editor, shot_options};
use paida_feature_connect::QuoteState;
use paida_generation::{Catalogue, Profile};
use paida_ui::tokens::{font, radius, space};

const PAPER: tone::Swatch = tone::INK;
const DIM: tone::Swatch = tone::LESS;

fn active(s: &mut Studio) -> &mut Review {
    s.gen_ui.review.as_mut().unwrap()
}

fn provider_box(reg: &Catalogue, r: &Review, provider: Option<&Profile>, w: f32, h_box: f32) -> El {
    let mut boxx = el()
        .size(w, h_box)
        .radius(12.)
        .fill(c(tone::SURF))
        .border(1., c(tone::EDGE));
    let cap = r.capability(reg);
    let Some(profile) = provider else {
        return boxx
            .child(label(format!("请先接入{}服务", cap.label()), 15., PAPER).absolute(17., 11.))
            .child(label("在设备设置中添加服务，或切换参考图选择。", 13., DIM).absolute(17., 37.))
            .child(
                chip("setup-provider", "去配置", 85., true, Studio::configure)
                    .absolute(w - 100., (h_box - 33.) * 0.5),
            );
    };
    let list = reg
        .profiles()
        .iter()
        .filter(|p| {
            if p.supports(cap) {
                return true;
            }
            r.operation.is_none()
                && r.kind == Kind::Video
                && r.video_mode == paida_core::render::VideoMode::Reference
                && r.uploads.len() >= 2
                && matches!(cap, Capability::ReferenceToVideo | Capability::ImageToVideo)
                && (p.supports(Capability::ReferenceToVideo)
                    || p.supports(Capability::ImageToVideo))
        })
        .collect::<Vec<_>>();
    let current = list.iter().position(|v| v.id == profile.id).unwrap_or(0);
    let active_model = r.resolve_active(reg).ok().map(|(_, m)| m);
    let model_name = active_model
        .as_ref()
        .map(|m| m.display_name().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| (!profile.model.trim().is_empty()).then(|| profile.model.clone()))
        .unwrap_or_else(|| profile.driver.label().to_owned());
    let details = if r.operation.is_some() && active_model.is_none() {
        format!("请选择可用模型   ·   {}", profile.driver.label())
    } else if r.model_error.is_some() {
        format!("请选择默认模型   ·   {}", profile.driver.label())
    } else if model_name == profile.driver.label() {
        model_name
    } else {
        format!("{}   ·   {}", model_name, profile.driver.label())
    };
    boxx = boxx
        .child(
            label(&profile.name, 16., PAPER)
                .size(w - 161., 24.)
                .truncate()
                .absolute(17., (h_box - 50.).max(8.) * 0.5),
        )
        .child(
            label(details, 13., DIM)
                .size(w - 161., 22.)
                .truncate()
                .absolute(17., (h_box - 50.).max(8.) * 0.5 + 26.),
        );
    let ctrl_y = (h_box - 34.) * 0.5;
    if list.len() > 1 {
        boxx = boxx.child(
            label(format!("{} / {}", current + 1, list.len()), 12., DIM)
                .absolute(w - 97., ctrl_y + 8.),
        );
        for (back, i) in [
            (true, (current + list.len() - 1) % list.len()),
            (false, (current + 1) % list.len()),
        ] {
            let id = list[i].id.clone();
            boxx = boxx.child(
                icon(
                    if back {
                        "prev-provider"
                    } else {
                        "next-provider"
                    },
                    if back { "left" } else { "right" },
                    if back {
                        "上一个服务"
                    } else {
                        "下一个服务"
                    },
                    false,
                    move |s, _| {
                        let services = s.session.services.clone();
                        active(s).select_provider(id.clone(), &services);
                        s.refresh_review_plan();
                    },
                )
                .absolute(w - if back { 139. } else { 46. }, ctrl_y),
            );
        }
    } else {
        boxx = boxx.child(
            chip("setup-provider", "服务设置", 94., false, Studio::configure)
                .absolute(w - 110., ctrl_y),
        );
    }
    boxx
}

fn pill_btn(
    key: String,
    text: String,
    tip: String,
    on: bool,
    on_press: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    el().key(key)
        .button_role()
        .label(tip)
        .h(25.)
        .px(8.)
        .shrink_by(0.)
        .radius(7.)
        .center()
        .fill(c(if on { tone::ACCENT_SOFT } else { tone::CARD }))
        .border(1., c(if on { tone::BLUE } else { tone::EDGE }))
        .hover(c(if on { tone::ACCENT_ACTIVE } else { tone::HOVER }))
        .cursor(Cursor::Pointer)
        .child(label(
            text,
            11.5,
            if on { tone::BLUE } else { tone::SECONDARY },
        ))
        .on_press(on_press)
}

fn video_mode_row(s: &Studio, r: &Review, w: f32) -> El {
    let mut mode_row = row()
        .size(w, 28.)
        .gap(6.)
        .items_center()
        .child(label("模式", 12., DIM));
    for mode in paida_core::render::VideoMode::ALL {
        let on = r.video_mode == mode;
        let key = match mode {
            paida_core::render::VideoMode::FirstLastFrame => "review-mode-first_last_frame",
            paida_core::render::VideoMode::Reference => "review-mode-reference",
        };
        mode_row = mode_row.child(
            pill_btn(
                key.into(),
                mode.label().into(),
                format!("切换为{}模式", mode.label()),
                on,
                move |s, tx| {
                    let services = s.session.services.clone();
                    active(s).set_video_mode(mode, &services);
                    s.refresh_review_plan();
                    tx.instant();
                },
            )
            .disabled(!r.mode_allowed(&s.session.services, mode)),
        );
    }
    if r.video_mode == paida_core::render::VideoMode::FirstLastFrame && r.uploads.len() == 2 {
        mode_row = mode_row.child(pill_btn(
            "review-swap-frames".into(),
            "交换首尾帧".into(),
            "交换首帧与尾帧顺序".into(),
            false,
            |s, tx| {
                active(s).swap_keyframes();
                s.refresh_review_plan();
                tx.instant();
            },
        ));
    }
    mode_row
}

fn options_panel(
    s: &Studio,
    r: &Review,
    provider: &Profile,
    constraints: Option<&MediaConstraints>,
    w: f32,
) -> (El, f32) {
    let cap = r.capability(&s.session.services);
    let models = eligible_models(provider, cap);
    let active_entry = r.resolve_active(&s.session.services).ok().map(|(_, m)| m);
    let choose = r.operation.is_some() && active_entry.is_none();
    let current_idx = active_entry
        .as_ref()
        .and_then(|am| models.iter().position(|m| m.id == am.id))
        .unwrap_or(0);
    let model_text = active_entry
        .as_ref()
        .map(|m| {
            if models
                .iter()
                .any(|other| other.id != m.id && other.display_name() == m.display_name())
            {
                format!("{} · {}", m.id, m.display_name())
            } else {
                m.display_name().to_owned()
            }
        })
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            if !provider.model.trim().is_empty() {
                provider.model.clone()
            } else {
                provider.driver.label().to_owned()
            }
        });
    let model_tags = active_entry
        .as_ref()
        .map(|m| m.chip_tags().join(" · "))
        .unwrap_or_default();

    let mut model_bar = row()
        .size(w, 28.)
        .gap(7.)
        .items_center()
        .child(label("模型", 12., DIM));
    if models.len() > 1 || (choose && !models.is_empty()) {
        let prev_id = models[(current_idx + models.len() - 1) % models.len()]
            .id
            .clone();
        let next_id = models[if choose {
            0
        } else {
            (current_idx + 1) % models.len()
        }]
        .id
        .clone();
        model_bar = model_bar
            .child(icon(
                "review-model-prev",
                "left",
                "上一个模型",
                false,
                move |s, _| {
                    let services = s.session.services.clone();
                    active(s).select_model(prev_id.clone(), &services);
                    s.refresh_review_plan();
                },
            ))
            .child(
                label(
                    if choose {
                        format!(
                            "左右切换，选择{}模型（{} 个可用）",
                            cap.label(),
                            models.len()
                        )
                    } else if model_tags.is_empty() {
                        format!("{model_text} ({}/{})", current_idx + 1, models.len())
                    } else {
                        format!(
                            "{model_text} · {model_tags} ({}/{})",
                            current_idx + 1,
                            models.len()
                        )
                    },
                    12.5,
                    if choose { tone::WARNING } else { PAPER },
                )
                .key("review-model-label")
                .max_w((w - 134.).max(80.))
                .single_line()
                .truncate_fade(),
            )
            .child(icon(
                "review-model-next",
                "right",
                "下一个模型",
                false,
                move |s, _| {
                    let services = s.session.services.clone();
                    active(s).select_model(next_id.clone(), &services);
                    s.refresh_review_plan();
                },
            ));
    } else {
        model_bar = model_bar.child(
            label(
                if r.model_error.is_some() {
                    "当前服务未指定唯一默认模型".to_owned()
                } else if model_tags.is_empty() {
                    model_text
                } else {
                    format!("{model_text} · {model_tags}")
                },
                12.5,
                if r.model_error.is_some() {
                    tone::WARNING
                } else {
                    PAPER
                },
            )
            .max_w((w - 48.).max(80.))
            .single_line()
            .truncate_fade(),
        );
    }

    if r.operation.is_some() {
        return (el().size(w, 30.).child(model_bar.absolute(0., 0.)), 30.);
    }

    if r.typed(&s.session.services) {
        return shot_options(s, r, model_bar, w);
    }
    let mut rows: Vec<El> = vec![model_bar];
    let is_video_batch = r.kind == Kind::Video;
    let legal_durs = constraints
        .map(MediaConstraints::legal_durations)
        .unwrap_or_default();
    let legal_res = constraints
        .map(|c| c.legal_resolutions(r.seconds))
        .unwrap_or_default();
    let (legal_ratios, ratios_constrained) = constraints
        .map(|c| c.legal_ratios(r.seconds, r.resolution.as_deref()))
        .unwrap_or_default();
    let show_audio = constraints.is_some_and(|c| c.supports_audio_toggle);

    if is_video_batch {
        rows.push(video_mode_row(s, r, w));

        let pending = s.session.jobs.generating_all(r.id).len() as u32;
        let remaining = 4u32.saturating_sub(pending);
        let mut r1 = row()
            .size(w, 28.)
            .gap(6.)
            .items_center()
            .child(label("候选数", 12., DIM));
        for n in 1..=4u32 {
            let on = r.count == n;
            let allowed = n <= remaining;
            let btn = el()
                .key(format!("review-count-{n}"))
                .button_role()
                .disabled(!allowed)
                .label(format!("{n} 个候选"))
                .size(30., 25.)
                .radius(7.)
                .center()
                .fill(c(if on {
                    tone::ACCENT_SOFT
                } else if allowed {
                    tone::CARD
                } else {
                    tone::SLOT
                }))
                .border(1., c(if on { tone::BLUE } else { tone::EDGE }))
                .child(label(
                    n.to_string(),
                    11.5,
                    if !allowed {
                        tone::DISABLED
                    } else if on {
                        tone::BLUE
                    } else {
                        tone::SECONDARY
                    },
                ));
            let btn = if allowed {
                btn.cursor(Cursor::Pointer)
                    .hover(c(if on { tone::ACCENT_ACTIVE } else { tone::HOVER }))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        let r = active(s);
                        r.count = n;
                        r.error.clear();
                        tx.instant();
                    })
            } else {
                btn
            };
            r1 = r1.child(btn);
        }
        if !legal_durs.is_empty() {
            r1 = r1
                .child(el().size(1., 14.).fill(c(tone::EDGE)))
                .child(label("时长", 12., DIM));
            for sec in legal_durs.into_iter().take(6) {
                let on = r.seconds == Some(sec);
                r1 = r1.child(pill_btn(
                    format!("review-sec-{sec}"),
                    format!("{sec}s"),
                    format!("{sec} 秒"),
                    on,
                    move |s, tx| {
                        let services = s.session.services.clone();
                        active(s).set_duration(sec, &services);
                        s.refresh_review_plan();
                        tx.instant();
                    },
                ));
            }
        }
        if show_audio {
            let on = r.generate_audio.unwrap_or(false);
            r1 = r1.child(el().size(1., 14.).fill(c(tone::EDGE))).child(
                row()
                    .key("review-audio-toggle")
                    .button_role()
                    .label(if on {
                        "生成音频：开"
                    } else {
                        "生成音频：关"
                    })
                    .h(25.)
                    .px(8.)
                    .gap(4.)
                    .items_center()
                    .radius(7.)
                    .fill(c(if on { tone::ACCENT_SOFT } else { tone::CARD }))
                    .border(1., c(if on { tone::BLUE } else { tone::EDGE }))
                    .hover(c(if on { tone::ACCENT_ACTIVE } else { tone::HOVER }))
                    .cursor(Cursor::Pointer)
                    .child(glyph(
                        if on { "volume" } else { "mute" },
                        13.,
                        if on { tone::BLUE } else { tone::SECONDARY },
                    ))
                    .child(label(
                        if on { "有声" } else { "静音" },
                        11.5,
                        if on { tone::BLUE } else { tone::SECONDARY },
                    ))
                    .on_press(|s: &mut Studio, tx: &mut Tx| {
                        let services = s.session.services.clone();
                        active(s).toggle_audio(&services);
                        s.refresh_review_plan();
                        tx.instant();
                    }),
            );
        }
        rows.push(r1);
    }

    if !legal_res.is_empty()
        || (!legal_ratios.is_empty() && (ratios_constrained || !is_video_batch))
    {
        let has_res = !legal_res.is_empty();
        let mut r2 = row().size(w, 28.).gap(6.).items_center();
        if !legal_res.is_empty() {
            r2 = r2.child(label("清晰度", 12., DIM));
            for (i, res) in legal_res.into_iter().take(5).enumerate() {
                let on = r.resolution.as_deref() == Some(res.as_str());
                let val = res.clone();
                r2 = r2.child(pill_btn(
                    format!("review-res-{i}"),
                    res.clone(),
                    format!("清晰度 {res}"),
                    on,
                    move |s, tx| {
                        let services = s.session.services.clone();
                        active(s).set_resolution(Some(val.clone()), &services);
                        s.refresh_review_plan();
                        tx.instant();
                    },
                ));
            }
        }
        if !legal_ratios.is_empty() {
            if has_res {
                r2 = r2.child(el().size(1., 14.).fill(c(tone::EDGE)));
            }
            r2 = r2.child(label("比例", 12., DIM));
            for (i, ratio) in legal_ratios.into_iter().take(6).enumerate() {
                let on = r.aspect_ratio.as_deref() == Some(ratio.as_str());
                let val = ratio.clone();
                r2 = r2.child(pill_btn(
                    format!("review-ratio-{i}"),
                    ratio.clone(),
                    format!("画幅比例 {ratio}"),
                    on,
                    move |s, tx| {
                        let services = s.session.services.clone();
                        active(s).set_ratio(Some(val.clone()), &services);
                        s.refresh_review_plan();
                        tx.instant();
                    },
                ));
            }
        }
        rows.push(r2);
    }

    let step = 31.;
    let total_h = rows.len() as f32 * step;
    let mut box_el = el().size(w, total_h);
    for (i, line) in rows.into_iter().enumerate() {
        box_el = box_el.child(line.absolute(0., i as f32 * step));
    }
    (box_el, total_h)
}

pub(in crate::studio) fn generation_options_view(s: &Studio, w: f32, h: f32) -> El {
    let r = s.gen_ui.review.as_ref().unwrap();
    if r.preview_open {
        return submit_sources::preview(s, r, w, h);
    }
    if r.binding.editor {
        return shot_editor(s, r, w, h);
    }
    let reg = &s.session.services;
    let typed = r.typed(reg);
    let cap = r.capability(reg);
    let provider = reg.resolve(cap, r.selected.as_deref()).ok();
    let active_model = r.resolve_active(reg).ok().map(|(_, m)| m);
    let constraints = provider.zip(active_model.as_ref()).map(|(p, m)| {
        let dyn_lim = r.limits_cache.get(p, &m.id, cap);
        MediaConstraints::build(p, m, cap, dyn_lim)
    });
    let is_video_batch = r.kind == Kind::Video && r.operation.is_none();
    let compact = h < 640.;
    let width = 656_f32.min(w - 24.);
    let inner = width - 52.;
    let (opts_el, opts_h) = if let Some(p) = provider {
        options_panel(s, r, p, constraints.as_ref(), inner)
    } else if is_video_batch {
        (
            el().size(inner, 30.)
                .child(video_mode_row(s, r, inner).absolute(0., 0.)),
            30.,
        )
    } else {
        (el().size(0., 0.), 0.)
    };
    let title = format!(
        "{}  /  {}",
        cap.label(),
        if r.kind == Kind::Video {
            "视频生成参数"
        } else {
            "生成图片"
        }
    );

    let head_y = if compact { 14. } else { 20. };
    let box_y = if compact { 46. } else { 58. };
    let box_h = if compact { 66. } else { 74. };
    let prompt_lbl_y = box_y + box_h + if compact { 8. } else { 14. };
    let prompt_y = prompt_lbl_y + 19.;
    // Text with reference chips can wrap even on the first line. Keep a
    // stable viewport so editing never pushes controls out of the dialog.
    let prompt_pad = if compact { space::XXS } else { space::XS };
    let editor_h = if compact { 2. } else { 3. } * space::LG;
    let prompt_h = if r.operation.is_some() {
        if compact { 40. } else { 44. }
    } else {
        editor_h + 2. * prompt_pad
    };
    let opts_y = prompt_y + prompt_h + if compact { 8. } else { 14. };
    let ref_y = if opts_h > 0. {
        opts_y + opts_h + if compact { 6. } else { 12. }
    } else {
        opts_y
    };
    let ref_h = if compact { 80. } else { 89. };
    let warn_y = ref_y + ref_h + if compact { 6. } else { 12. };
    let warn_h = if compact { 40. } else { 44. };
    let line_y = warn_y + warn_h + if compact { 6. } else { 12. };
    let btn_y = line_y + if compact { 12. } else { 16. };
    let height = btn_y + if compact { 49. } else { 58. };

    let mut dialog = el()
        .key("generation-options")
        .size(width, height)
        .radius(19.)
        .fill(c(tone::PANEL))
        .border(1., c(tone::OUTLINE))
        .child(label(title, 18., PAPER).absolute(26., head_y))
        .child(
            icon("review-close", "close", "返回", false, |s, _| {
                s.close_service_dialog()
            })
            .absolute(width - 53., head_y - 5.),
        )
        .child(provider_box(reg, r, provider, inner, box_h).absolute(26., box_y))
        .child(label("提示词", 12.5, DIM).absolute(26., prompt_lbl_y))
        .child(references(s, r, inner, compact).absolute(26., ref_y));
    if r.operation.is_none() {
        dialog = dialog
            .child(submit_sources::preview_trigger().absolute(width - 134., prompt_lbl_y - 10.));
    }
    if opts_h > 0. {
        dialog = dialog.child(opts_el.absolute(26., opts_y));
    }
    let prompt = if r.operation.is_some() {
        let text = if r.prompt.text.is_empty() {
            "按原图补全周围环境"
        } else {
            &r.prompt.text
        };
        label(text, 14., PAPER)
            .size(inner - 30., 24.)
            .absolute(15., (prompt_h - 24.) * 0.5)
            .truncate()
    } else {
        let field = text_input(&r.prompt, TextStyle::new(font::LEAD, font::NORMAL))
            .key("review-prompt")
            .pill_style(shot_ui::marker_style(
                &r.uploads,
                &r.binding.videos,
                &r.binding.audios,
            ))
            .label("生成提示词")
            .on_edit_opt(move |s: &mut Studio| {
                s.gen_ui.review.as_mut().map(|r| {
                    r.error.clear();
                    if typed {
                        r.invalidate_plan();
                    } else if let Some(cache) = r.plan_cache.as_mut() {
                        cache.plan_error = None;
                    }
                    &mut r.prompt
                })
            })
            .color(c(PAPER))
            .placeholder(
                if r.text_ids.is_empty() {
                    "描述这次要生成的画面…"
                } else {
                    "已引用上游正文，可在这里补充要求…"
                },
                c(tone::PLACEHOLDER),
            )
            .caret(c(tone::BLUE), c(tone::SELECTION));
        paida_ui::paint::text_viewport(
            "review-prompt-scroll",
            field,
            inner - 2. * space::MD,
            editor_h,
        )
        .absolute(space::MD, prompt_pad)
    };
    dialog = dialog.child(
        el().absolute(26., prompt_y)
            .key("review-prompt-box")
            .size(inner, prompt_h)
            .fill(c(tone::INPUT))
            .radius(radius::CONTROL)
            .clip_rounded(radius::CONTROL)
            .border(space::HAIR, c(tone::EDGE))
            .child(prompt),
    );

    let ref_limit = constraints
        .as_ref()
        .map(|c| c.max_inputs_for(r.aspect_ratio.as_deref(), r.resolution.as_deref()))
        .or_else(|| provider.map(Profile::reference_limit));
    let over_limit = !typed && ref_limit.is_some_and(|limit| r.uploads.len() > limit);
    let pending_v = s.session.jobs.generating_all(r.id).len() as u32;
    let over_batch = is_video_batch && pending_v + r.count > 4;
    let cached = r.cached_quote(reg);
    let invalid_tuple = r.operation.is_none()
        && !typed
        && constraints
            .as_ref()
            .is_some_and(|c| !c.is_valid_tuple(&r.tuple()));
    let model_blocked = r.model_error.is_some();
    let prompt_error = r.prompt_error(s);
    let blocked_plan_error = cached
        .and_then(|c| c.plan_error.as_deref())
        .filter(|_| r.operation.is_some() || r.has_description());
    let refresh_picture = r.operation.is_some() && provider.is_some() && cached.is_none();

    let message = if r.waiting() {
        "正在本机检查视频与音频参考…".into()
    } else if !r.error.is_empty() {
        r.error.clone()
    } else if let Some(ref err) = r.model_error {
        err.clone()
    } else if over_limit {
        format!(
            "此服务或规格最多支持 {} 张参考图，请取消部分选择或切换服务。",
            ref_limit.unwrap()
        )
    } else if over_batch {
        format!(
            "此视频节点已有 {pending_v} 个并发任务，最多可再提交 {} 份。",
            4u32.saturating_sub(pending_v)
        )
    } else if invalid_tuple {
        "所选参数组合不受当前模型支持，请重新选择。".to_owned()
    } else if let Some(err) = &prompt_error {
        err.clone()
    } else if let Some(err) = blocked_plan_error {
        err.to_owned()
    } else if refresh_picture {
        "请重新预检当前模型和原图".into()
    } else if typed {
        if let Some(plan) = cached.and_then(|c| c.workflow.as_ref()) {
            let mut lines = shot_ui::plan_lines(plan);
            if lines.is_empty()
                && let Some(d) = cached.and_then(|p| p.plan_size)
            {
                lines.push(format!("{} × {}", d.width, d.height));
            }
            if cap.mask() {
                lines.push(match (plan.seed_fixed, plan.seed) {
                    (true, Some(seed)) => format!("固定种子 {seed}"),
                    (false, Some(seed)) => format!("本次种子 {seed}"),
                    (_, None) => "不传种子".into(),
                });
            }
            if let Some(est) = r.cached_approved(reg) {
                for warn in est.warnings.iter().take(1) {
                    lines.push(format!("提示：{warn}"));
                }
            }
            lines.push("费用未知，异常不自动重发".into());
            lines.join(" · ")
        } else {
            "提示词或参数已更改，请重新预检".into()
        }
    } else if let Some(p) = provider {
        let mut parts = Vec::new();
        if cap.mask() {
            parts.push("尺寸随原图或全景投影".to_owned());
        } else if let Some(res) = r.resolution.as_deref() {
            parts.push(match r.aspect_ratio.as_deref() {
                Some(ar) => format!("{ar} · {res}"),
                None => res.to_owned(),
            });
        } else if let Some(ar) = r.aspect_ratio.as_deref() {
            parts.push(ar.to_owned());
        } else if let Some(v) = cached.and_then(|c| c.plan_size).or(p.size) {
            parts.push(format!("{} × {}", v.width, v.height));
        } else {
            parts.push("服务默认画幅".to_owned());
        }
        if cap.video()
            && let Some(secs) = r.seconds.or(p.seconds)
        {
            parts.push(format!("{secs} 秒"));
        }
        if cap.video()
            && constraints
                .as_ref()
                .is_some_and(|c| c.supports_audio_toggle)
            && let Some(on) = r.generate_audio
        {
            parts.push(if on { "有声" } else { "静音" }.to_owned());
        }
        let quote_state = cached
            .map(|c| &c.quote)
            .unwrap_or(&QuoteState::NotApplicable);
        let fee_note = format_quote_for_count(quote_state, r.count, is_video_batch);
        parts.push(format!("{fee_note}，停止接收可能仍会计费"));
        parts.join("  ·  ")
    } else {
        "暂无可用服务，尚未发送任何内容".to_owned()
    };

    dialog = dialog
        .child(
            label(message, 12., tone::WARNING)
                .key("review-summary")
                .size(inner, warn_h)
                .wrap()
                .absolute(26., warn_y),
        )
        .child(
            el().size(inner, 1.)
                .fill(c(tone::EDGE))
                .absolute(26., line_y),
        )
        .child(
            chip(
                "back-canvas",
                "返回编辑",
                100.,
                false,
                Studio::close_service_dialog,
            )
            .absolute(26., btn_y),
        );
    let blocked = r.waiting()
        || over_limit
        || over_batch
        || invalid_tuple
        || model_blocked
        || prompt_error.is_some()
        || blocked_plan_error.is_some();
    if blocked {
        let block_label = if r.waiting() {
            "正在预检"
        } else if over_limit {
            "请调整参考图"
        } else if over_batch {
            "并发已满"
        } else if model_blocked && r.operation.is_some() {
            "请选择模型"
        } else if model_blocked {
            "请配置默认模型"
        } else if prompt_error.is_some() {
            "请核对提示词"
        } else {
            "参数不兼容"
        };
        dialog = dialog.child(
            el().key("generation-options-disabled")
                .role("button")
                .disabled(true)
                .label(block_label)
                .size(152., 37.)
                .center()
                .radius(11.)
                .fill(c(tone::SLOT))
                .child(label(block_label, 14., DIM))
                .absolute(width - 178., btn_y - 2.),
        );
    } else if refresh_picture || typed && cached.and_then(|c| c.workflow.as_ref()).is_none() {
        dialog = dialog.child(
            primary(
                "review-refresh-plan",
                "重新预检",
                "check",
                152.,
                |s, tx| {
                    active(s).invalidate_plan();
                    active(s).error.clear();
                    s.refresh_review_plan();
                    tx.instant();
                },
            )
            .absolute(width - 178., btn_y - 2.),
        );
    } else if provider.is_some() {
        let send_label = if is_video_batch && r.count > 1 {
            format!("发送 {} 份", r.count)
        } else {
            "开始生成".into()
        };
        dialog = dialog.child(
            primary(
                "generation-options-submit",
                &send_label,
                "send",
                152.,
                |s, tx| {
                    if let Err(e) = s.submit_review() {
                        active(s).error = e;
                    }
                    tx.wake_after(Duration::from_millis(60));
                },
            )
            .absolute(width - 178., btn_y - 2.),
        );
    }
    el().size(w, h).fill(c(tone::BG)).center().child(dialog)
}
