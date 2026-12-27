use super::super::{controls::*, purpose_name};
use super::{Form, Package, confirm};
use crate::studio::services::widgets;
use paida_ui::{paint::label, tokens::*};
use rune::{El, col, el, row};

impl Package {
    pub(in crate::studio::services::settings) fn content(
        &self,
        form: &Form,
        width: f32,
        height: f32,
        managed: bool,
        cancel: El,
    ) -> El {
        let pad = space::MD;
        let w = width - 2. * pad;
        let footer_height = 56.;
        let enabled = self.workflows.iter().filter(|p| p.ready()).count();
        let new = self
            .models
            .iter()
            .filter(|m| !form.profile.models.iter().any(|x| x.id == m.id))
            .count();
        let destination = if form.profile.name.is_empty() {
            "当前 ComfyUI 连接"
        } else {
            &form.profile.name
        };
        let counts = format!(
            "新增 {new} 个模型，为 {} 个已有模型补充方案。共导入 {} 个工作流版本，其中启用 {enabled} 个。",
            self.models.len() - new,
            self.workflows.len()
        );
        let notice = concat!(
            "只导入受信任的模型包。地址、凭据和默认模型保持不变，",
            "不测试连接，也不提交生成。"
        );
        let mut list = column(w)
            .child(title(format!("导入到「{destination}」"), w))
            .child(note(counts, w))
            .child(note(notice, w));
        if self.unchanged > 0 {
            list = list.child(note(
                format!("跳过 {} 个内容相同的已有版本。", self.unchanged),
                w,
            ));
        }
        if self.staged_only > 0 {
            list = list.child(note(
                format!(
                    "{} 个升级版本先存为草稿，不切换现用方案。",
                    self.staged_only
                ),
                w,
            ));
        }
        if self.kept_defaults > 0 {
            list = list.child(note(
                format!(
                    "{} 个用途已设置默认方案，新导入的方案作为备选。",
                    self.kept_defaults
                ),
                w,
            ));
        }
        if form.profile.models.is_empty() && form.profile.workflow.is_some() {
            list = list.child(warning(
                "添加首批模型后，创作时将改用模型列表。原有共享图仍保留在此连接中。",
                w,
            ));
        }
        if let Some(error) = &self.error {
            list = list.child(warning(error, w));
        }
        for (i, model) in self.models.iter().enumerate() {
            let name = if model.display_name() == model.id {
                model.id.clone()
            } else {
                format!("{}  ·  {}", model.display_name(), model.id)
            };
            list = list
                .child(divider(w))
                .child(title(name, w).key(format!("cfg-pack-model-{i}")));
            for (j, wf) in self
                .workflows
                .iter()
                .enumerate()
                .filter(|(_, wf)| wf.model_id == model.id)
            {
                let status = if !wf.ready() {
                    "草稿"
                } else if wf.default {
                    "默认"
                } else {
                    "启用"
                };
                let info = format!(
                    "{}  ·  {} v{}  ·  {}  ·  {} 个素材槽  ·  {} 个参数",
                    purpose_name(wf.capability),
                    wf.label,
                    wf.version,
                    status,
                    wf.slots.len(),
                    wf.parameters.len()
                );
                list = list.child(note(info, w).key(format!("cfg-pack-workflow-{j}")));
            }
        }
        let mut footer = row()
            .size(width, footer_height)
            .items_center()
            .px(pad)
            .gap(space::XS)
            .child(
                label(
                    if managed {
                        "当前只读"
                    } else {
                        "等待确认"
                    },
                    font::CAPTION,
                    MUTED,
                )
                .truncate(),
            )
            .child(el().grow(1.))
            .child(cancel);
        if !managed {
            footer = footer.child(widgets::solid_action(
                "cfg-pack-confirm",
                "确认导入",
                None,
                102.,
                32.,
                confirm,
            ));
        }
        col()
            .size(width, height)
            .child(
                col()
                    .key("cfg-pack-scroll")
                    .size(width, height - footer_height - space::HAIR)
                    .px(pad)
                    .py(space::XS)
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .clip_rounded(0.)
                    .child(list),
            )
            .child(divider(width))
            .child(footer)
    }
}
