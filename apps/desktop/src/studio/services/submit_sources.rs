//! Show every piece of text that a user is about to send. A toggle changes
//! this request only; it does not edit or disconnect the source on the canvas.
use super::{submit::Review, *};
use crate::canvas::Id;
use paida_ui::{
    controls as kit,
    glyph::scaled,
    paint::caption,
    tokens::{font, metrics, radius, space},
};

impl Review {
    pub(super) fn has_missing_materials(&self) -> bool {
        self.uploads.iter().any(|id| !self.available.contains(id))
            || self
                .binding
                .videos
                .iter()
                .any(|id| !self.binding.choices.contains(&(*id, Kind::Video)))
            || self
                .binding
                .audios
                .iter()
                .any(|id| !self.binding.choices.contains(&(*id, Kind::Audio)))
    }

    pub(super) fn has_description(&self) -> bool {
        !self.text_ids.is_empty() || !self.prompt.text.trim().is_empty()
    }

    pub(super) fn prompt_error(&self, s: &Studio) -> Option<String> {
        if self.revision != s.session.revision {
            return Some("画布已变化，请返回重新核对参考内容".into());
        }
        if let Some(operation) = self.operation {
            return (operation == Capability::Inpaint && self.prompt.text.trim().is_empty())
                .then(|| "请返回编辑，填写局部重绘的修改要求".to_owned());
        }
        if self.kind == Kind::Video
            && self.video_mode == paida_core::render::VideoMode::FirstLastFrame
        {
            if self.uploads.is_empty() {
                return Some("首尾帧模式请至少选择一张首帧图片。".into());
            }
            if self.uploads.len() > 2 {
                return Some("首尾帧模式最多选择首帧和尾帧共 2 张图片。".into());
            }
            if paida_core::render::has_image_mentions(&self.prompt.text) {
                return Some("首尾帧模式不使用 @图片 标记，请移除标记或切回全能参考。".into());
            }
        }
        if self.has_missing_materials() {
            return Some("引用中有已断开的素材，请重新连接或移除这些引用。".into());
        }
        if !self.typed(&s.session.services)
            && (!self.binding.videos.is_empty()
                || !self.binding.audios.is_empty()
                || paida_core::render::video_mentions(&self.prompt.text)
                    .next()
                    .is_some()
                || paida_core::render::audio_mentions(&self.prompt.text)
                    .next()
                    .is_some())
        {
            return Some("当前模型不支持音视频参考，请更换模型或移除引用。".into());
        }
        if self.typed(&s.session.services) {
            match self.capability(&s.session.services) {
                Capability::ReferenceToVideo
                    if self.uploads.is_empty()
                        && self.pack_asset_count == 0
                        && self.first_frame_id.is_none()
                        && self.binding.audios.is_empty()
                        && self.binding.videos.is_empty() =>
                {
                    return Some("全能参考至少需要一份素材，请勾选图片、视频或音频。".into());
                }
                Capability::FirstLastFrame if self.uploads.len() == 1 => {
                    return Some("此模型需要首尾两帧，请再指定尾帧。".into());
                }
                Capability::Edit if self.uploads.is_empty() => {
                    return Some("图生图请至少选择一张图片。".into());
                }
                _ => {}
            }
        }
        if !self.has_description() {
            return Some(
                if self.uploads.is_empty() {
                    "请填写提示词或选中一条文字参考。"
                } else {
                    "当前接口还需要文字描述，请补充提示词或选中文字参考。"
                }
                .to_owned(),
            );
        }
        self.resolved_prompt(s).err()
    }

    fn resolved_prompt(&self, s: &Studio) -> Result<String, String> {
        if let Some(est) = self.cached_approved(&s.session.services)
            && !est.wire_prompt.is_empty()
        {
            return Ok(est.wire_prompt.clone());
        }
        let profile = s.session.services.resolve(
            self.capability(&s.session.services),
            self.selected.as_deref(),
        )?;
        if self.typed(&s.session.services) {
            return s.session.preview_workflow_prompt(
                self.id,
                &self.prompt.text,
                &self.text_ids,
                &self.uploads,
                &self.binding.videos,
                &self.binding.audios,
            );
        }
        s.session.preview_media_prompt(
            self.id,
            &self.prompt.text,
            &self.text_ids,
            &self.uploads,
            profile.driver,
        )
    }
}

pub(super) fn preview_trigger() -> El {
    kit::action(
        "review-preview",
        "查看实际参数及完整提示词",
        108.,
        metrics::HIT,
        |s: &mut Studio, tx| {
            if let Some(review) = s.gen_ui.review.as_mut() {
                review.preview_open = true;
                tx.focus("review-preview-back", true);
                tx.instant();
            }
        },
    )
    .radius(radius::ELEMENT)
    .hover(c(tone::ROW.hover))
    .press(c(tone::ROW.pressed))
    .center()
    .child(
        row()
            .items_center()
            .gap(space::XXS)
            .child(caption(
                "参数与全文",
                font::CAPTION,
                font::MEDIUM,
                tone::BLUE,
            ))
            .child(scaled("right", font::CAPTION, tone::BLUE)),
    )
}

pub(super) fn text_tile(s: &Studio, r: &Review, id: Id, w: f32, h: f32) -> El {
    let Some(node) = s.session.board.get(id) else {
        return el().size(w, h);
    };
    let order = r.text_ids.iter().position(|&x| x == id);
    let on = order.is_some();
    let hint = format!(
        "{} · {} 字 · {}",
        node.title,
        node.prompt.trim().chars().count(),
        if on {
            "点击取消本次引用"
        } else {
            "点击加入本次引用"
        }
    );
    let k = format!("review-text-{id}");
    let mut tile = kit::action(&k, &hint, w, h, move |s: &mut Studio, tx| {
        if let Some(r) = s.gen_ui.review.as_mut() {
            if let Some(pos) = r.text_ids.iter().position(|&x| x == id) {
                r.text_ids.remove(pos);
            } else if r.text_choices.contains(&id) {
                r.text_ids.push(id);
            }
            r.error.clear();
            r.invalidate_plan();
            s.refresh_review_plan();
            tx.instant();
        }
    })
    .role("checkbox")
    .checked(on)
    .radius(radius::CONTROL)
    .fill(c(if on { tone::ACCENT_SOFT } else { tone::SURF }))
    .border(space::HAIR, c(if on { tone::BLUE } else { tone::EDGE }))
    .hover(c(tone::ROW.hover))
    .press(c(tone::ROW.pressed))
    .child(
        scaled(
            "text",
            metrics::LABEL_ICON,
            if on { tone::BLUE } else { tone::LESS },
        )
        .absolute(space::XS, space::XS),
    )
    .child(
        caption(
            node.title.clone(),
            font::MICRO,
            font::MEDIUM,
            if on { tone::INK } else { tone::LESS },
        )
        .max_w(w - 2. * space::XS)
        .single_line()
        .truncate_fade()
        .absolute(space::XS, h - space::XL),
    );
    if let Some(i) = order {
        tile = tile.child(
            el().size(space::LG, space::LG)
                .radius(radius::CONTROL)
                .fill(c(tone::BLUE))
                .center()
                .absolute(w - space::XL, space::XXS)
                .child(label((i + 1).to_string(), font::CAPTION, tone::ON_PRIMARY)),
        );
    }
    paida_ui::hint::<Studio>(tile, &k, &hint)
}

pub(super) fn preview(s: &Studio, review: &Review, w: f32, h: f32) -> El {
    let approved = review.cached_approved(&s.session.services);
    let text = if let Some(error) = review.prompt_error(s) {
        error
    } else if let Some(est) = approved
        && !est.wire_prompt.is_empty()
    {
        est.wire_prompt.clone()
    } else {
        review.resolved_prompt(s).unwrap_or_else(|error| error)
    };
    let sources = format!(
        "文字 {} · 图片 {} · 视频 {} · 音频 {}  |  参考视频仅发送画面",
        review.text_ids.len(),
        review.uploads.len() + review.pack_asset_count,
        review.binding.videos.len(),
        review.binding.audios.len()
    );
    let mut summary = sources;
    if let Some(plan) = review
        .cached_quote(&s.session.services)
        .and_then(|c| c.workflow.as_ref())
    {
        let params = shot_ui::plan_lines(plan).join("\n");
        summary.push('\n');
        summary.push_str(&params);
    }
    if let Some(est) = approved {
        let details = shot_ui::continuity::preview_details(s, est);
        if !details.is_empty() {
            summary.push('\n');
            summary.push_str(&details);
        }
    } else if let Some(err) = review
        .cached_quote(&s.session.services)
        .and_then(|c| c.plan_error.as_deref())
    {
        summary.push_str(&format!("\n预检提示：{err}"));
    }
    shot_ui::wire_sheet("review-preview", &text, Some(&summary), w, h, |s, tx| {
        if let Some(r) = s.gen_ui.review.as_mut() {
            r.preview_open = false;
        }
        tx.focus("review-preview", true);
        tx.instant();
    })
}
