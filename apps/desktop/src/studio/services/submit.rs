//! An explicit hand-off. Resolve the provider and references before enabling
//! submit. Never send a request on focus, switch or dialog dismissal.
use super::*;
use crate::canvas::{Id, Node};
use paida_core::render;
use paida_generation::{ModelEntry, Profile};
use paida_service::{
    Operation,
    operations::{Generate, Task},
};
const PAPER: tone::Swatch = tone::INK;
const DIM: tone::Swatch = tone::LESS;
pub(in crate::studio) struct Review {
    id: Id,
    kind: Kind,
    revision: u64,
    operation: Option<Capability>,
    prompt: TextEdit,
    available: Vec<Id>,
    uploads: Vec<Id>,
    first: usize,
    pub(super) selected: Option<String>,
    model: Option<String>,
    seconds: Option<u32>,
    count: u32,
    error: String,
}
impl Review {
    fn capability(&self) -> Capability {
        self.operation
            .unwrap_or_else(|| render::capability(self.kind, !self.uploads.is_empty()).unwrap())
    }
    fn toggle(&mut self, id: Id) {
        if self.operation.is_some() {
            return;
        }
        let before = self.capability();
        if let Some(index) = self.uploads.iter().position(|x| *x == id) {
            self.uploads.remove(index);
        } else {
            self.uploads.push(id);
        }
        if self.capability() != before {
            self.selected = None;
            self.model = None;
            self.seconds = None;
        }
        self.error.clear();
    }
}
fn eligible_models(profile: &Profile, cap: Capability) -> Vec<ModelEntry> {
    profile.models_for(cap)
}
fn resolve_model(profile: &Profile, cap: Capability, chosen: Option<&str>) -> Option<ModelEntry> {
    let list = eligible_models(profile, cap);
    if let Some(id) = chosen
        && let Some(hit) = list.iter().find(|m| m.id == id)
    {
        return Some(hit.clone());
    }
    list.into_iter().next()
}
impl Studio {
    pub(in crate::studio) fn open_generation(&mut self, id: Id) {
        self.sync_text();
        let Some(node) = self.session.board.get(id) else {
            return;
        };
        if node.kind == Kind::Audio {
            self.open_audio_generation(id);
            return;
        }
        if node.kind == Kind::Video {
            if self.session.jobs.generating_all(id).len() >= 4 {
                self.session
                    .jobs
                    .note("此视频节点已有 4 个并发生成任务，请稍后再试");
                return;
            }
        } else if let Some(task_id) = self.session.jobs.generating(id) {
            self.edit(Operation::Cancel(Task { task_id }));
            return;
        }
        if node.kind == Kind::Text || node.camera().is_some() {
            return;
        }
        let mut available = self.session.linked_images(id);
        let mut uploads = available.clone();
        if node.image.is_some() {
            available.insert(0, id);
            uploads = vec![id];
        }
        let kind = node.kind;
        let cap = render::capability(kind, !uploads.is_empty()).unwrap();
        let (model, seconds) = self
            .session
            .services
            .resolve(cap, None)
            .ok()
            .map(|p| {
                let m = resolve_model(p, cap, None);
                let sec = m
                    .as_ref()
                    .and_then(|entry| {
                        discovery::project_video_cascade(entry)
                            .legal_durations()
                            .into_iter()
                            .next()
                    })
                    .or(p.seconds);
                (m.map(|entry| entry.id), sec)
            })
            .unwrap_or((None, None));
        self.gen_ui.review = Some(Review {
            id,
            revision: self.session.revision,
            kind,
            operation: None,
            prompt: TextEdit::new(&node.prompt),
            available,
            uploads,
            first: 0,
            selected: None,
            model,
            seconds,
            count: 1,
            error: String::new(),
        });
        self.deck.stop();
        self.reconcile();
    }
    pub(in crate::studio) fn review_picture(&mut self, id: Id, op: Capability, prompt: String) {
        self.gen_ui.review = Some(Review {
            id,
            revision: self.session.revision,
            kind: Kind::Image,
            operation: Some(op),
            prompt: TextEdit::new(&prompt),
            available: vec![id],
            uploads: vec![id],
            first: 0,
            selected: None,
            model: None,
            seconds: None,
            count: 1,
            error: String::new(),
        });
    }
    fn submit_review(&mut self) -> Result<(), String> {
        let r = self.gen_ui.review.as_ref().ok_or("请重新选择节点")?;
        let cap = r.capability();
        let provider = self.session.services.resolve(cap, r.selected.as_deref())?;
        if r.operation.is_some() {
            let service = provider.id.clone();
            self.submit_picture_via(false, Some((&service, r.revision)))?;
        } else {
            let is_video = r.kind == Kind::Video;
            let count = if is_video { r.count.clamp(1, 4) } else { 1 };
            let pending = self.session.jobs.generating_all(r.id).len() as u32;
            if is_video && pending + count > 4 {
                return Err(format!(
                    "此视频节点已有 {pending} 个任务在执行，最多还可再提交 {} 份",
                    4u32.saturating_sub(pending)
                ));
            }
            let model_entry = resolve_model(provider, cap, r.model.as_deref());
            let model_id = model_entry.as_ref().map(|m| m.id.clone());
            let seconds = if cap.video() {
                if let Some(m) = &model_entry {
                    let legal = discovery::project_video_cascade(m).legal_durations();
                    if !legal.is_empty() {
                        r.seconds
                            .filter(|s| legal.contains(s))
                            .or_else(|| legal.first().copied())
                    } else {
                        r.seconds
                    }
                } else {
                    r.seconds
                }
            } else {
                None
            };
            let base_seed = (paida_core::project::uid() % 2_000_000_000) as u32;
            let node_id = r.id;
            let prompt = r.prompt.text.clone();
            let service_id = provider.id.clone();
            let uploads = r.uploads.clone();
            let revision = r.revision;
            let mut sent = 0u32;
            for i in 0..count {
                let request = Generate {
                    node_id,
                    prompt: prompt.clone(),
                    service_id: Some(service_id.clone()),
                    model: model_id.clone(),
                    reference_ids: Some(uploads.clone()),
                    size: None,
                    seconds,
                    aspect_ratio: None,
                    resolution: None,
                    generate_audio: None,
                    seed: (count > 1).then(|| base_seed.wrapping_add(i) % 2_147_483_647),
                    confirm: true,
                };
                let operation = if !is_video {
                    Operation::ImageGenerate(request)
                } else {
                    Operation::Generate(request)
                };
                match self.enqueue(operation, Some(revision)) {
                    Ok(task) => {
                        sent += 1;
                        if !is_video {
                            self.gen_ui.last_result = Some(task);
                        }
                    }
                    Err(err) => {
                        if sent > 0 {
                            self.gen_ui.review = None;
                            self.session
                                .jobs
                                .note(format!("已提交 {sent} 份，其余未发送 · {err}"));
                            return Ok(());
                        }
                        return Err(err);
                    }
                }
            }
            if count > 1 {
                self.session
                    .jobs
                    .note(format!("已提交 {sent} 份独立视频生成请求，结果乱序返回"));
            }
        }
        self.gen_ui.review = None;
        Ok(())
    }
}
pub(in crate::studio) fn generate_control(s: &Studio, n: &Node, pw: f32, ph: f32, panel: El) -> El {
    if n.kind == Kind::Audio {
        return super::audio::generate_control(s, n, pw, ph, panel);
    }
    let id = n.id;
    let pending_n = s.session.jobs.generating_all(id).len();
    let pending = if n.kind == Kind::Video {
        pending_n >= 4
    } else {
        pending_n > 0
    };
    let cap = render::capability(n.kind, !s.session.linked_images(id).is_empty()).unwrap();
    let provider = s
        .session
        .services
        .resolve(cap, None)
        .ok()
        .map(|p| p.name.as_str())
        .unwrap_or("选择服务");
    let title = if n.kind != Kind::Video && pending {
        "停止生成".to_owned()
    } else if n.kind == Kind::Image {
        "生成图片".to_owned()
    } else if pending_n > 0 {
        format!("再试 ({pending_n}/4)")
    } else if n.roll.is_empty() {
        "生成视频".to_owned()
    } else {
        "再试一版".to_owned()
    };
    panel
        .child(
            row()
                .key("pick-provider")
                .button_role()
                .disabled(pending)
                .label("选择生成服务")
                .items_center()
                .gap(7.)
                .radius(9.)
                .px(7.)
                .cursor(Cursor::Pointer)
                .size(pw - 151., 34.)
                .absolute(8., ph - 49.)
                .hover(c(tone::ROW.hover))
                .child(glyph("star", 16., tone::BLUE))
                .child(label(cap.label(), 13., tone::SECONDARY))
                .child(
                    label(provider, 12., tone::LESS)
                        .truncate()
                        .size(pw - 265., 20.),
                )
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if !pending {
                        s.open_generation(id);
                        tx.instant();
                    }
                }),
        )
        .child(
            row()
                .key("generate")
                .button_role()
                .label(title.clone())
                .absolute(pw - 129., ph - 50.)
                .size(115., 36.)
                .gap(7.)
                .radius(18.)
                .center()
                .fill(c(if pending { tone::SLOT } else { tone::BLUE }))
                .hover(c(tone::LINK))
                .cursor(Cursor::Pointer)
                .child(label(
                    title,
                    14.,
                    if pending {
                        tone::BLUE
                    } else {
                        tone::ON_PRIMARY
                    },
                ))
                .child(glyph(
                    if pending { "close" } else { "send" },
                    16.,
                    if pending {
                        tone::BLUE
                    } else {
                        tone::ON_PRIMARY
                    },
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.open_generation(id);
                    tx.instant();
                }),
        )
}
fn active(s: &mut Studio) -> &mut Review {
    s.gen_ui.review.as_mut().unwrap()
}
fn provider_box(reg: &Catalogue, r: &Review, provider: Option<&Profile>, w: f32) -> El {
    let mut boxx = el()
        .size(w, 76.)
        .radius(12.)
        .fill(c(tone::SURF))
        .border(1., c(tone::EDGE));
    let cap = r.capability();
    let Some(profile) = provider else {
        return boxx
            .child(label(format!("请先接入{}服务", cap.label()), 15., PAPER).absolute(17., 13.))
            .child(label("在设备设置中添加服务，或切换参考图选择。", 13., DIM).absolute(17., 41.))
            .child(
                chip("setup-provider", "去配置", 85., true, Studio::configure)
                    .absolute(w - 100., 21.),
            );
    };
    let list = reg
        .profiles()
        .iter()
        .filter(|p| p.supports(cap))
        .collect::<Vec<_>>();
    let current = list.iter().position(|v| v.id == profile.id).unwrap();
    let active_model = resolve_model(profile, cap, r.model.as_deref());
    let model = active_model
        .as_ref()
        .map(|m| m.display_name())
        .filter(|s| !s.is_empty())
        .or_else(|| (!profile.model.is_empty()).then_some(profile.model.as_str()))
        .unwrap_or_else(|| profile.driver.label());
    let details = format!("{}   ·   {}", model, profile.driver.label());
    boxx = boxx
        .child(
            label(&profile.name, 16., PAPER)
                .size(w - 161., 26.)
                .truncate()
                .absolute(17., 12.),
        )
        .child(
            label(details, 13., DIM)
                .size(w - 161., 24.)
                .truncate()
                .absolute(17., 41.),
        );
    if list.len() > 1 {
        boxx = boxx.child(
            label(format!("{} / {}", current + 1, list.len()), 12., DIM).absolute(w - 97., 29.),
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
                        let r = active(s);
                        r.selected = Some(id.clone());
                        r.model = None;
                        r.seconds = None;
                        r.error.clear();
                    },
                )
                .absolute(w - if back { 139. } else { 46. }, 21.),
            );
        }
    } else {
        boxx = boxx.child(
            chip("setup-provider", "服务设置", 94., false, Studio::configure)
                .absolute(w - 110., 22.),
        );
    }
    boxx
}
fn references(s: &Studio, r: &Review, w: f32) -> El {
    let title = match r.operation {
        Some(Capability::Panorama) => "发送投影图与补全区域蒙版，原图保留".to_owned(),
        Some(_) => "发送完整原图与修改区域蒙版，原图保留".to_owned(),
        None if r.available.is_empty() => "仅发送提示词与生成参数".into(),
        None => format!(
            "发送 {} 张参考图  ·  点击切换，按选择顺序发送",
            r.uploads.len()
        ),
    };
    let mut panel = el()
        .size(w, 102.)
        .child(label(title, 13., DIM).absolute(0., 0.));
    if r.available.is_empty() {
        return panel.child(
            el().absolute(0., 28.)
                .size(w, 55.)
                .radius(10.)
                .fill(c(tone::SURF))
                .center()
                .child(label("要使用参考图，请返回画布连接图片节点。", 13., DIM)),
        );
    }
    for (i, &id) in r.available.iter().skip(r.first).take(6).enumerate() {
        let Some(n) = s.session.board.get(id) else {
            continue;
        };
        let Some(path) = n.image.as_ref() else {
            continue;
        };
        let idx = r.uploads.iter().position(|v| *v == id);
        let mut tile = el()
            .key(format!("ref-{id}"))
            .label(n.title.clone())
            .button_role()
            .disabled(r.operation.is_some())
            .size(71., 57.)
            .radius(10.)
            .fill(c(tone::PAPER))
            .absolute(i as f32 * 81., 28.)
            .child(
                el().absolute(2., 2.)
                    .size(67., 53.)
                    .clip_rounded(8.)
                    .pixels_fit(&s.still_card(id, path, 360.), SurfaceFit::Fill),
            );
        if let Some(n) = idx {
            tile = tile.border(2., c(tone::BLUE)).child(
                el().size(19., 19.)
                    .radius(9.5)
                    .center()
                    .absolute(47., 5.)
                    .fill(c(tone::BLUE))
                    .child(label((n + 1).to_string(), 12., tone::ON_PRIMARY)),
            );
        } else {
            tile = tile.child(
                el().size(71., 57.)
                    .radius(10.)
                    .fill(c(tone::SHADE).alpha(0.45)),
            );
        }
        if r.operation.is_none() {
            tile = tile
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    active(s).toggle(id);
                    tx.instant();
                });
        }
        panel = panel.child(tile);
    }
    if r.available.len() > 6 {
        if r.first > 0 {
            panel = panel.child(
                icon("ref-back", "left", "上一组", false, |s, _| {
                    active(s).first -= 6
                })
                .absolute(w - 77., 40.),
            );
        }
        if r.first + 6 < r.available.len() {
            panel = panel.child(
                icon("ref-more", "right", "下一组", false, |s, _| {
                    active(s).first += 6
                })
                .absolute(w - 38., 40.),
            );
        }
    }
    panel
}

fn model_and_batch_row(s: &Studio, r: &Review, provider: &Profile, w: f32) -> El {
    let cap = r.capability();
    let models = eligible_models(provider, cap);
    let current_idx = r
        .model
        .as_deref()
        .and_then(|id| models.iter().position(|m| m.id == id))
        .unwrap_or(0);
    let active_m = models.get(current_idx);
    let model_text = active_m
        .map(|m| m.display_name().to_owned())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            if provider.model.is_empty() {
                provider.driver.label().to_owned()
            } else {
                provider.model.clone()
            }
        });
    let model_tags = active_m
        .map(|m| m.chip_tags().join(" · "))
        .unwrap_or_default();
    let mut model_bar = row()
        .size(w, 32.)
        .gap(8.)
        .items_center()
        .child(label("模型", 12., DIM));
    if models.len() > 1 {
        let prev_model = &models[(current_idx + models.len() - 1) % models.len()];
        let prev_id = prev_model.id.clone();
        let prev_secs = discovery::project_video_cascade(prev_model)
            .legal_durations()
            .into_iter()
            .next();
        let next_model = &models[(current_idx + 1) % models.len()];
        let next_id = next_model.id.clone();
        let next_secs = discovery::project_video_cascade(next_model)
            .legal_durations()
            .into_iter()
            .next();
        model_bar = model_bar
            .child(icon(
                "review-model-prev",
                "left",
                "上一个模型",
                false,
                move |s, _| {
                    let r = active(s);
                    r.model = Some(prev_id.clone());
                    r.seconds = prev_secs;
                    r.error.clear();
                },
            ))
            .child(
                label(
                    if model_tags.is_empty() {
                        format!("{model_text} ({}/{})", current_idx + 1, models.len())
                    } else {
                        format!(
                            "{model_text} · {model_tags} ({}/{})",
                            current_idx + 1,
                            models.len()
                        )
                    },
                    12.5,
                    PAPER,
                )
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
                    let r = active(s);
                    r.model = Some(next_id.clone());
                    r.seconds = next_secs;
                    r.error.clear();
                },
            ));
    } else {
        model_bar = model_bar.child(
            label(
                if model_tags.is_empty() {
                    model_text
                } else {
                    format!("{model_text} · {model_tags}")
                },
                12.5,
                PAPER,
            )
            .max_w((w - 48.).max(80.))
            .single_line()
            .truncate_fade(),
        );
    }
    if r.kind != Kind::Video || r.operation.is_some() {
        return el().size(w, 34.).child(model_bar.absolute(0., 0.));
    }
    let pending = s.session.jobs.generating_all(r.id).len() as u32;
    let remaining = 4u32.saturating_sub(pending);
    let mut opts = row().size(w, 30.).gap(8.).items_center();
    opts = opts.child(label("候选数", 12., DIM));
    for n in 1..=4u32 {
        let on = r.count == n;
        let allowed = n <= remaining;
        let btn = el()
            .key(format!("review-count-{n}"))
            .button_role()
            .disabled(!allowed)
            .label(format!("{n} 个候选"))
            .size(34., 26.)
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
                12.,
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
        opts = opts.child(btn);
    }
    if let Some(m) = active_m {
        let legal_durs = discovery::project_video_cascade(m).legal_durations();
        if !legal_durs.is_empty() {
            let chosen_sec = r
                .seconds
                .filter(|v| legal_durs.contains(v))
                .or_else(|| legal_durs.first().copied());
            opts = opts
                .child(el().size(1., 14.).fill(c(tone::EDGE)))
                .child(label("时长", 12., DIM));
            for sec in legal_durs.into_iter().take(4) {
                let on = chosen_sec == Some(sec);
                opts = opts.child(
                    el().key(format!("review-sec-{sec}"))
                        .button_role()
                        .label(format!("{sec} 秒"))
                        .h(26.)
                        .px(9.)
                        .radius(7.)
                        .center()
                        .fill(c(if on { tone::ACCENT_SOFT } else { tone::CARD }))
                        .border(1., c(if on { tone::BLUE } else { tone::EDGE }))
                        .hover(c(if on { tone::ACCENT_ACTIVE } else { tone::HOVER }))
                        .cursor(Cursor::Pointer)
                        .child(label(
                            format!("{sec}s"),
                            12.,
                            if on { tone::BLUE } else { tone::SECONDARY },
                        ))
                        .on_press(move |s: &mut Studio, tx: &mut Tx| {
                            let r = active(s);
                            r.seconds = Some(sec);
                            r.error.clear();
                            tx.instant();
                        }),
                );
            }
        }
    }
    el().size(w, 68.)
        .child(model_bar.absolute(0., 0.))
        .child(opts.absolute(0., 36.))
}

pub(in crate::studio) fn confirmation_view(s: &Studio, w: f32, h: f32) -> El {
    let r = s.gen_ui.review.as_ref().unwrap();
    let reg = &s.session.services;
    let cap = r.capability();
    let provider = reg.resolve(cap, r.selected.as_deref()).ok();
    let is_video_batch = r.kind == Kind::Video && r.operation.is_none();
    let compact = h < 600.;
    let (width, height) = (
        656_f32.min(w - 24.),
        if is_video_batch {
            if compact { 544. } else { 572. }
        } else if compact {
            504.
        } else {
            524.
        },
    );
    let inner = width - 52.;
    let title = format!(
        "确认{}  /  {}",
        cap.label(),
        if r.kind == Kind::Video {
            "添加候选"
        } else {
            "生成图片"
        }
    );
    let ref_y = if is_video_batch {
        if compact { 294. } else { 314. }
    } else {
        262.
    };
    let mut dialog = el()
        .key("review-generation")
        .size(width, height)
        .radius(19.)
        .fill(c(tone::PANEL))
        .border(1., c(tone::OUTLINE))
        .child(label(title, 18., PAPER).absolute(26., if compact { 16. } else { 21. }))
        .child(
            icon("review-close", "close", "返回", false, |s, _| {
                s.close_service_dialog()
            })
            .absolute(width - 53., if compact { 11. } else { 15. }),
        )
        .child(provider_box(reg, r, provider, inner).absolute(26., if compact { 52. } else { 62. }))
        .child(label("提示词", 13., DIM).absolute(26., if compact { 136. } else { 150. }))
        .child(references(s, r, inner).absolute(26., ref_y));
    if let Some(p) = provider {
        dialog = dialog.child(
            model_and_batch_row(s, r, p, inner).absolute(26., if compact { 216. } else { 234. }),
        );
    }
    let prompt = if r.operation.is_some() {
        let text = if r.prompt.text.is_empty() {
            "按原图补全周围环境"
        } else {
            &r.prompt.text
        };
        label(text, 14., PAPER)
            .size(inner - 30., 26.)
            .absolute(15., 10.)
            .truncate()
    } else {
        text_input(&r.prompt, TextStyle::new(15., 400.))
            .key("review-prompt")
            .label("生成提示词")
            .on_edit_opt(|s: &mut Studio| {
                s.gen_ui.review.as_mut().map(|r| {
                    r.error.clear();
                    &mut r.prompt
                })
            })
            .color(c(PAPER))
            .placeholder("描述这次要生成的画面…", c(tone::PLACEHOLDER))
            .caret(c(tone::BLUE), c(tone::SELECTION))
            .size(inner - 30., 32.)
            .absolute(15., 6.)
    };
    dialog = dialog.child(
        el().absolute(26., if compact { 158. } else { 174. })
            .size(inner, 44.)
            .fill(c(tone::INPUT))
            .radius(10.)
            .border(1., c(tone::EDGE))
            .child(prompt),
    );
    let active_model = provider.and_then(|p| resolve_model(p, cap, r.model.as_deref()));
    let ref_limit = active_model
        .as_ref()
        .and_then(|m| m.max_input_images)
        .or_else(|| provider.map(|p| p.reference_limit()));
    let over_limit = ref_limit.is_some_and(|limit| r.uploads.len() > limit);
    let pending_v = s.session.jobs.generating_all(r.id).len() as u32;
    let over_batch = is_video_batch && pending_v + r.count > 4;
    let message = if !r.error.is_empty() {
        r.error.clone()
    } else if over_limit {
        format!(
            "此服务最多支持 {} 张参考图，请取消部分选择或切换服务。",
            ref_limit.unwrap()
        )
    } else if over_batch {
        format!(
            "此视频节点已有 {pending_v} 个并发任务，最多可再提交 {} 份。",
            4u32.saturating_sub(pending_v)
        )
    } else if is_video_batch && r.count > 1 {
        format!(
            "将提交 {} 份独立视频生成请求，费用按实际请求次数计，结果乱序返回且保留当前主视频",
            r.count
        )
    } else if let Some(p) = provider {
        let detail = if cap.mask() {
            "尺寸随原图或全景投影".to_string()
        } else {
            let mut d = p.size.map_or_else(
                || "服务默认画幅".into(),
                |v| format!("{} × {}", v.width, v.height),
            );
            let secs = r.seconds.or(p.seconds);
            if cap.video()
                && let Some(secs) = secs
            {
                d.push_str(&format!("  ·  {secs} 秒"));
            }
            d
        };
        let quote_state = if let Some(ref m) = active_model {
            discovery::evaluate_quote(
                p,
                &m.id,
                cap,
                None,
                None,
                r.seconds.or(p.seconds),
                None,
                r.uploads.len(),
            )
        } else {
            paida_feature_connect::QuoteState::NotApplicable
        };
        let fee_note = match quote_state {
            paida_feature_connect::QuoteState::NotApplicable => {
                "费用由服务商决定，停止接收可能仍会计费".to_owned()
            }
            other => format!("{}，停止接收可能仍会计费", other.display_label()),
        };
        format!("{detail}  ·  {fee_note}")
    } else {
        "暂无可用服务，尚未发送任何内容".to_owned()
    };
    let warn_y = if is_video_batch {
        if compact { 408. } else { 430. }
    } else {
        374.
    };
    let line_y = height - if compact { 78. } else { 88. };
    let btn_y = height - if compact { 54. } else { 62. };
    dialog = dialog
        .child(
            label(message, 12.5, tone::WARNING)
                .size(inner, 36.)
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
    if over_limit || over_batch {
        dialog = dialog.child(
            el().key("confirm-disabled")
                .size(152., 37.)
                .center()
                .radius(11.)
                .fill(c(tone::SLOT))
                .child(label(
                    if over_limit {
                        "请调整参考图"
                    } else {
                        "并发已满"
                    },
                    14.,
                    DIM,
                ))
                .absolute(width - 178., btn_y - 2.),
        );
    } else if provider.is_some() {
        let send_label = if is_video_batch && r.count > 1 {
            format!("发送 {} 份", r.count)
        } else {
            "确认发送".into()
        };
        dialog = dialog.child(
            primary("confirm-generation", &send_label, "send", 152., |s, tx| {
                if let Err(e) = s.submit_review() {
                    active(s).error = e;
                }
                tx.wake_after(Duration::from_millis(60));
            })
            .absolute(width - 178., btn_y - 2.),
        );
    }
    el().size(w, h).fill(c(tone::BG)).center().child(dialog)
}
