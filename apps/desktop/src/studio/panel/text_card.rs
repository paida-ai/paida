//! The card is the document. Its lower composer is a separate, tab-local
//! writing instruction. Only the final successful write enters project history.
use super::*;
use crate::canvas::{AssetRole, Id};
use paida_ui::{
    appearance::Elevation,
    controls::{self as kit, Style},
    paint::{caption, rect, text_viewport},
    tokens::{drama, font, metrics, radius, space},
};
use rune::{TextStyle, text_input};

pub(super) struct Card {
    pub inline: bool,
    pub fullscreen: bool,
    pub options: Option<super::text_review::Options>,
    pub scope: Option<super::text_review::Options>,
    empty: TextEdit,
}

impl Default for Card {
    fn default() -> Self {
        Self {
            inline: false,
            fullscreen: false,
            options: None,
            scope: None,
            empty: TextEdit::new("").with_return_inserts_newline(true),
        }
    }
}

impl Studio {
    pub(in crate::studio) fn text_card_busy(&self) -> bool {
        let card = &self.draft.card;
        card.inline
            || card.fullscreen
            || card.options.is_some()
            || self.draft.owner.is_some_and(|id| {
                self.board
                    .get(id)
                    .is_some_and(|n| self.separate_instruction(n))
                    && self.instruction(id).focused
            })
    }

    pub(in crate::studio) fn prompt_composing(&self) -> bool {
        self.draft.input.is_composing()
            || self.draft.owner.is_some_and(|id| {
                self.board
                    .get(id)
                    .is_some_and(|n| self.separate_instruction(n))
                    && self.instruction(id).is_composing()
            })
    }

    pub(super) fn separate_instruction(&self, n: &Node) -> bool {
        self.shell.enabled && self.shell.work.stage.on_canvas() && n.kind == Kind::Text
    }

    pub(in crate::studio) fn instruction(&self, id: Id) -> &TextEdit {
        self.shell
            .work
            .instructions
            .get(&(self.board.active_canvas_id(), id))
            .unwrap_or(&self.draft.card.empty)
    }

    pub(super) fn instruction_mut(&mut self, id: Id) -> &mut TextEdit {
        let canvas = self.board.active_canvas_id();
        self.shell
            .work
            .instructions
            .entry((canvas, id))
            .or_insert_with(|| TextEdit::new("").with_return_inserts_newline(true))
    }

    pub(in crate::studio) fn edit_text_card(&mut self, id: Id, enlarged: bool, tx: &mut Tx) {
        if self.current() != Some(id) || self.board.get(id).is_none_or(|n| n.kind != Kind::Text) {
            return;
        }
        self.sync_text();
        if self.session.jobs.text_task(id).is_some() {
            self.session.jobs.note("正在生成，停止后可编辑正文");
            return;
        }
        let node = self.session.node(id).unwrap();
        let zoom = self.board.view.zoom;
        let full = enlarged || zoom < 0.55 || node.size[0].min(node.size[1]) * zoom < 106.;
        self.draft.close_popover();
        self.draft.expanded = false;
        self.draft.card.inline = !full;
        self.draft.card.fullscreen = full;
        self.draft.input.set_return_inserts_newline(true);
        self.draft.input.set_caret(self.draft.input.text.len());
        tx.focus("text-body-input", false);
        tx.instant();
    }

    pub(in crate::studio) fn finish_text_card(&mut self, tx: &mut Tx) {
        self.sync_text();
        self.draft.card.fullscreen = false;
        self.draft.card.inline = false;
        self.draft.group = None;
        tx.blur();
        tx.instant();
    }

    pub(in crate::studio) fn text_card_keys(&mut self, e: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if self.draft.card.options.is_some() {
            if e.key == Key::Escape {
                self.dismiss_text_options(tx);
                return Some(true);
            }
            if matches!(&e.key, Key::Text(k) if k == " ") {
                match tx.focused() {
                    Some("text-include-body") => self.toggle_writing_scope(false, tx),
                    Some("text-include-images") => self.toggle_writing_scope(true, tx),
                    _ => {}
                }
                return Some(true);
            }
            return Some(!matches!(e.key, Key::Enter | Key::Tab));
        }
        let editing = self.draft.card.inline || self.draft.card.fullscreen;
        if editing && (self.draft.card.fullscreen || tx.focused() == Some("text-body-input")) {
            if self.draft.input.is_composing() {
                return Some(false);
            }
            if e.key == Key::Escape || (e.key == Key::Enter && (e.mods.ctrl || e.mods.cmd)) {
                self.finish_text_card(tx);
                return Some(true);
            }
            return Some(false);
        }
        if tx.focused() == Some("node-prompt")
            && let Some(id) = self.draft.owner
            && self
                .board
                .get(id)
                .is_some_and(|n| self.separate_instruction(n))
        {
            if self.instruction(id).is_composing() {
                return Some(false);
            }
            if !self.draft.popover_open() && e.key == Key::Enter && (e.mods.ctrl || e.mods.cmd) {
                self.submit_text_node(id, tx);
                return Some(true);
            }
        }
        None
    }

    pub(in crate::studio) fn text_card_content(
        &self,
        card: El,
        id: Id,
        [width, height]: [f32; 2],
        pad: f32,
        size: f32,
        original: &str,
    ) -> El {
        let w = (width - 2. * pad).max(1.);
        let h = (height - 2. * pad).max(1.);
        if self.draft.owner == Some(id) && self.draft.card.inline {
            return card.child(body_field(self, w, h, size, true).absolute(pad, pad));
        }
        if let Some(task) = self.session.jobs.text_task(id) {
            return writing_progress(self, card, id, task, [width, height], pad, size);
        }
        if self.drama_canvas()
            && let Some(node) = self.board.get(id)
        {
            if node.role() == AssetRole::Storyboard {
                return crate::studio::shell::storyboard_card(self, node, card, [width, height]);
            }
            if node.role() == AssetRole::Script && original.is_empty() {
                return self.blank_script(card, node, [width, height]);
            }
            if node.role() == AssetRole::Plain && original.is_empty() {
                return self.blank_text(card, node, [width, height]);
            }
            return drama_text(card, node, original, [w, h], pad, size);
        }
        let value = if original.is_empty() {
            "双击编辑文本"
        } else {
            original
        };
        let ink = if original.is_empty() {
            tone::SUBTLE
        } else {
            tone::INK
        };
        card.child(
            el().size(w, h)
                .clip_rounded(0.)
                .child(
                    label(value, size, ink)
                        .key(format!("node-content-{id}"))
                        .max_w(w)
                        .wrap()
                        .shrink_by(0.),
                )
                .absolute(pad, pad),
        )
    }

    pub(in crate::studio) fn writing_overlay(&self, w: f32, h: f32) -> Option<El> {
        if let Some(review) = &self.draft.card.options {
            return Some(super::text_review::overlay(self, review, w, h));
        }
        if !self.draft.card.fullscreen {
            return None;
        }
        let node = self.board.get(self.draft.owner?)?;
        let cw = (w - 2. * space::XL).min(824.);
        let ch = (h - metrics::TITLE_BAR - 2. * space::XL).min(720.);
        let x = (w - cw) * 0.5;
        let y = (h + metrics::TITLE_BAR - ch) * 0.5;
        let inner = cw - 2. * space::XL;
        let top = metrics::COMMAND + space::LG;
        let panel = rect(x, y, cw, ch, radius::PANEL, super::paper(node.paper))
            .key("text-document")
            .role("dialog")
            .label("编辑文本正文")
            .elevation(tone::POPOVER_SHADOW)
            .child(super::panel_backing(cw, ch).on_press(|_: &mut Studio| {}))
            .child(
                caption(&node.title, font::CONTROL, font::MEDIUM, tone::INK)
                    .single_line()
                    .max_w(inner - 100.)
                    .truncate_fade()
                    .absolute(space::XL, space::LG),
            )
            .child(
                kit::button(
                    "text-body-done",
                    "完成",
                    64.,
                    metrics::HIT,
                    true,
                    true,
                    |s: &mut Studio, tx| s.finish_text_card(tx),
                )
                .absolute(cw - 80., space::SM),
            )
            .child(
                body_field(self, inner, ch - top - space::XL, font::LEAD, false)
                    .absolute(space::XL, top),
            );
        Some(
            el().size(w, h)
                .absolute(0., 0.)
                .modal_tx(true, |s: &mut Studio, tx| s.finish_text_card(tx))
                .child(
                    shell::scrim(w, h)
                        .fill(c(tone::SCRIM).alpha(metrics::TEXT_SCRIM_ALPHA))
                        .on_press(|s: &mut Studio, tx: &mut Tx| s.finish_text_card(tx)),
                )
                .child(panel),
        )
    }
}

/// These are editing prompts, never synthetic screenplay content. The entire
/// original document remains the source for the composer, inline and full view.
fn writing_kind(role: AssetRole) -> (&'static str, &'static str, &'static str) {
    match role {
        AssetRole::Script => ("script", "编写剧本", "写下场景、人物动作和对白"),
        AssetRole::Storyboard => ("board", "编写分镜", "逐镜记录景别、画面和运镜"),
        AssetRole::Dialogue => ("wave", "编写对白", "按角色记录台词、语气和停顿"),
        AssetRole::Note => ("note", "写导演手记", "记录表演、调度和拍摄想法"),
        _ => ("text", "编辑文本", "双击编辑文本"),
    }
}

fn drama_text(card: El, node: &Node, original: &str, [w, h]: [f32; 2], pad: f32, size: f32) -> El {
    use paida_ui::glyph::scaled;
    let id = node.id;
    let role = node.role();
    let (icon, action, hint) = writing_kind(role);
    let scale = (size / font::BODY).min(1.5).min(w / 182.).min(h / 114.);
    let blank = original.is_empty();
    if blank && scale >= 0.48 {
        let width = 160. * scale;
        let height = metrics::ROW * scale;
        let button = kit::action(
            format!("card-write-{id}"),
            action,
            width,
            height,
            move |s: &mut Studio, tx| {
                if s.project_transition_pending()
                    || s.prompt_composing()
                    || s.board.get(id).is_none_or(|n| n.kind != Kind::Text)
                {
                    return;
                }
                if s.current() != Some(id) {
                    s.sync_text();
                    s.editor.selected_link = None;
                    s.session.selected = vec![id];
                    s.after_edit();
                }
                s.edit_text_card(id, false, tx);
            },
        )
        .center()
        .radius(radius::ELEMENT * scale)
        .fill(c(drama::CONTROL))
        .hover(c(drama::ACTION.hover))
        .press(c(drama::ACTION.pressed))
        .child(
            rune::row()
                .items_center()
                .gap(space::XS * scale)
                .child(scaled("pencil", font::SECTION * scale, drama::INK))
                .child(label(action, font::CONTROL * scale, drama::INK)),
        );
        return card.child(
            rune::col()
                .size(w, h)
                .absolute(pad, pad)
                .center()
                .gap(space::SM * scale)
                .child(scaled(icon, space::XXL * scale, drama::MUTED))
                .child(
                    label(hint, font::BODY * scale, drama::MUTED)
                        .key(format!("node-content-{id}"))
                        .max_w(w)
                        .single_line()
                        .truncate_fade(),
                )
                .child(button),
        );
    }
    let ink = if blank {
        drama::PLACEHOLDER
    } else {
        drama::INK
    };
    let mut area = el().size(w, h).absolute(pad, pad).clip_rounded(0.);
    let mut inset = 0.;
    let mut top = 0.;
    if !blank && scale >= 0.55 {
        match role {
            AssetRole::Script => {
                top = metrics::ROW * scale;
                area = area
                    .child(
                        rune::row()
                            .key(format!("card-heading-{id}"))
                            .absolute(0., 0.)
                            .items_center()
                            .gap(space::XS * scale)
                            .child(scaled(icon, font::SECTION * scale, drama::MUTED))
                            .child(label("剧本", font::BODY * scale, drama::MUTED)),
                    )
                    .child(
                        el().size(w, space::HAIR * scale)
                            .absolute(0., top - space::SM * scale)
                            .fill(c(drama::TRACK)),
                    );
            }
            AssetRole::Dialogue => {
                inset = space::MD * scale;
                area = area.child(
                    el().size(2. * scale, h)
                        .absolute(0., 0.)
                        .radius(space::HAIR * scale)
                        .fill(c(drama::TRACK_FILL)),
                );
            }
            AssetRole::Note => {
                inset = space::XL * scale;
                area =
                    area.child(scaled(icon, font::SECTION * scale, drama::MUTED).absolute(0., 0.));
            }
            _ => {}
        }
    }
    let text = if role == AssetRole::Plain && !blank {
        Studio::manuscript_preview(original, size)
    } else {
        label(if blank { hint } else { original }, size, ink)
    };
    card.child(
        area.child(
            text.key(format!("node-content-{id}"))
                .max_w((w - inset).max(1.))
                .wrap()
                .absolute(inset, top),
        ),
    )
}

fn body_field(s: &Studio, width: f32, height: f32, size: f32, inline: bool) -> El {
    let field = text_input(&s.draft.input, TextStyle::new(size, font::NORMAL))
        .key("text-body-input")
        .on_key_preview(|s: &mut Studio, key, tx| {
            if !s.draft.input.is_composing()
                && (key.key == Key::Escape
                    || key.key == Key::Enter && (key.mods.ctrl || key.mods.cmd))
            {
                s.finish_text_card(tx);
                return true;
            }
            false
        })
        .label("文本正文")
        .placeholder(
            if s.drama_canvas() {
                s.draft
                    .owner
                    .and_then(|id| s.board.get(id))
                    .map(|n| {
                        if n.role() == AssetRole::Plain {
                            "输入正文"
                        } else {
                            writing_kind(n.role()).2
                        }
                    })
                    .unwrap_or("输入正文")
            } else {
                "输入正文"
            },
            c(tone::PLACEHOLDER),
        )
        .color(c(tone::INK))
        .caret(c(tone::BLUE), c(tone::SELECTION))
        .on_edit(|s: &mut Studio| &mut s.draft.input)
        .on_focus_change(move |s: &mut Studio, focused, tx| {
            if inline && !focused && s.draft.card.inline {
                s.sync_text();
                s.draft.card.inline = false;
                s.draft.group = None;
                tx.instant();
            }
        });
    text_viewport("text-body-scroll", field, width, height)
}

pub(super) fn buttons(
    s: &Studio,
    n: &Node,
    pw: f32,
    y: f32,
    model: Option<(String, String, Option<String>)>,
    stop_in_panel: bool,
    mut panel: El,
) -> El {
    let id = n.id;
    let task = s.session.jobs.text_task(id);
    let instruction = s.instruction(id).text.trim();
    let has_body = !n.prompt.trim().is_empty();
    let has_input = !instruction.is_empty();
    let configured = model.is_some();
    let x = pw - space::MD - metrics::HIT;
    if task.is_none() && configured && has_input {
        let selected = s.draft.card.scope.is_some();
        panel = panel.child(
            kit::tool(
                "text-options",
                "sliders",
                "写作选项，可附上当前正文或已连接的图片和封面",
                metrics::HIT,
                metrics::HIT,
                if selected {
                    Style::Selected
                } else {
                    Style::Plain
                },
                move |s: &mut Studio, tx| s.open_text_options(id, tx),
            )
            .absolute(x - 2. * metrics::COMMAND, y),
        );
    }
    if task.is_none() && (has_body || has_input || !s.board.inputs(id).is_empty()) {
        let state = if s.session.director_busy() {
            Style::Disabled
        } else {
            Style::Plain
        };
        panel = panel.child(
            kit::tool(
                "node-to-director",
                "newchat",
                "添加到导演助手，保留已有草稿",
                metrics::HIT,
                metrics::HIT,
                state,
                move |s: &mut Studio, tx| {
                    let message = s.instruction(id).text.clone();
                    s.draft.expanded = false;
                    s.start_writing_chat(id, model.clone(), tx);
                    if s.shell.work.message.text.trim().is_empty() && !message.trim().is_empty() {
                        let mut draft = TextEdit::new(message).with_return_inserts_newline(true);
                        draft.set_caret(draft.text.len());
                        s.shell.work.message = draft;
                    }
                },
            )
            .absolute(x - metrics::COMMAND, y),
        );
    }
    let control = if let Some(task) = task
        && stop_in_panel
    {
        let stopping = is_stopping(s, task);
        let hint = if stopping {
            "正在取消…"
        } else {
            "取消生成，保留原文"
        };
        let style = if stopping {
            Style::Disabled
        } else {
            Style::Plain
        };
        kit::tool(
            "text-stop",
            "stop",
            hint,
            metrics::HIT,
            metrics::HIT,
            style,
            move |s: &mut Studio, tx| {
                s.session.jobs.cancel(task);
                tx.instant();
            },
        )
        .radius(radius::TILE)
        .fill(c(tone::OUTLINE))
    } else {
        let enabled = has_input && !s.session.jobs.waiting(id);
        let failed = s
            .session
            .jobs
            .receipts()
            .find(|r| r.node_id == Some(id) && r.kind == Some("text"))
            .is_some_and(|r| matches!(r.status, "failed" | "cancelled"));
        let hint = if task.is_some() {
            "正在生成文字…"
        } else if !has_input {
            "请先描述想写的内容"
        } else if !configured {
            "配置文本模型"
        } else if failed {
            "重新生成文本，外部服务可能计费"
        } else {
            "在当前节点生成文本，可撤销。外部服务可能计费"
        };
        let style = if enabled {
            Style::Plain
        } else {
            Style::Disabled
        };
        kit::tool(
            "text-generate",
            "send",
            hint,
            metrics::HIT,
            metrics::HIT,
            style,
            move |s: &mut Studio, tx| s.submit_text_node(id, tx),
        )
        .fill(c(if enabled {
            tone::ACCENT_ACTIVE
        } else {
            tone::OUTLINE
        }))
        .radius(radius::TILE)
    };
    panel.child(control.absolute(x, y))
}

fn is_stopping(s: &Studio, task: Id) -> bool {
    s.session
        .jobs
        .receipt(task)
        .is_some_and(|r| r.status == "stopping")
}

fn fits_progress(width: f32, height: f32) -> bool {
    width >= 4. * metrics::HIT && height >= 3. * metrics::HIT
}

fn writing_progress(
    s: &Studio,
    mut card: El,
    id: Id,
    task: Id,
    [width, height]: [f32; 2],
    pad: f32,
    size: f32,
) -> El {
    let stopping = is_stopping(s, task);
    let status = if stopping {
        "正在取消…"
    } else {
        "正在生成文字…"
    };
    let area = format!("text-progress-{id}");
    if !fits_progress(width, height) {
        let tip = if stopping { "取消中" } else { "生成中" };
        return card.child(
            el().key(area)
                .label(status)
                .size(width, height)
                .center()
                .child(label(tip, size.min(font::BODY), tone::LESS)),
        );
    }
    // The text transport has no percentage. Only display actual streamed
    // content, keeping both the document and the graph unchanged until success.
    let preview = s.session.jobs.text_preview(id).unwrap_or_default();
    // Keep the cancel target still as the first token arrives.
    let bottom = height * 0.5;
    let usable = bottom - space::XS - pad;
    if !preview.is_empty() && !stopping && usable >= 1.6 * size {
        let w = width - 2. * pad;
        card = card.child(
            rune::col()
                .size(w, usable)
                .key(area)
                .label(status)
                .scroll(rune::ScrollSpec { stick_bottom: true })
                .clip_rounded(radius::SMALL)
                .child(
                    label(&preview, size, tone::INK)
                        .key(format!("node-content-{id}"))
                        .max_w(w)
                        .wrap()
                        .shrink_by(0.),
                )
                .absolute(pad, pad),
        );
    } else {
        let top = bottom - space::LG - space::SM;
        card = card.child(
            el().size(width, space::LG)
                .key(area)
                .center()
                .child(label(status, font::BODY, tone::SECONDARY))
                .absolute(0., top),
        );
    }
    if s.current() != Some(id) {
        card = card.child(
            stop_button(s, task, format!("text-stop-{id}"))
                .absolute(width * 0.5 - metrics::HIT, bottom),
        );
    }
    card
}

fn stop_button(s: &Studio, task: Id, key: String) -> El {
    let stopping = is_stopping(s, task);
    kit::button(
        key,
        if stopping { "取消中" } else { "取消" },
        2. * metrics::HIT,
        metrics::HIT,
        false,
        !stopping,
        move |s: &mut Studio, tx| {
            s.session.jobs.cancel(task);
            tx.instant();
        },
    )
    .radius(radius::TILE)
}

pub(super) fn selected_stop(
    s: &Studio,
    task: Id,
    [x, y, width, height]: [f32; 4],
    [px, py, pw, ph]: [f32; 4],
    [left, top, right, bottom]: [f32; 4],
) -> Option<El> {
    let bx = x + width * 0.5 - metrics::HIT;
    let by = y + height * 0.5;
    let end = bx + 2. * metrics::HIT;
    let base = by + metrics::HIT;
    let covered = end > px && bx < px + pw && base + space::XS > py && by < py + ph;
    (fits_progress(width, height)
        && !covered
        && bx >= left
        && end <= right
        && by >= top
        && base <= bottom)
        .then(|| stop_button(s, task, "text-stop".into()).absolute(bx, by))
}
