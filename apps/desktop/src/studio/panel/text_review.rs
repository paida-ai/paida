//! Optional writing inputs. Opening, changing or closing these options never submits.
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

pub(super) struct Options {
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

impl Options {
    fn valid(&self, s: &Studio) -> bool {
        s.session.revision == self.revision
            && self.catalogue == s.writing_catalogue_revision()
            && s.draft.owner == Some(self.args.node_id)
            && s.current() == Some(self.args.node_id)
            && s.board.active_canvas_id() == self.plan.canvas_id
    }
}

impl Studio {
    fn writing_request(&mut self, node: Id, tx: &mut Tx) -> Option<GenerateText> {
        self.sync_text();
        if self.project_transition_pending()
            || self.current() != Some(node)
            || self.draft.owner != Some(node)
            || self.draft.card.options.is_some()
            || self.instruction(node).is_composing()
            || self.session.jobs.waiting(node)
        {
            return None;
        }
        let instruction = self.instruction(node).text.clone();
        if instruction.trim().is_empty() {
            tx.focus("node-prompt", false);
            return None;
        }
        let (models, index) = self.writing_models(node);
        let Some(model) = models.get(index) else {
            self.open_settings(crate::studio::services::SettingsSection::TextModels);
            return None;
        };
        let mut args = GenerateText {
            node_id: node,
            service: Some(model.service_id.clone()),
            model: Some(model.model_id.clone()),
            instruction,
            reasoning_level: self.writing_level(node, model).map(str::to_owned),
            references: self.board.inputs(node),
            ..GenerateText::default()
        };
        if let Some(options) = &self.draft.card.scope {
            args.include_current = options.args.include_current;
            args.include_images = options.args.include_images;
            if !options.valid(self)
                || args.service != options.args.service
                || args.model != options.args.model
                || self.session.plan_text(&args).as_ref().ok() != Some(&options.plan)
            {
                self.draft.card.scope = None;
                self.session
                    .jobs
                    .note("模型、正文或参考已变化，请重新选择写作选项");
                tx.instant();
                return None;
            }
        }
        Some(args)
    }

    pub(super) fn submit_text_node(&mut self, node: Id, tx: &mut Tx) {
        if tx.key_repeat() {
            return;
        }
        let Some(mut args) = self.writing_request(node, tx) else {
            return;
        };
        args.confirm = true;
        let access = Access {
            write: true,
            allow_generation: true,
            allow_director: true,
            read_media: args.include_images,
            ..Access::default()
        };
        // generate_text performs local validation and starts a single bound job.
        // A failed validation leaves the editor and its choices available.
        let submit = Request::checked(
            access,
            Operation::TextGenerate(args),
            Some(self.session.revision),
        )
        .and_then(|request| self.commit_command(request));
        match submit {
            Ok(_) => {
                self.draft.card.scope = None;
                self.draft.expanded = false;
                self.draft.close_popover();
                self.shell.clear_hints();
                tx.blur();
            }
            Err(err) => self.session.jobs.note(err),
        }
        tx.instant();
    }

    pub(super) fn open_text_options(&mut self, node: Id, tx: &mut Tx) {
        let Some(args) = self.writing_request(node, tx) else {
            return;
        };
        let (models, index) = self.writing_models(node);
        let (Some(model), Some(target)) = (models.get(index), self.board.get(node)) else {
            return;
        };
        let plan = match self.session.plan_text(&args) {
            Ok(p) => p,
            Err(err) => {
                self.session.jobs.note(err);
                tx.instant();
                return;
            }
        };
        let media = args
            .references
            .iter()
            .filter_map(|id| self.board.get(*id))
            .any(|n| {
                n.image.is_some()
                    || n.roll.main().is_some()
                    || n.stage.as_ref().is_some_and(|st| st.poster.is_some())
            });
        let options = Options {
            strength: (!model.reasoning_levels.is_empty())
                .then(|| shell::writing_level_label(args.reasoning_level.as_deref()).to_owned()),
            args,
            plan,
            revision: self.session.revision,
            catalogue: self.writing_catalogue_revision(),
            title: target.title.clone(),
            provider: model.display_service().to_owned(),
            model: model.display_model().to_owned(),
            original: !target.prompt.trim().is_empty(),
            media,
            vision: model.supports_vision,
            scope_warning: None,
        };
        self.draft.close_popover();
        self.draft.card.options = Some(options);
        self.shell.clear_hints();
        tx.focus("text-options-done", true);
        tx.instant();
    }

    pub(super) fn dismiss_text_options(&mut self, tx: &mut Tx) {
        self.draft.card.options = None;
        tx.focus("node-prompt", false);
        tx.instant();
    }

    pub(super) fn toggle_writing_scope(&mut self, images: bool, tx: &mut Tx) {
        let Some(mut options) = self.draft.card.options.take() else {
            return;
        };
        if options.valid(self) {
            let mut args = options.args.clone();
            if images {
                args.include_images = !args.include_images;
            } else {
                args.include_current = !args.include_current;
            }
            match self.session.plan_text(&args) {
                Ok(plan) => {
                    options.args = args;
                    options.plan = plan;
                    options.scope_warning = None;
                }
                Err(e) => {
                    options.scope_warning = Some(format!("未添加该参考，原发送范围不变。{e}"))
                }
            }
        }
        self.draft.card.options = Some(options);
        tx.instant();
    }

    fn save_text_options(&mut self, tx: &mut Tx) {
        let Some(options) = self.draft.card.options.take() else {
            return;
        };
        if !options.valid(self) {
            self.draft.card.scope = None;
            self.session
                .jobs
                .note("节点或模型已变化，请重新选择写作选项");
        } else {
            self.draft.card.scope =
                (options.args.include_images || options.args.include_current).then_some(options);
        }
        self.dismiss_text_options(tx);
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

pub(super) fn overlay(s: &Studio, options: &Options, w: f32, h: f32) -> El {
    let valid = options.valid(s);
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
        "text-options-model",
        format!("{} · {}", options.provider, options.model),
        tone::INK,
    );
    if let Some(level) = &options.strength {
        line(
            "text-options-strength",
            format!("思考强度  {level}"),
            tone::INK,
        );
    }
    let summary = options
        .args
        .instruction
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    line(
        "text-options-instruction",
        format!("指令  {summary}"),
        tone::SECONDARY,
    );
    let names: Vec<_> = options
        .plan
        .sources
        .iter()
        .filter(|v| v.node_id != options.args.node_id)
        .map(|v| v.title.as_str())
        .collect();
    if !names.is_empty() {
        line(
            "text-options-sources",
            format!("参考  {} 个 · {}", names.len(), names.join("、")),
            tone::SECONDARY,
        );
    }
    if options.original {
        content = content.child(toggle(
            "text-include-body",
            "附上当前正文用于改写",
            options.args.include_current,
            false,
            inner,
        ));
        size += metrics::HIT + space::XXS;
    }
    if options.media && options.vision {
        let name = if options.args.include_images {
            format!("附带图片与视频封面（{} 张）", options.plan.image_count)
        } else {
            "附带图片与视频封面".to_string()
        };
        content = content.child(toggle(
            "text-include-images",
            &name,
            options.args.include_images,
            true,
            inner,
        ));
        size += metrics::HIT + space::XXS;
    }
    let message = if !valid {
        Some("节点或模型已变化，请返回后重试")
    } else {
        options.scope_warning.as_deref()
    };
    let note = if options.original {
        "完成后替换本节点正文，可撤销。"
    } else {
        "完成后写入本节点，可撤销。"
    };
    let height = size + 194.;
    let x = (w - width) * 0.5;
    let y = ((h + metrics::TITLE_BAR - height) * 0.5).max(space::XS);
    let prompt = message.unwrap_or("选项仅用于本次写作，点击画布上的生成按钮才会发送。");
    let mut card = rect(x, y, width, height, radius::PANEL, tone::MENU)
        .key("text-options-card")
        .role("dialog")
        .label("写作选项")
        .elevation(tone::POPOVER_SHADOW)
        .border(space::HAIR, c(tone::EDGE_SOFT))
        .child(super::panel_backing(width, height).on_press(|_: &mut Studio| {}))
        .child(
            caption("写作选项", font::SECTION, font::BOLD, tone::INK)
                .absolute(space::LG, space::LG),
        )
        .child(
            label(&options.title, font::CAPTION, tone::LESS)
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
            .key("text-options-note")
            .max_w(inner)
            .single_line()
            .truncate_fade()
            .absolute(space::LG, size + 100.),
        );
    let by = height - space::LG - metrics::ROW;
    card = card.child(
        kit::button(
            "text-options-done",
            "完成",
            inner,
            metrics::ROW,
            true,
            valid,
            |s: &mut Studio, tx| s.save_text_options(tx),
        )
        .absolute(space::LG, by),
    );
    el().size(w, h)
        .absolute(0., 0.)
        .modal_tx(true, |s: &mut Studio, tx| s.dismiss_text_options(tx))
        .child(
            shell::scrim(w, h)
                .fill(c(tone::SCRIM).alpha(metrics::TEXT_SCRIM_ALPHA))
                .on_press(|s: &mut Studio, tx: &mut Tx| s.dismiss_text_options(tx)),
        )
        .child(card)
}
