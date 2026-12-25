//! Freeze the node, provider and explicit inputs before displaying a consent sheet.
use super::*;
use paida_core::writing::{GenerateText, TextPlan};
use paida_service::{Access, Operation, dispatch::Request};
use paida_ui::{
    appearance::Elevation,
    controls as kit,
    glyph::scaled,
    paint::{caption, rect},
    tokens::{font, metrics, radius, space},
};

pub(super) struct Review {
    args: GenerateText,
    plan: TextPlan,
    revision: u64,
    catalogue: u64,
    title: String,
    model: String,
    provider: String,
    strength: Option<String>,
    original: bool,
    vision: bool,
    media: bool,
    scope_warning: Option<String>,
}

impl Review {
    fn valid(&self, s: &Studio) -> bool {
        s.session.revision == self.revision
            && self.catalogue == s.writing_catalogue_revision()
            && s.draft.owner == Some(self.args.node_id)
            && s.current() == Some(self.args.node_id)
            && s.instruction(self.args.node_id).text == self.args.instruction
            && s.board.active_canvas_id() == self.plan.canvas_id
    }
}

impl Studio {
    pub(super) fn review_text(&mut self, node: Id, tx: &mut Tx) {
        self.sync_text();
        if self.current() != Some(node)
            || self.draft.owner != Some(node)
            || self.draft.card.review.is_some()
            || self.instruction(node).is_composing()
            || self.session.jobs.waiting(node)
        {
            return;
        }
        let instruction = self.instruction(node).text.clone();
        if instruction.trim().is_empty() {
            tx.focus("node-prompt", false);
            return;
        }
        let (models, index) = self.writing_models(node);
        let Some(model) = models.get(index) else {
            self.open_settings(crate::studio::services::SettingsSection::TextModels);
            return;
        };
        let Some(target) = self.board.get(node) else {
            return;
        };
        let original = !target.prompt.trim().is_empty();
        let level = self.writing_level(node, model);
        let strength = (!model.reasoning_levels.is_empty())
            .then(|| shell::writing_level_label(level).to_owned());
        let references = self.board.inputs(node);
        let media = references
            .iter()
            .filter_map(|id| self.board.get(*id))
            .any(|n| n.image.is_some() || n.roll.main().is_some());
        let args = GenerateText {
            node_id: node,
            service: Some(model.service_id.clone()),
            model: Some(model.model_id.clone()),
            instruction,
            reasoning_level: level.map(str::to_owned),
            include_current: false,
            references,
            ..GenerateText::default()
        };
        let plan = match self.session.plan_text(&args) {
            Ok(p) => p,
            Err(err) => {
                self.session.jobs.note(err);
                tx.instant();
                return;
            }
        };
        let review = Review {
            args,
            plan,
            revision: self.session.revision,
            catalogue: self.writing_catalogue_revision(),
            title: target.title.clone(),
            provider: model.display_service().to_owned(),
            model: model.display_model().to_owned(),
            strength,
            original,
            media,
            vision: model.supports_vision,
            scope_warning: None,
        };
        self.draft.close_popover();
        self.draft.card.review = Some(review);
        self.shell.clear_hints();
        tx.focus("text-cancel-send", true);
        tx.instant();
    }

    pub(super) fn dismiss_text_review(&mut self, tx: &mut Tx) {
        self.draft.card.review = None;
        tx.focus("node-prompt", false);
        tx.instant();
    }

    pub(super) fn toggle_writing_scope(&mut self, images: bool, tx: &mut Tx) {
        let Some(mut review) = self.draft.card.review.take() else {
            return;
        };
        if review.valid(self) {
            let mut args = review.args.clone();
            if images {
                args.include_images = !args.include_images;
            } else {
                args.include_current = !args.include_current;
            }
            match self.session.plan_text(&args) {
                Ok(plan) => {
                    review.args = args;
                    review.plan = plan;
                    review.scope_warning = None;
                }
                Err(e) => review.scope_warning = Some(format!("未添加该参考，原发送范围不变。{e}")),
            }
        }
        self.draft.card.review = Some(review);
        tx.instant();
    }

    fn confirm_writing(&mut self, tx: &mut Tx) {
        let Some(review) = self.draft.card.review.take() else {
            return;
        };
        let submit = || -> std::result::Result<(), String> {
            if !review.valid(self) || self.session.plan_text(&review.args)? != review.plan {
                return Err("内容或模型已变化，请重新核对".into());
            }
            let mut args = review.args;
            args.confirm = true;
            let access = Access {
                write: true,
                allow_generation: true,
                allow_director: true,
                read_media: args.include_images,
                ..Access::default()
            };
            let request =
                Request::checked(access, Operation::TextGenerate(args), Some(review.revision))?;
            self.commit_command(request)?;
            self.draft.expanded = false;
            Ok(())
        };
        if let Err(e) = submit() {
            self.session.jobs.note(e);
        }
        tx.blur();
        tx.instant();
    }
}

fn toggle(key: &str, title: &str, on: bool, images: bool, width: f32) -> El {
    kit::action(
        key,
        title,
        width,
        metrics::HIT,
        move |s: &mut Studio, tx| s.toggle_writing_scope(images, tx),
    )
    .role("checkbox")
    .checked(on)
    .radius(radius::ELEMENT)
    .hover(c(tone::ROW.hover))
    .press(c(tone::ROW.pressed))
    .child(
        rect(
            space::XXS,
            space::XS,
            space::MD,
            space::MD,
            radius::CHIP,
            if on { tone::BLUE } else { tone::SURF },
        )
        .border(
            space::HAIR,
            c(if on { tone::BLUE } else { tone::EDGE_STRONG }),
        )
        .center()
        .child(if on {
            scaled("check", font::CAPTION, tone::ON_PRIMARY)
        } else {
            el()
        }),
    )
    .child(
        label(title, font::BODY, tone::INK)
            .single_line()
            .max_w(width - space::XXL)
            .truncate_fade()
            .absolute(space::XL + space::XXS, space::XS),
    )
}

pub(super) fn overlay(s: &Studio, review: &Review, w: f32, h: f32) -> El {
    let valid = review.valid(s);
    let width = metrics::TEXT_REVIEW_WIDTH.min(w - 2. * space::MD);
    let inner = width - 2. * space::LG;
    let row_height = space::XL;
    let mut content = rune::col().w(inner).gap(space::XXS);
    let mut size = 0.;
    let mut line = |key: &'static str, value: String, color| {
        let item = label(&value, font::BODY, color)
            .key(key)
            .single_line()
            .max_w(inner)
            .truncate_fade();
        size += row_height;
        let row = row().size(inner, space::LG).items_center().child(item);
        content =
            std::mem::replace(&mut content, el()).child(paida_ui::hint::<Studio>(row, key, &value));
    };
    line(
        "text-review-model",
        format!("{} · {}", review.provider, review.model),
        tone::INK,
    );
    if let Some(level) = &review.strength {
        line(
            "text-review-strength",
            format!("思考强度  {level}"),
            tone::INK,
        );
    }
    let summary = review
        .args
        .instruction
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    line(
        "text-review-instruction",
        format!("指令  {summary}"),
        tone::SECONDARY,
    );
    let names: Vec<_> = review
        .plan
        .sources
        .iter()
        .filter(|v| v.node_id != review.args.node_id)
        .map(|v| v.title.as_str())
        .collect();
    if !names.is_empty() {
        line(
            "text-review-sources",
            format!("参考  {} 个 · {}", names.len(), names.join("、")),
            tone::SECONDARY,
        );
    }
    if review.original {
        content = content.child(toggle(
            "text-include-body",
            "附上当前正文用于改写",
            review.args.include_current,
            false,
            inner,
        ));
        size += metrics::HIT + space::XXS;
    }
    if review.media && review.vision {
        let name = if review.args.include_images {
            format!("附带图片与视频封面（{} 张）", review.plan.image_count)
        } else {
            "附带图片与视频封面".to_string()
        };
        content = content.child(toggle(
            "text-include-images",
            &name,
            review.args.include_images,
            true,
            inner,
        ));
        size += metrics::HIT + space::XXS;
    }
    let message = if !valid {
        Some("节点或模型已变化，请取消后重试")
    } else {
        review.scope_warning.as_deref()
    };
    let note = if review.original {
        "完成后替换本节点正文，可撤销。"
    } else {
        "完成后写入本节点，可撤销。"
    };
    let height = size + 194.;
    let x = (w - width) * 0.5;
    let y = ((h + metrics::TITLE_BAR - height) * 0.5).max(space::XS);
    let prompt = message.unwrap_or("仅发送上面列出的内容，外部服务可能计费。");
    let bw = (inner - space::XS) * 0.5;
    let mut card = rect(x, y, width, height, radius::PANEL, tone::MENU)
        .key("text-review-card")
        .role("dialog")
        .label("确认生成文本")
        .elevation(tone::POPOVER_SHADOW)
        .border(space::HAIR, c(tone::EDGE_SOFT))
        .child(super::panel_backing(width, height).on_press(|_: &mut Studio| {}))
        .child(
            caption("确认生成文本", font::SECTION, font::BOLD, tone::INK)
                .absolute(space::LG, space::LG),
        )
        .child(
            label(&review.title, font::CAPTION, tone::LESS)
                .single_line()
                .truncate_fade()
                .max_w(inner - 130.)
                .absolute(space::LG + 118., space::XL),
        )
        .child(content.absolute(space::LG, 56.))
        .child(rect(
            space::LG,
            size + 62.,
            inner,
            space::HAIR,
            0.,
            tone::EDGE,
        ))
        .child(label(note, font::BODY, tone::INK).absolute(space::LG, size + 76.))
        .child(
            label(
                prompt,
                font::CAPTION,
                if message.is_some() {
                    tone::DANGER
                } else {
                    tone::LESS
                },
            )
            .key("text-review-note")
            .max_w(inner)
            .single_line()
            .truncate_fade()
            .absolute(space::LG, size + 100.),
        );
    let by = height - space::LG - metrics::ROW;
    card = card
        .child(
            kit::button(
                "text-cancel-send",
                "取消",
                bw,
                metrics::ROW,
                false,
                true,
                |s: &mut Studio, tx| s.dismiss_text_review(tx),
            )
            .absolute(space::LG, by),
        )
        .child(
            kit::button(
                "text-confirm-send",
                "确认生成",
                bw,
                metrics::ROW,
                true,
                valid,
                |s: &mut Studio, tx| s.confirm_writing(tx),
            )
            .absolute(space::LG + bw + space::XS, by),
        );
    el().size(w, h)
        .absolute(0., 0.)
        .modal_tx(true, |s: &mut Studio, tx| s.dismiss_text_review(tx))
        .child(
            shell::scrim(w, h)
                .fill(c(tone::SCRIM).alpha(metrics::TEXT_SCRIM_ALPHA))
                .on_press(|s: &mut Studio, tx: &mut Tx| s.dismiss_text_review(tx)),
        )
        .child(card)
}
