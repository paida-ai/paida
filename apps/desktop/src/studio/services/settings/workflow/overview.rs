//! Provider and model entry points plus the workflow revision selector.
use super::{
    Draft, Editor, Form, Tab, capabilities, controls::*, draft::Row, modal_mut, operations,
    purpose_name,
};
use crate::studio::services::widgets;
use paida_generation::Capability;
use paida_ui::tokens::space;
use rune::{El, col};

pub(in crate::studio::services::settings) fn provider_summary(
    f: &Form,
    w: f32,
    _managed: bool,
) -> El {
    let text = if f.show_shared_graph {
        "收起旧版绑定"
    } else if f.profile.workflow.is_some() {
        "旧版共享绑定 · 已配置"
    } else {
        "旧版共享绑定"
    };
    let mut body = column(w).child(button(
        "cfg-shared-bindings",
        text,
        160_f32.min(w),
        Some(f.show_shared_graph),
        false,
        |s, _| {
            if let Some(edit) = &mut s.gen_ui.editor {
                edit.show_shared_graph = !edit.show_shared_graph;
            }
        },
    ));
    if f.show_shared_graph {
        body = body.child(note(
            "仅兼容未配置独立工作流的旧模型。新模型请从上方「添加模型」进入。",
            w,
        ));
    }
    body
}

pub(in crate::studio::services::settings) fn basic_summary(
    f: &Form,
    editor: &Editor,
    w: f32,
    managed: bool,
) -> El {
    let mut body = column(w).child(divider(w));
    if editor.has_variants() {
        let text = if managed {
            "查看工作流"
        } else {
            "管理工作流"
        };
        let show_check = w >= 395. && editor.active().is_some();
        let taken = if show_check {
            230. + space::XS * 2.
        } else {
            128. + space::XS
        };
        let mut heading = line(w).child(title("工作流能力", w - taken));
        if show_check {
            heading = heading.child(button(
                "cfg-flow-open-dependencies",
                "依赖检查",
                102.,
                None,
                false,
                |s, _| go(s, Tab::Dependencies),
            ));
        }
        body = body
            .child(
                heading.child(button("cfg-flow-start", text, 128., None, false, |s, _| {
                    go(s, Tab::Workflow)
                })),
            )
            .child(variants(editor, w, true));
        let Some(draft) = editor.active() else {
            return body.child(note("选择一个方案查看参数，或从「工作流」继续导入。", w));
        };
        if draft.preset.workflow.is_none() {
            return body.child(warning(
                "这份画布尚未配对执行图，请从「工作流」完成配对。",
                w,
            ));
        }
        return body.child(capabilities::render(f, draft, w, true));
    }
    if f.profile.workflow.is_some() && editor.legacy_route && !f.profile.models.is_empty() {
        body = body.child(note(
            "此模型沿用旧版共享图。可复制旧绑定，再为此模型单独设置参数。",
            w,
        ));
    } else {
        body = body
            .child(note(
                "填写模型 ID，选择用途并导入 ComfyUI 工作流。一个模型可以配置多个用途。",
                w,
            ))
            .child(note(
                "步数、CFG、LoRA 等随模型保存。创作时只调整画幅、时长等镜头参数。",
                w,
            ));
    }
    if managed {
        return body;
    }
    body.child(widgets::solid_action(
        "cfg-flow-start",
        "添加工作流",
        Some("add"),
        132.,
        32.,
        |s, _| go(s, Tab::Workflow),
    ))
}

fn status(d: &Draft) -> String {
    let p = &d.preset;
    let status = if p.default && p.ready() {
        "默认"
    } else if p.ready() {
        "已启用"
    } else if p.workflow.is_none() {
        "待配对"
    } else if d.published {
        "草稿 · 保留现用版"
    } else {
        "草稿"
    };
    format!(" · v{} · {status}", p.version)
}

fn variants(editor: &Editor, w: f32, basic: bool) -> El {
    let cols = if w >= 548. && editor.drafts.len() > 1 {
        2
    } else {
        1
    };
    let prefix = if basic {
        "cfg-flow-summary-variant"
    } else {
        "cfg-flow-variant"
    };
    let mut list = col().w(w).shrink_by(0.).gap(space::XXS);
    for (group, chunk) in editor.drafts.chunks(cols).enumerate() {
        let mut entries = line(w);
        for (offset, entry) in chunk.iter().enumerate() {
            let index = group * cols + offset;
            entries = entries.child(with_status(
                format!("{prefix}-{index}"),
                super::name_for(entry.preset.capability, entry.fields.get("label")),
                &status(entry),
                cell(w, cols),
                Some(index == editor.index),
                false,
                move |s, _| {
                    if let Some(m) = s
                        .gen_ui
                        .editor
                        .as_mut()
                        .and_then(|f| f.model_modal.as_mut())
                        && let Some(flow) = &mut m.flow
                    {
                        flow.select(index);
                        m.error = None;
                    }
                },
            ));
        }
        list = list.child(entries);
    }
    list
}

fn links(w: f32) -> El {
    let narrow = w < 350.;
    let width = cell(w, 4);
    line(w)
        .child(button(
            "cfg-flow-open-bindings",
            if narrow { "绑定" } else { "节点绑定" },
            width,
            None,
            false,
            |s, _| go(s, Tab::Bindings),
        ))
        .child(capabilities::params(
            "cfg-flow-shot-parameters",
            width,
            true,
        ))
        .child(capabilities::params(
            "cfg-flow-open-parameters",
            width,
            false,
        ))
        .child(button(
            "cfg-flow-open-dependencies",
            if narrow { "检查" } else { "依赖检查" },
            width,
            None,
            false,
            |s, _| go(s, Tab::Dependencies),
        ))
}
fn purposes(editor: &Editor, w: f32, managed: bool) -> El {
    let cols = if w < 400. { 2 } else { 4 };
    let mut body = col()
        .w(w)
        .shrink_by(0.)
        .gap(space::XXS)
        .child(title("工作流用途", w));
    let caps = [
        Capability::Image,
        Capability::Edit,
        Capability::Inpaint,
        Capability::Panorama,
        Capability::Video,
        Capability::ImageToVideo,
        Capability::FirstLastFrame,
        Capability::ReferenceToVideo,
    ];
    for block in caps.chunks(cols) {
        let mut r = line(w);
        for &cap in block {
            let key = match cap {
                Capability::Video => "video",
                Capability::Image => "image",
                Capability::Edit => "edit",
                Capability::Inpaint => "inpaint",
                Capability::Panorama => "panorama",
                Capability::ImageToVideo => "first",
                Capability::FirstLastFrame => "first-last",
                Capability::ReferenceToVideo => "reference",
                _ => unreachable!(),
            };
            r = r.child(button(
                format!("cfg-flow-purpose-{key}"),
                purpose_name(cap),
                cell(w, cols),
                Some(editor.purpose == cap),
                managed,
                move |s, _| {
                    let Some(m) = modal_mut(s) else { return };
                    let Some(flow) = &mut m.flow else { return };
                    if let Some(d) = flow.active_mut() {
                        if d.published || d.preset.capability == cap {
                            return;
                        }
                        if [
                            d.preset.capability.label(),
                            purpose_name(d.preset.capability),
                        ]
                        .contains(&d.fields.get("label"))
                        {
                            d.fields.put("label", purpose_name(cap));
                        }
                        d.preset.capability = cap;
                        d.preset.enabled = false;
                        d.preset.default = false;
                    }
                    flow.purpose = cap;
                    m.error = None;
                },
            ));
        }
        body = body.child(r);
    }
    body
}

fn import_actions(f: &Form, w: f32, managed: bool) -> El {
    if managed {
        return note("此连接由部署配置管理。更新方案请联系部署人员。", w);
    }
    let shared = f.profile.workflow.is_some();
    let mut actions = line(w).child(button(
        "cfg-flow-import",
        "导入工作流",
        if shared { cell(w, 2) } else { 128. },
        None,
        false,
        |s, tx| operations::import(s, tx, false),
    ));
    if shared {
        actions = actions.child(button(
            "cfg-flow-copy",
            "复制旧版绑定",
            cell(w, 2),
            None,
            false,
            |s, _| operations::copy_shared(s),
        ));
    }
    actions
}

pub(super) fn empty(f: &Form, editor: &Editor, w: f32, managed: bool) -> El {
    let mut body = column(w)
        .key("cfg-flow-import-page")
        .child(title("为这个模型添加工作流", w))
        .child(note(
            concat!(
                "选择用途，再导入受信任的 JSON。",
                "支持 API 执行图和可识别的画布。无法直接运行的画布可先配对 API 图。导入不会提交生成。"
            ),
            w,
        ))
        .child(purposes(editor, w, managed));
    let tip = match editor.purpose {
        Capability::FirstLastFrame => {
            Some("选择能分别指定开始和结束画面的工作流。导入后核对首帧、尾帧和尾帧位置。")
        }
        Capability::ReferenceToVideo => {
            Some("参考素材不固定起止画面。导入后可查看可用的图片、视频和音频数量。")
        }
        Capability::ImageToVideo => {
            Some("使用一张首帧图指定开始画面。若还要指定结束画面，请选择「首尾帧」。")
        }
        _ => None,
    };
    if let Some(tip) = tip {
        body = body.child(note(tip, w).key("cfg-flow-purpose-hint"));
    }
    body = body.child(import_actions(f, w, managed));
    if editor.has_variants() {
        body = body.child(button(
            "cfg-flow-cancel-add",
            "返回方案列表",
            120.,
            None,
            false,
            |s, _| {
                if let Some(m) = s
                    .gen_ui
                    .editor
                    .as_mut()
                    .and_then(|f| f.model_modal.as_mut())
                    && let Some(flow) = &mut m.flow
                {
                    flow.select(0);
                    m.error = None;
                }
            },
        ));
    }
    body
}

pub(super) fn unpaired(d: &Draft, w: f32, managed: bool) -> El {
    let mut body = column(w).child(warning(
        "当前画布尚未识别为执行图，请先配对 API 图或保存草稿",
        w,
    ));
    if let Some(a) = &d.preset.analysis {
        body = body.child(note(
            format!(
                "{} 个节点 · {} 条连线 · {} 个分组 · {} 个素材入口",
                a.nodes,
                a.links,
                a.groups,
                a.sources.len()
            ),
            w,
        ));
        for hint in &a.hints {
            body = body.child(note(hint, w));
        }
    }
    body.child(note("请从同一份 ComfyUI 画布导出 API 格式工作流，或选择已绑定执行图的方案。配对后请核对节点、素材顺序和输出。",w))
        .child(button("cfg-flow-pair","配对 API 执行图",144.,None,managed,|s,tx|operations::import(s,tx,true)))
}

fn release(d: &Draft, w: f32, managed: bool) -> El {
    let p = &d.preset;
    let cw = cell(w, 3);
    line(w)
        .child(button(
            "cfg-flow-draft",
            "保留草稿",
            cw,
            Some(!p.enabled),
            managed,
            |s, _| {
                if let Some(m) = modal_mut(s)
                    && let Some(editor) = &mut m.flow
                {
                    m.error = editor.review(&m.id_edit.text, false).err();
                }
            },
        ))
        .child(button(
            "cfg-flow-enable",
            "校验并启用",
            cw,
            Some(p.enabled),
            managed,
            |s, _| {
                if let Some(m) = modal_mut(s)
                    && let Some(editor) = &mut m.flow
                {
                    m.error = editor.review(&m.id_edit.text, true).err();
                }
            },
        ))
        .child(button(
            "cfg-flow-default",
            "设为默认",
            cw,
            Some(p.default),
            managed || !p.ready(),
            |s, _| {
                if let Some(m) = modal_mut(s)
                    && let Some(editor) = &mut m.flow
                {
                    editor.set_default();
                    m.error = None;
                }
            },
        ))
}

pub(super) fn render(f: &Form, editor: &Editor, w: f32, managed: bool) -> El {
    let Some(d) = editor.active() else {
        return empty(f, editor, w, managed);
    };
    let mut body = column(w).key(format!(
        "cfg-flow-selected-{}-{}",
        editor.index,
        d.preset.workflow.is_some()
    ));
    body = body.child(variants(editor, w, false));
    if !managed {
        body = body.child(button(
            "cfg-flow-add-variant",
            "＋ 添加工作流",
            128.,
            None,
            false,
            |s, _| {
                if let Some(m) = modal_mut(s)
                    && let Some(flow) = &mut m.flow
                {
                    flow.index = flow.drafts.len();
                    flow.confirm_remove = false;
                    m.error = None;
                }
            },
        ));
    }
    let p = &d.preset;
    if editor.legacy_route {
        let changed = concat!(
            "切换后，此模型只使用这里的方案。",
            "若只有草稿，创作时将无法选择它。旧版共享图仍保留给其他模型。"
        );
        body = body.child(warning(changed, w)).child(button(
            "cfg-flow-replace-shared",
            "确认此模型改用独立工作流",
            w,
            Some(editor.replace_legacy),
            managed,
            |s, _| {
                if let Some(m) = modal_mut(s)
                    && let Some(flow) = &mut m.flow
                {
                    flow.replace_legacy = !flow.replace_legacy;
                    m.error = None;
                }
            },
        ));
    }
    if let Some(graph) = &p.workflow {
        let n = graph.graph.as_object().map_or(0, |g| g.len());
        let details = format!(
            "已识别 · {n} 个执行节点 · {} 个素材槽 · {} 个绑定参数",
            d.slots.len(),
            d.parameters.len()
        );
        body = body
            .child(note(details, w).key("cfg-flow-recognized"))
            .child(release(d, w, managed));
        body = body
            .child(links(w))
            .child(capabilities::render(f, d, w, false));
    } else {
        body = body.child(unpaired(d, w, managed));
    }
    if editor.drafts.len() > 1 {
        body = body.child(note(
            "创作时按用途和素材数量自动匹配。多条工作流都能处理同一组素材时，请指定一个默认方案。",
            w,
        ));
    }
    body = body.child(divider(w)).child(field(
        d,
        Row::Base,
        "label",
        "方案名称",
        "如 SelfLift 双采",
        w,
        managed,
    ));
    if !d.published {
        body = body.child(purposes(editor, w, managed));
    }
    if d.persisted || p.version > 1 {
        let count = f
            .profile
            .workflows
            .iter()
            .filter(|wf| wf.model_id == p.model_id && wf.variant_id == p.variant_id)
            .count();
        let history = concat!(
            "修改已启用的执行图、参数或绑定会另存新版。",
            "原版可供已有任务使用，存草稿不会切换现用版本。"
        );
        body = body.child(note(format!("已保存 {count} 个版本。{history}"), w));
    }
    if !managed {
        let mut actions = line(w);
        if p.workflow.is_some() {
            actions = actions.child(button(
                "cfg-flow-update",
                "更新执行图",
                cell(w, 2),
                None,
                false,
                |s, tx| operations::import(s, tx, true),
            ));
        }
        if editor.confirm_remove {
            body = body.child(warning(
                "移除当前方案及所有历史版本后，旧任务将无法再用这些版本。保存模型前仍可取消。",
                w,
            ));
        }
        body = body.child(actions.child(button(
            "cfg-flow-remove",
            if editor.confirm_remove {
                "确认移除"
            } else {
                "移除方案"
            },
            cell(w, 2),
            None,
            false,
            |s, _| {
                if let Some(m) = modal_mut(s)
                    && let Some(flow) = &mut m.flow
                {
                    flow.remove();
                    m.error = None;
                }
            },
        )));
    }
    body
}
