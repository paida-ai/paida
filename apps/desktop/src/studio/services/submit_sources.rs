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
    pub(super) fn has_description(&self) -> bool {
        !self.text_ids.is_empty() || !self.prompt.text.trim().is_empty()
    }

    pub(super) fn prompt_error(&self, s: &Studio) -> Option<String> {
        if self.operation.is_some() {
            return None;
        }
        if self.revision != s.session.revision {
            return Some("画布已变化，请返回重新核对参考内容".into());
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
        let profile = s
            .session
            .services
            .resolve(self.capability(&s.session.services), self.selected.as_deref())?;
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
        "预览发给模型的完整提示词",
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
                "预览发送内容",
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
    let width = 656_f32.min(w - 2. * space::SM);
    let height = 584_f32.min(h - 2. * space::XL);
    let inner = width - 2. * space::XL;
    let text = if let Some(error) = review.prompt_error(s) {
        error
    } else {
        review.resolved_prompt(s).unwrap_or_else(|error| error)
    };
    let sources = format!(
        "文字参考 {} 条，图片 {} 张。上游正文按编号排列，节点提示词放在最后。",
        review.text_ids.len(),
        review.uploads.len()
    );
    let back = kit::button(
        "review-preview-back",
        "返回确认",
        108.,
        metrics::ROW,
        false,
        true,
        |s: &mut Studio, tx| {
            if let Some(r) = s.gen_ui.review.as_mut() {
                r.preview_open = false;
            }
            tx.focus("review-preview", true);
            tx.instant();
        },
    );
    el().size(w, h).fill(c(tone::BG)).center().child(
        el().key("review-preview-card")
            .role("dialog")
            .label("发送内容")
            .size(width, height)
            .radius(radius::PANEL)
            .fill(c(tone::PANEL))
            .child(
                caption("发送内容", font::TITLE, font::BOLD, tone::INK)
                    .absolute(space::XL, space::LG),
            )
            .child(
                label(sources, font::CAPTION, tone::SECONDARY)
                    .max_w(inner)
                    .single_line()
                    .truncate_fade()
                    .absolute(space::XL, 56.),
            )
            .child(
                rune::col()
                    .key("review-preview-scroll")
                    .absolute(space::XL, 88.)
                    .size(inner, height - 168.)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .clip_rounded(radius::ELEMENT)
                    .child(
                        label(text, font::CONTROL, tone::INK)
                            .key("review-preview-body")
                            .max_w(inner - space::XS)
                            .wrap()
                            .shrink_by(0.),
                    ),
            )
            .child(back.absolute(width - 108. - space::XL, height - space::XL - metrics::ROW)),
    )
}
