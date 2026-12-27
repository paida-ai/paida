//! Send a copy within one project. Never use the system clipboard, move the
//! original, or switch a document just to transfer assets.
use super::*;
use paida_service::{Access, dispatch::Request, operations::CopyToCanvas};
use paida_ui::{
    appearance::Elevation,
    controls as kit,
    paint::{caption, rect},
    tokens::{font, metrics, radius, space},
};

pub(super) struct Dialog {
    source: Id,
    revision: u64,
    ids: Vec<Id>,
    extra: Vec<Id>,
    target: Option<Id>,
    page: usize,
    include: bool,
    message: Option<String>,
}

const PAGE_ROWS: usize = 4;

impl Dialog {
    fn valid(&self, s: &Studio) -> bool {
        s.session.revision == self.revision
            && s.session.selected == self.ids
            && s.board.active_canvas_id() == self.source
            && !s.project_transition_pending()
    }
    fn ready(&self, s: &Studio) -> bool {
        self.valid(s) && self.target.is_some() && (self.extra.is_empty() || self.include)
    }
    fn tab_stops(&self, s: &Studio) -> Vec<String> {
        let pages = s.board.canvas_pages();
        let mut keys: Vec<_> = pages
            .iter()
            .filter(|p| p.id != self.source)
            .skip(self.page * PAGE_ROWS)
            .take(PAGE_ROWS)
            .map(|p| format!("send-canvas-target-{}", p.id))
            .collect();
        if self.page > 0 {
            keys.push("send-canvas-prev".to_owned());
        }
        if (self.page + 1) * PAGE_ROWS < pages.len().saturating_sub(1) {
            keys.push("send-canvas-next".to_owned());
        }
        if !self.extra.is_empty() {
            keys.push("send-canvas-upstream".to_owned());
        }
        if self.ready(s) {
            keys.push("send-canvas-apply".to_owned());
        }
        keys.push("send-canvas-cancel".to_owned());
        keys
    }
}
impl Studio {
    pub(in crate::studio) fn send_to_canvas_reason(&self, id: Id) -> Option<&'static str> {
        if !self.drama_canvas()
            || !self.session.selected.contains(&id)
            || self.project_transition_pending()
        {
            Some("请先在短剧画布中选择节点")
        } else if !self.board.has_multiple_canvases() {
            Some("请先新建另一张画布")
        } else if self.session.selected.len() > 64 {
            Some("每次最多复制 64 个节点")
        } else if self
            .session
            .selected
            .iter()
            .any(|&id| self.board.get(id).is_none_or(|n| n.kind == Kind::Timeline))
        {
            Some("多轨剪辑器共享项目剪辑序列，请在目标画布新建剪辑器")
        } else if self
            .session
            .selected
            .iter()
            .any(|&id| self.session.jobs.waiting(id))
        {
            Some("请等所选节点的任务完成")
        } else {
            None
        }
    }
    pub(in crate::studio) fn send_to_canvas(&mut self, id: Id, tx: &mut Tx) {
        if let Some(why) = self.send_to_canvas_reason(id) {
            self.session.jobs.note(why);
            return;
        }
        if self.prompt_composing() {
            return;
        }
        self.sync_text();
        self.draft.close_popover();
        self.shell.reset_hover();
        let ids = self.session.selected.clone();
        let extra = match self.session.copy_upstream(&ids) {
            Ok(extra) => extra,
            Err(error) => {
                self.session.jobs.note(error);
                tx.instant();
                return;
            }
        };
        self.editor.transfer = Some(Dialog {
            source: self.board.active_canvas_id(),
            revision: self.session.revision,
            ids,
            extra,
            target: None,
            page: 0,
            include: false,
            message: None,
        });
        tx.focus("send-canvas-cancel", true);
        tx.instant();
    }
}

fn cancel(s: &mut Studio, tx: &mut Tx) {
    s.editor.transfer = None;
    tx.blur();
    tx.instant();
}

fn submit(s: &mut Studio, tx: &mut Tx) {
    let Some(mut data) = s.editor.transfer.take() else {
        return;
    };
    let Some(target) = data.target else {
        s.editor.transfer = Some(data);
        return;
    };
    if !data.ready(s) {
        data.message = Some("画布内容已更改，请重新选择".into());
        s.editor.transfer = Some(data);
        return;
    }
    // Authorize only the nodes the user reviewed. A newly added stage binding
    // or hidden take reference must never broaden that set on a retry.
    let node_ids: Vec<_> = data.ids.iter().chain(&data.extra).copied().collect();
    let count = node_ids.len();
    let op = Operation::CopyToCanvas(CopyToCanvas {
        node_ids,
        target_canvas_id: target,
        include_upstream: false,
        anchor: None,
    });
    let result = Request::checked(
        Access {
            write: true,
            ..Default::default()
        },
        op,
        Some(data.revision),
    )
    .and_then(|r| s.commit_command(r));
    if let Err(error) = result {
        data.message = Some(error);
        s.editor.transfer = Some(data);
    } else {
        let name = s.board.canvas_name(target).unwrap_or_default().to_owned();
        s.session
            .jobs
            .note(format!("已将 {count} 个节点复制到「{name}」"));
        s.session.save_soon();
        tx.blur();
    }
    tx.instant();
}

pub(super) fn key(s: &mut Studio, e: &KeyEvent, tx: &mut Tx) -> bool {
    if e.key == Key::Escape {
        cancel(s, tx);
        return true;
    }
    let Some(data) = &s.editor.transfer else {
        return false;
    };
    let keys = data.tab_stops(s);
    let focus = keys
        .iter()
        .position(|key| Some(key.as_str()) == tx.focused());
    if matches!(e.key, Key::Tab | Key::Up | Key::Down) {
        let backwards = e.key == Key::Up || e.key == Key::Tab && e.mods.shift;
        let n = keys.len();
        let next = if backwards {
            (focus.unwrap_or(0) + n - 1) % n
        } else {
            (focus.unwrap_or(n - 1) + 1) % n
        };
        tx.focus(keys[next].clone(), true);
        tx.instant();
    }
    e.key != Key::Enter || focus.is_none()
}

pub(super) fn overlay(s: &Studio, data: &Dialog, w: f32, h: f32) -> El {
    let pages: Vec<_> = s
        .board
        .canvas_pages()
        .into_iter()
        .filter(|v| v.id != data.source)
        .collect();
    let cw = 520_f32.min(w - 48.);
    let rows = PAGE_ROWS;
    let after_pages = 82. + pages.len().clamp(1, rows) as f32 * 42.;
    let choice_y = after_pages + if pages.len() > rows { 36. } else { space::XS };
    let list_h = (data.extra.len() as f32 * space::XL).clamp(36., 80.);
    let ch = choice_y
        + 90.
        + if data.extra.is_empty() {
            0.
        } else {
            36. + list_h
        };
    let pad = space::XL;
    let inner = cw - pad * 2.;
    let mut panel = rect(
        (w - cw) * 0.5,
        (h - ch) * 0.5,
        cw,
        ch,
        radius::PANEL,
        tone::SURF,
    )
    .key("send-canvas-picker")
    .role("dialog")
    .label("发送到其他画布")
    .border(space::HAIR, c(tone::EDGE))
    .elevation(tone::POPOVER_SHADOW)
    .child(super::super::panel::panel_backing(cw, ch).on_press(|_: &mut Studio| {}))
    .child(caption("发送到其他画布", font::TITLE, font::BOLD, tone::INK).absolute(pad, 20.))
    .child(
        label(
            format!(
                "选择目标画布。所选 {} 个节点和原素材将保留在当前画布。",
                data.ids.len()
            ),
            font::BODY,
            tone::MUTED,
        )
        .absolute(pad, 53.),
    );
    for (i, page) in pages.iter().skip(data.page * rows).take(rows).enumerate() {
        let id = page.id;
        let selected = data.target == Some(id);
        let name = page.name.clone();
        let button = kit::action(
            format!("send-canvas-target-{id}"),
            &name,
            inner,
            metrics::COMMAND,
            move |s: &mut Studio, _| {
                if let Some(d) = s.editor.transfer.as_mut() {
                    d.target = Some(id);
                    d.message = None;
                }
            },
        )
        .a11y_selected(selected)
        .radius(radius::ELEMENT)
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .child(
            label(name, font::CONTROL, tone::INK)
                .max_w(inner - 134.)
                .single_line()
                .truncate_fade()
                .absolute(12., 10.),
        )
        .child(
            label(
                format!("{} 个节点", page.node_count),
                font::CAPTION,
                tone::MUTED,
            )
            .absolute(inner - 114., 12.),
        );
        let button = if selected {
            button.fill(c(tone::SELECTED)).child(
                paida_ui::glyph::scaled("check", font::SECTION, tone::BLUE)
                    .absolute(inner - 26., 10.),
            )
        } else {
            button
        };
        panel = panel.child(button.absolute(pad, 80. + i as f32 * 42.));
    }
    if pages.len() > rows {
        for (key, text, next, enabled, x) in [
            (
                "send-canvas-prev",
                "上一页",
                data.page.saturating_sub(1),
                data.page > 0,
                0.,
            ),
            (
                "send-canvas-next",
                "下一页",
                data.page + 1,
                (data.page + 1) * rows < pages.len(),
                82.,
            ),
        ] {
            panel = panel.child(
                kit::button(
                    key,
                    text,
                    74.,
                    metrics::HIT,
                    false,
                    enabled,
                    move |s: &mut Studio, _| {
                        if let Some(d) = s.editor.transfer.as_mut() {
                            d.page = next;
                            d.target = None;
                        }
                    },
                )
                .absolute(pad + x, after_pages),
            );
        }
    }
    if !data.extra.is_empty() {
        let title = format!(
            "一并复制 {} 个关联节点，保留上游引用和片场关系",
            data.extra.len()
        );
        let choose = kit::action(
            "send-canvas-upstream",
            &title,
            inner,
            32.,
            |s: &mut Studio, _| {
                if let Some(d) = s.editor.transfer.as_mut() {
                    d.include = !d.include;
                }
            },
        )
        .role("checkbox")
        .checked(data.include)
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
                if data.include { tone::BLUE } else { tone::SURF },
            )
            .border(
                space::HAIR,
                c(if data.include {
                    tone::BLUE
                } else {
                    tone::EDGE_STRONG
                }),
            )
            .center()
            .child(if data.include {
                paida_ui::glyph::scaled("check", font::CAPTION, tone::ON_PRIMARY)
            } else {
                el()
            }),
        )
        .child(label(title, font::BODY, tone::INK).absolute(space::XL + space::XXS, 6.));
        let mut list = rune::col()
            .size(inner, list_h)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .key("send-canvas-dependencies")
            .clip_rounded(radius::ELEMENT)
            .gap(space::XXS);
        for id in &data.extra {
            let name = s
                .board
                .get(*id)
                .map(|n| n.title.as_str())
                .unwrap_or("节点已移除");
            let line = format!("#{id}    {name}");
            list = list.child(
                label(&line, font::CAPTION, tone::MUTED)
                    .label(line)
                    .key(format!("send-canvas-dependency-{id}"))
                    .w(inner - space::SM)
                    .wrap_anywhere()
                    .shrink_by(0.),
            );
        }
        panel = panel
            .child(choose.absolute(pad, choice_y))
            .child(list.absolute(pad, choice_y + 36.));
    }
    let status = if data.valid(s) {
        data.message.as_deref()
    } else {
        Some("画布内容已更改，请重新选择")
    };
    if let Some(msg) = status {
        let note = label(msg, font::BODY, tone::DANGER)
            .key("send-canvas-error")
            .max_w(inner)
            .single_line()
            .truncate_fade();
        panel = panel.child(
            paida_ui::hint::<Studio>(note, "send-canvas-error", msg).absolute(pad, ch - 84.),
        );
    }
    panel = panel
        .child(
            kit::button("send-canvas-cancel", "取消", 76., 36., false, true, cancel)
                .absolute(cw - pad - 174., ch - 56.),
        )
        .child(
            kit::button(
                "send-canvas-apply",
                "复制",
                88.,
                36.,
                true,
                data.ready(s),
                submit,
            )
            .absolute(cw - pad - 88., ch - 56.),
        );
    el().size(w, h)
        .absolute(0., 0.)
        .key("send-canvas-modal")
        .modal_tx(true, cancel)
        .key_layer(key)
        .on_key_preview(|s: &mut Studio, e: &KeyEvent, tx| e.key == Key::Tab && key(s, e, tx))
        .child(
            super::super::panel::panel_backing(w, h)
                .fill(c(tone::SCRIM).alpha(0.4))
                .on_press(cancel),
        )
        .child(panel)
}
