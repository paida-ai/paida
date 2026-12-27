//! Bind only concrete input targets. A pair of reference images must never
//! implicitly become first and last frames. No sample media/path is displayed.
use super::{
    Draft, Editor,
    controls::*,
    draft::{ROLES, Row, Slot},
};
use paida_generation::{
    Capability,
    flow::{SlotKind, WorkflowSlot},
};
use paida_ui::tokens::space;
use rune::{El, col};
use serde_json::Value;

fn roles(cap: Capability) -> &'static [SlotKind] {
    use SlotKind::*;
    match cap {
        Capability::FirstLastFrame => &[First, Last],
        Capability::ImageToVideo => &[First],
        Capability::ReferenceToVideo => &[Image, Video, Audio],
        Capability::Edit => &[Image],
        Capability::Inpaint | Capability::Panorama => &[Image, Mask],
        _ => &[],
    }
}

fn counters(d: &Draft, w: f32) -> El {
    let mut parts = Vec::new();
    for role in [
        SlotKind::First,
        SlotKind::Last,
        SlotKind::Image,
        SlotKind::Video,
        SlotKind::Audio,
        SlotKind::Mask,
    ] {
        let total = d.slots.iter().filter(|s| s.kind == role).count();
        let min = d
            .slots
            .iter()
            .filter(|s| s.kind == role && s.required)
            .count();
        if total > 0 {
            parts.push(if min == total {
                format!("{} × {total}", role.label())
            } else {
                format!("{} {min}–{total}", role.label())
            });
        }
    }
    if parts.is_empty() {
        note(
            "还没有素材槽。请选定角色，并绑定执行图中实际读取文件的输入。",
            w,
        )
    } else {
        note(parts.join("  ·  "), w)
    }
}

fn slot_row(d: &Draft, i: usize, slot: &Slot, w: f32, managed: bool) -> El {
    let allow = matches!(
        d.preset.capability,
        Capability::ReferenceToVideo | Capability::Edit
    );
    let at = Row::Slot(i);
    let ordinal = d.slots[..=i].iter().filter(|s| s.kind == slot.kind).count();
    let name = format!("{} {ordinal}", slot.kind.label());
    let mut actions = line(w).child(title(name, w - 218.));
    actions = actions
        .child(edit(
            format!("cfg-flow-slot-{i}-required"),
            if slot.required { "必填" } else { "可选" },
            60.,
            Some(slot.required),
            managed || !allow,
            move |d| {
                if let Some(slot) = d.slots.get_mut(i) {
                    slot.required = !slot.required;
                }
            },
        ))
        .child(edit(
            format!("cfg-flow-slot-{i}-up"),
            "上移",
            60.,
            None,
            managed || i == 0,
            move |d| {
                if i > 0 && i < d.slots.len() {
                    d.slots.swap(i, i - 1);
                }
            },
        ))
        .child(edit(
            format!("cfg-flow-slot-{i}-remove"),
            "移除",
            64.,
            None,
            managed,
            move |d| {
                if i < d.slots.len() {
                    d.slots.remove(i);
                }
            },
        ));
    let placeholder = match slot.kind {
        SlotKind::Video => "178.video",
        SlotKind::Audio => "175.audio",
        _ => "170.image",
    };
    let mut body = col()
        .key(format!("cfg-flow-row-{}", slot.ui_key))
        .w(w)
        .shrink_by(0.)
        .gap(space::XXS)
        .child(actions);
    let options = roles(d.preset.capability);
    if !managed && (options.len() > 1 || !options.contains(&slot.kind)) && !options.is_empty() {
        let mut roles = line(w);
        for &kind in options {
            roles = roles.child(edit(
                format!("cfg-flow-slot-{i}-role-{}", kind as usize),
                kind.label(),
                cell(w, options.len()).min(112.),
                Some(slot.kind == kind),
                false,
                move |d| {
                    if let Some(s) = d.slots.get_mut(i) {
                        s.kind = kind;
                        if matches!(kind, SlotKind::First | SlotKind::Last | SlotKind::Mask) {
                            s.required = true;
                        }
                    }
                },
            ));
        }
        body = body.child(roles);
    }
    if slot.required {
        body = body.child(field(d, at, "target", "素材输入", placeholder, w, managed));
    } else {
        body = body.child(fields(
            d,
            at,
            &[
                ("target", "素材输入", placeholder),
                ("omit", "未提供时移除的连线", "56.ref_images.ref_image_0"),
            ],
            w,
            managed,
        ));
    }
    body
}

fn slots(d: &Draft, w: f32, managed: bool) -> El {
    let cap = d.preset.capability;
    let mut body = column(w)
        .child(title("素材角色与数量上限", w))
        .child(counters(d, w));
    if cap == Capability::FirstLastFrame {
        body = body.child(note(
            "首帧和尾帧分别绑定起点与终点。H3 还要检查尾帧位置是否跟随片长。",
            w,
        ));
    }
    if cap == Capability::ReferenceToVideo {
        body = body.child(note(
            "同类素材按槽位顺序排列，每个槽对应一份输入。可选槽需写明空缺时应移除的下游连线。",
            w,
        ));
    }
    if !managed {
        let kinds = roles(cap);
        let mut add = line(w);
        for &kind in kinds {
            let disabled = matches!(kind, SlotKind::First | SlotKind::Last | SlotKind::Mask)
                && d.slots.iter().any(|s| s.kind == kind);
            add = add.child(edit(
                format!("cfg-flow-slot-add-{}", kind as usize),
                format!("＋ {}", kind.label()),
                cell(w, kinds.len()).min(122.),
                None,
                disabled,
                move |d| {
                    d.slots.push(Slot::from(&WorkflowSlot {
                        kind,
                        ..Default::default()
                    }));
                },
            ));
        }
        body = body.child(add);
    }
    for (i, slot) in d.slots.iter().enumerate() {
        body = body.child(slot_row(d, i, slot, w, managed));
    }
    body
}

fn role_list(d: &Draft, w: f32, managed: bool) -> El {
    let help = concat!(
        "使用「节点编号.输入名」，多个目标用逗号分隔。",
        "不能覆盖已有连线，也不能把同一目标分配给两个参数。"
    );
    let mut body = column(w)
        .child(title("执行图输入", w))
        .child(note(help, w))
        .child(fields(
            d,
            Row::Base,
            &[
                ("output", "输出节点编号", "204"),
                ("bind-prompt", "正向提示词", "84.value"),
                ("bind-seed", "随机种子", "201.seed"),
            ],
            w,
            managed,
        ));
    let mut more = Vec::new();
    for &(name, label, placeholder) in ROLES.iter().skip(2) {
        let key = format!("bind-{name}");
        if d.preset.capability.video()
            || matches!(
                name,
                "width" | "height" | "ratio_label" | "megapixels" | "resolution" | "aspect_ratio"
            )
            || !d.fields.get(&key).is_empty()
        {
            more.push((key, label, placeholder));
        }
    }
    for name in d.fields.0.keys() {
        if let Some(role) = name.strip_prefix("bind-")
            && !ROLES.iter().any(|item| item.0 == role)
        {
            more.push((name.clone(), role, "节点编号.输入名"));
        }
    }
    let has_values = more
        .iter()
        .any(|(name, _, _)| !d.fields.get(name).is_empty());
    if has_values || d.more_bindings {
        body = body.child(fields(
            d,
            Row::Base,
            &more
                .iter()
                .map(|(key, label, hint)| (key.as_str(), *label, *hint))
                .collect::<Vec<_>>(),
            w,
            managed,
        ));
    } else if !managed {
        body = body.child(edit(
            "cfg-flow-roles-expand",
            "绑定规格与派生值",
            150.,
            None,
            false,
            |d| d.more_bindings = true,
        ));
    }
    body
}

fn candidates(d: &Draft, w: f32, managed: bool) -> El {
    const PAGE: usize = 10;
    let query = d.fields.get("filter").to_lowercase();
    let mut rows = Vec::new();
    if let Some(graph) = d.preset.workflow.as_ref().and_then(|g| g.graph.as_object()) {
        for (id, node) in graph {
            let class = node["class_type"].as_str().unwrap_or("");
            let Some(inputs) = node["inputs"].as_object() else {
                continue;
            };
            for (name, value) in inputs {
                if !matches!(value, Value::String(_) | Value::Number(_) | Value::Bool(_)) {
                    continue;
                }
                let caption = format!("{id}.{name} · {class}");
                if query.is_empty() || caption.to_lowercase().contains(&query) {
                    rows.push(caption);
                }
            }
        }
    }
    let pages = rows.len().div_ceil(PAGE).max(1);
    let page = d.page.min(pages - 1);
    let mut body = column(w)
        .child(note(
            "这里只显示输入位置。采样、引导等常量请在「模型参数」直接调整。",
            w,
        ))
        .child(field(
            d,
            Row::Base,
            "filter",
            "筛选输入",
            "输入节点编号、类名或输入名",
            w,
            managed,
        ))
        .child(
            line(w)
                .child(title(
                    format!("{} 个输入 · {}/{}", rows.len(), page + 1, pages),
                    w - 168.,
                ))
                .child(edit(
                    "cfg-flow-nodes-prev",
                    "上一页",
                    76.,
                    None,
                    page == 0 || managed,
                    move |d| d.page = page.saturating_sub(1),
                ))
                .child(edit(
                    "cfg-flow-nodes-next",
                    "下一页",
                    76.,
                    None,
                    page + 1 >= pages || managed,
                    move |d| d.page = page + 1,
                )),
        );
    for label in rows.into_iter().skip(page * PAGE).take(PAGE) {
        body = body.child(note(label, w));
    }
    body
}

pub(super) fn render(d: &Draft, w: f32, managed: bool) -> El {
    let mut body = column(w).child(role_list(d, w, managed));
    if !managed {
        body = body.child(button(
            "cfg-flow-nodes",
            if d.show_nodes {
                "收起可绑定输入"
            } else {
                "浏览可绑定输入"
            },
            144.,
            Some(d.show_nodes),
            false,
            |s, _| {
                if let Some(d) = super::modal_mut(s)
                    .and_then(|m| m.flow.as_mut())
                    .and_then(Editor::active_mut)
                {
                    d.show_nodes = !d.show_nodes;
                }
            },
        ));
        if d.show_nodes {
            body = body.child(candidates(d, w, managed));
        }
    }
    if !roles(d.preset.capability).is_empty() || !d.slots.is_empty() {
        body = body.child(divider(w)).child(slots(d, w, managed));
    }
    body
}
