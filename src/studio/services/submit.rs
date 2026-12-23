//! An explicit hand-off. Resolve the provider and references before enabling
//! submit. Never send a request on focus, switch or dialog dismissal.
use super::*;
use crate::canvas::{Id, Node};
use paida_core::render;
use paida_generation::Profile;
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
        }
        self.error.clear();
    }
}
impl Studio {
    pub(in crate::studio) fn open_generation(&mut self, id: Id) {
        if let Some(task_id) = self.session.jobs.generating(id) {
            self.edit(Operation::Cancel(Task { task_id }));
            return;
        }
        self.sync_text();
        let Some(node) = self.session.board.get(id) else {
            return;
        };
        if node.kind == Kind::Text || node.camera().is_some() {
            return;
        }
        let mut available = self.session.linked_images(id);
        let mut uploads = available.clone();
        if node.image.is_some() {
            available.insert(0, id);
            uploads = vec![id];
        }
        self.gen_ui.review = Some(Review {
            id,
            revision: self.session.revision,
            kind: node.kind,
            operation: None,
            prompt: TextEdit::new(&node.prompt),
            available,
            uploads,
            first: 0,
            selected: None,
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
            let request = Generate {
                node_id: r.id,
                prompt: r.prompt.text.clone(),
                service_id: Some(provider.id.clone()),
                model: None,
                reference_ids: Some(r.uploads.clone()),
                size: None,
                seconds: None,
                seed: None,
                confirm: true,
            };
            let image = r.kind == Kind::Image;
            let operation = if image {
                Operation::ImageGenerate(request)
            } else {
                Operation::Generate(request)
            };
            let task = self.enqueue(operation, Some(r.revision))?;
            if image {
                self.gen_ui.last_result = Some(task);
            }
        }
        self.gen_ui.review = None;
        Ok(())
    }
}
pub(in crate::studio) fn generate_control(s: &Studio, n: &Node, pw: f32, ph: f32, panel: El) -> El {
    let id = n.id;
    let pending = s.session.jobs.generating(id).is_some();
    let cap = render::capability(n.kind, !s.session.linked_images(id).is_empty()).unwrap();
    let provider = s
        .session
        .services
        .resolve(cap, None)
        .ok()
        .map(|p| p.name.as_str())
        .unwrap_or("选择服务");
    let title = if pending {
        "停止生成"
    } else if n.kind == Kind::Image {
        "生成图片"
    } else if n.roll.is_empty() {
        "生成视频"
    } else {
        "再试一版"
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
                .label(title)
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
    let model = if profile.model.is_empty() {
        profile.driver.label()
    } else {
        profile.model.as_str()
    };
    let details = format!("{}   ·   {}", model, profile.base_url);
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

pub(in crate::studio) fn confirmation_view(s: &Studio, w: f32, h: f32) -> El {
    let r = s.gen_ui.review.as_ref().unwrap();
    let reg = &s.session.services;
    let cap = r.capability();
    let provider = reg.resolve(cap, r.selected.as_deref()).ok();
    let (width, height) = (656., 510.);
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
    let mut dialog = el()
        .key("review-generation")
        .size(width, height)
        .radius(19.)
        .fill(c(tone::PANEL))
        .border(1., c(tone::OUTLINE))
        .child(label(title, 18., PAPER).absolute(26., 23.))
        .child(
            icon("review-close", "close", "返回", false, |s, _| {
                s.close_service_dialog()
            })
            .absolute(width - 53., 17.),
        )
        .child(provider_box(reg, r, provider, inner).absolute(26., 68.))
        .child(label("提示词", 13., DIM).absolute(26., 164.))
        .child(references(s, r, inner).absolute(26., 255.));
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
        el().absolute(26., 189.)
            .size(inner, 44.)
            .fill(c(tone::INPUT))
            .radius(10.)
            .border(1., c(tone::EDGE))
            .child(prompt),
    );
    let over_limit = provider.is_some_and(|p| r.uploads.len() > p.reference_limit());
    let message = if !r.error.is_empty() {
        r.error.clone()
    } else if over_limit {
        format!(
            "此服务最多支持 {} 张参考图，请取消部分选择或切换服务。",
            provider.unwrap().reference_limit()
        )
    } else if let Some(p) = provider {
        let detail = if cap.mask() {
            "尺寸随原图或全景投影".to_string()
        } else {
            let mut d = p.size.map_or_else(
                || "服务默认画幅".into(),
                |v| format!("{} × {}", v.width, v.height),
            );
            if cap.video()
                && let Some(secs) = p.seconds
            {
                d.push_str(&format!("  ·  {secs} 秒"));
            }
            d
        };
        format!("{detail}  ·  费用由服务商决定，停止接收可能仍会计费")
    } else {
        "暂无可用服务，尚未发送任何内容".to_owned()
    };
    dialog = dialog
        .child(
            label(message, 13., tone::WARNING)
                .size(inner, 25.)
                .truncate()
                .absolute(26., 361.),
        )
        .child(el().size(inner, 1.).fill(c(tone::EDGE)).absolute(26., 405.))
        .child(
            chip(
                "back-canvas",
                "返回编辑",
                100.,
                false,
                Studio::close_service_dialog,
            )
            .absolute(26., 441.),
        );
    if over_limit {
        dialog = dialog.child(
            el().key("confirm-disabled")
                .size(152., 37.)
                .center()
                .radius(11.)
                .fill(c(tone::SLOT))
                .child(label("请调整参考图", 14., DIM))
                .absolute(width - 178., 438.),
        );
    } else if provider.is_some() {
        dialog = dialog.child(
            primary(
                "confirm-generation",
                "确认发送",
                "send",
                152.,
                |s, tx| {
                    if let Err(e) = s.submit_review() {
                        active(s).error = e;
                    }
                    tx.wake_after(Duration::from_millis(60));
                },
            )
            .absolute(width - 178., 438.),
        );
    }
    el().size(w, h).fill(c(tone::BG)).center().child(dialog)
}
