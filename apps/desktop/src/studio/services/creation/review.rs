//! Freeze before consent. A stale profile, invalidated prompt, or edited
//! workflow must be re-reviewed. The worker never reads a newer draft.
use super::*;
use crate::canvas::Kind;
use paida_core::render::{CreationRequest, PreparedCreation, capability_for_request};

impl Studio {
    pub(in crate::studio::services) fn begin_creation_review(&mut self) {
        let cs = &mut self.gen_ui.creation;
        cs.stop_preview();
        cs.popover = None;
        cs.error = None;
        cs.error_kind = None;
        cs.frozen_review = None;
        cs.confirm_open = false;
        cs.wire_open = false;
        if cs.active_job.is_some() {
            return;
        }
        match self.creation_review() {
            Ok(frozen) => {
                self.gen_ui.creation.frozen_review = Some(frozen);
                self.gen_ui.creation.confirm_open = true;
            }
            Err(error) => {
                self.gen_ui.creation.error = Some(error);
                self.gen_ui.creation.error_kind = Some(ErrorKind::Rejected);
            }
        }
    }

    fn creation_review(&mut self) -> Result<FrozenCreationReview, String> {
        let cs = &self.gen_ui.creation;
        if cs.loading_reference.is_some() {
            return Err("正在处理本机参考素材，请完成后再预检".into());
        }
        if cs.prompt.text.trim().is_empty() {
            return Err("请先输入创作提示词".into());
        }
        if cs.keyframes() && cs.refs.is_empty() {
            return Err("请先指定首帧图片，尾帧不能替代首帧".into());
        }
        if cs.params.count != 1 {
            return Err("单次确认仅发送一条请求，请将数量改为 1".into());
        }
        let (profile, model) = resolve_selection(self)
            .map(|(p, m)| (p.clone(), m))
            .ok_or_else(|| "所选模型尚未配置或已停用，请重新选择模型或前往设置".to_owned())?;
        let typed = shot_ui::typed(&profile, &model.id);
        let image_count = cs.reference_count(RefKind::Image);
        let total_images = image_count + usize::from(cs.last_frame.is_some());
        let video = cs.mode == CreateMode::Video;
        if typed {
            let branch = cs.branch(&profile, &model.id);
            if branch == Capability::ReferenceToVideo && cs.refs.is_empty() {
                return Err("全能参考至少需要一份素材，请选择图片、视频或音频".into());
            }
            if branch == Capability::FirstLastFrame && cs.last_frame.is_none() {
                return Err("此模型需要首尾两帧，请再指定尾帧".into());
            }
            if branch == Capability::Edit && image_count == 0 {
                return Err("此模型需要参考图片，请先添加素材".into());
            }
        }
        let cap = capability_for_request(
            &self.session.services,
            Some(&profile.id),
            Some(&model.id),
            if video { Kind::Video } else { Kind::Image },
            total_images,
            cs.reference_count(RefKind::Video),
            cs.reference_count(RefKind::Audio),
            video.then_some(cs.video_mode),
        )?;
        if !model.capabilities.contains(&cap) {
            return Err(format!(
                "{} 不支持当前模式，请调整素材或选择兼容模型",
                model.display_name()
            ));
        }
        let cs = &mut self.gen_ui.creation;
        if typed {
            if cs.branch(&profile, &model.id) != cap {
                return Err("请按当前模式补齐首尾帧或参考素材".into());
            }
            cs.reconcile_spec(&profile, &model.id);
        } else {
            if cs.model_managed {
                return Err("原模型已不可用，请重新配置或选择模型".into());
            }
            if !video {
                cs.sync_custom_dims();
            }
            let dynamic = cs.dynamic_cache.ensure(&profile, &model.id, cap);
            let limits = MediaConstraints::build(&profile, &model, cap, Some(dynamic));
            if let Some(error) = limits.dynamic_error.clone() {
                return Err(error);
            }
            let tuple = cs.tuple();
            if !limits.is_valid_tuple(&tuple) {
                return Err("所选参数组合不受当前模型支持，请调整后重试".into());
            }
            let max =
                limits.max_inputs_for(tuple.aspect_ratio.as_deref(), tuple.resolution.as_deref());
            if total_images > max {
                return Err(format!(
                    "当前模型或规格最多支持 {max} 张参考图，已选择 {total_images} 张"
                ));
            }
            if !limits.supports_audio_toggle {
                cs.params.generate_audio = None;
            }
        }
        cs.params.capability = cap;
        let shot = cs.snapshot();
        let prompt = shot.outbound_prompt(typed)?;
        let params = cs.params.clone();
        let frozen = (paida_core::project::uid() % 2_147_483_647) as u32;
        let requested_seed = if typed {
            cs.spec(&profile, &model.id)
                .and_then(|spec| shot_ui::local_seed(&cs.values(), &spec, frozen))
        } else {
            shot.seed
                .or_else(|| (profile.driver != Driver::Openai).then_some(frozen))
        };
        let request = creation_request(&profile, &model.id, &params, &prompt, requested_seed);
        let prepared = request.prepare(&profile, image_count, shot.media())?;
        let seed = prepared.request.seed;
        let plan = prepared.workflow;
        self.refresh_creation_quote();
        let cs = &self.gen_ui.creation;
        Ok(FrozenCreationReview {
            profile_digest: shot_ui::profile_digest(&profile)?,
            mode: cs.mode,
            service_id: profile.id,
            service_name: profile.name,
            model_id: model.id,
            capability: cap,
            params,
            requested_seed,
            seed,
            prompt,
            quote: cs.quote.clone(),
            workflow: plan,
            shot,
        })
    }
}

fn creation_request(
    profile: &Profile,
    model: &str,
    params: &GenParams,
    prompt: &str,
    seed: Option<u32>,
) -> CreationRequest {
    CreationRequest {
        capability: params.capability,
        model: super::super::submit::explicit_model_id(profile, model),
        prompt: prompt.to_owned(),
        aspect_ratio: params.aspect_ratio.clone(),
        resolution: params.resolution.clone(),
        generate_audio: params.generate_audio,
        size: params.dimensions,
        seconds: params.seconds,
        seed,
    }
}

impl FrozenCreationReview {
    pub(super) fn unchanged(&self, cs: &CreationState) -> bool {
        self.mode == cs.mode
            && (!self.shot.model_managed
                || (cs.selected_model_id.is_some() && cs.selected_service_id.is_some()))
            && self.params == cs.params
            && self.shot == cs.snapshot()
            && cs
                .selected_model_id
                .as_ref()
                .is_none_or(|model| *model == self.model_id)
            && cs
                .selected_service_id
                .as_ref()
                .is_none_or(|service| *service == self.service_id)
    }
    pub(super) fn request(&self, profile: &Profile) -> Result<PreparedCreation, String> {
        if self.profile_digest != shot_ui::profile_digest(profile)? {
            return Err("服务配置已变更，请重新预检".into());
        }
        let count = self
            .shot
            .refs
            .iter()
            .filter(|r| r.kind == RefKind::Image)
            .count();
        let prepared = creation_request(
            profile,
            &self.model_id,
            &self.params,
            &self.prompt,
            self.requested_seed,
        )
        .prepare(profile, count, self.shot.media())?;
        if self.workflow != prepared.workflow || self.seed != prepared.request.seed {
            return Err("模型或镜头参数已变更，请重新预检".into());
        }
        Ok(prepared)
    }
}

use super::super::media_options::format_quote_for_count;
use paida_ui::{appearance::Elevation, controls, paint::*, tokens::*};
use rune::{El, el, row};
pub(super) fn confirm_modal(s: &Studio, w: f32, h: f32) -> El {
    let cs = &s.gen_ui.creation;
    let Some(fr) = cs.frozen_review.as_ref() else {
        return el();
    };
    if cs.wire_open {
        return shot_ui::wire_sheet("create-wire", &fr.prompt, None, w, h, |s, tx| {
            s.gen_ui.creation.wire_open = false;
            tx.focus("create-confirm-preview", true);
            tx.instant();
        });
    }
    let chars = fr.prompt.chars().count();
    let params = &fr.params;
    let mw = 546_f32.min(w - 40.);
    let mh = 492_f32.min(h - 40.);
    let width = mw - 48.;
    let mut details = rune::col()
        .size(width, mh - 144.)
        .absolute(24., 64.)
        .key("create-confirm-summary")
        .gap(space::SM)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.);
    let mut entries = vec![("模型", format!("{} · {}", fr.service_name, fr.model_id))];
    if fr.mode == CreateMode::Video {
        entries.push(("模式", fr.shot.video_mode.label().into()));
    }
    if let Some(plan) = &fr.workflow {
        entries.push(("输出", shot_ui::plan_lines(plan).join("\n")));
    } else {
        let mut parts = vec![
            params
                .aspect_ratio
                .as_deref()
                .unwrap_or("默认画幅")
                .to_owned(),
        ];
        if let Some(r) = &params.resolution {
            parts.push(r.clone());
        }
        if let Some(seconds) = params.seconds {
            parts.push(format!("目标 {seconds} 秒"));
        }
        if let Some(dim) = params.dimensions {
            parts.push(format!("{} × {}", dim.width, dim.height));
        }
        if let Some(on) = params.generate_audio {
            parts.push(if on { "成片有声" } else { "成片静音" }.into());
        }
        entries.push(("输出", parts.join(" · ")));
    }
    let mut refs = Vec::new();
    if fr.shot.video_mode == super::VideoMode::FirstLastFrame {
        if let Some(first) = fr.shot.refs.first() {
            refs.push(format!("首帧 · {} · 第 0 帧", first.label));
        }
        if let Some(last) = &fr.shot.last_frame {
            let anchor = fr
                .workflow
                .as_ref()
                .and_then(|p| p.frames)
                .map(|v| format!("第 {} 帧", v.saturating_sub(1)))
                .unwrap_or_else(|| "末帧".into());
            refs.push(format!("尾帧 · {} · {anchor}", last.label));
        }
    } else {
        for (kind, name) in [
            (super::RefKind::Image, "图片"),
            (super::RefKind::Video, "视频"),
            (super::RefKind::Audio, "音频"),
        ] {
            for (i, r) in fr.shot.refs.iter().filter(|r| r.kind == kind).enumerate() {
                refs.push(format!("{name}{} · {}", i + 1, r.label));
            }
        }
        if fr.shot.refs.iter().any(|r| r.kind == super::RefKind::Video) {
            refs.push("参考视频仅发送画面".into());
        }
    }
    entries.push((
        "参考",
        if refs.is_empty() {
            "无".into()
        } else {
            refs.join("\n")
        },
    ));
    if chars > 180 || fr.prompt.lines().count() > 4 {
        let head = fr
            .prompt
            .chars()
            .take(75.min(chars / 2))
            .collect::<String>();
        let last = fr
            .prompt
            .chars()
            .skip(chars.saturating_sub(75.min(chars / 2)))
            .collect::<String>();
        entries.push(("摘要", format!("{head} … {last}")));
    } else {
        entries.push(("提示词", fr.prompt.clone()));
    }
    for (key, text) in entries {
        details = details.child(
            row()
                .w(width)
                .shrink_by(0.)
                .gap(space::MD)
                .child(label(key, font::CAPTION, LESS).w(54.))
                .child(
                    label(text, font::CAPTION, INK)
                        .w(width - 76.)
                        .wrap_anywhere()
                        .shrink_by(0.),
                ),
        );
    }
    let quote_text = if fr.workflow.is_some() {
        "费用未知 · 只提交一次，异常不会自动重发".into()
    } else {
        format!(
            "{} · 异常不会自动重发",
            format_quote_for_count(&fr.quote, params.count, false)
        )
    };
    let mut dialog = el()
        .key("create-confirm-dialog")
        .role("dialog")
        .label("确认发送生成请求")
        .size(mw, mh)
        .radius(radius::PANEL)
        .fill(c(MENU))
        .border(space::HAIR, c(OUTLINE))
        .elevation(WINDOW_SHADOW)
        .child(title("确认发送生成请求", font::TITLE, 24., 22.))
        .child(
            controls::action(
                "create-confirm-preview",
                "查看完整提示词",
                178.,
                metrics::HIT,
                |s: &mut Studio, tx| {
                    s.gen_ui.creation.wire_open = true;
                    tx.focus("create-wire-back", true);
                    tx.instant();
                },
            )
            .radius(radius::ELEMENT)
            .hover_fill(c(ROW.hover))
            .press_fill(c(ROW.pressed))
            .center()
            .child(label(
                format!("查看完整提示词 · {chars} 字"),
                font::CAPTION,
                BLUE,
            ))
            .absolute(mw - 232., 16.),
        )
        .child(
            controls::tool(
                "create-confirm-close",
                "close",
                "取消",
                metrics::HIT,
                metrics::HIT,
                controls::Style::Plain,
                |s: &mut Studio, _| {
                    s.gen_ui.creation.confirm_open = false;
                    s.gen_ui.creation.frozen_review = None;
                },
            )
            .absolute(mw - 48., 16.),
        )
        .child(details)
        .child(
            label(quote_text, font::CAPTION, LESS)
                .max_w(width)
                .single_line()
                .truncate_fade()
                .absolute(24., mh - 78.),
        );

    dialog = dialog
        .child(
            controls::button(
                "create-confirm-cancel",
                "返回调整",
                102.,
                metrics::ROW,
                false,
                true,
                |s: &mut Studio, _| {
                    s.gen_ui.creation.confirm_open = false;
                    s.gen_ui.creation.frozen_review = None;
                },
            )
            .absolute(24., mh - 56.),
        )
        .child(
            controls::button(
                "create-confirm-send",
                "确认发送",
                133.,
                metrics::ROW,
                true,
                true,
                |s: &mut Studio, tx| s.confirm_creation_submit(tx),
            )
            .absolute(mw - 157., mh - 56.),
        );

    el().size(w, h)
        .absolute(0., 0.)
        .fill(c(SCRIM).alpha(0.55))
        .center()
        .child(dialog)
}
