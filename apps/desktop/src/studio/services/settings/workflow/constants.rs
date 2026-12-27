//! Direct, safe model inputs in the active API graph. Reading or inspecting
//! a literal never rewrites the graph. Only an edited value becomes a named
//! fixed binding on save. The key stays entirely inside device settings.
use super::{
    Draft,
    controls::*,
    draft::{Fields, Row},
};
use paida_generation::{
    Result, Workflow,
    flow::{WorkflowParameter, WorkflowPreset, editable_scalar_target},
};
use paida_ui::tokens::space;
use rune::{El, col};
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) struct Literal {
    pub(super) target: String,
    class: String,
    label: String,
    original: Value,
    pub fields: Fields,
}

fn friendly(field: &str) -> (u8, &str) {
    match field {
        "steps" => (0, "采样步数"),
        "cfg" | "cfg_scale" => (1, "CFG 引导强度"),
        "guidance" | "guidance_scale" => (2, "引导强度"),
        "strength_model" => (3, "LoRA 模型强度"),
        "strength_clip" => (4, "LoRA 文本强度"),
        "denoise" => (5, "降噪强度"),
        "sampler_name" | "sampler" => (6, "采样器"),
        "scheduler" => (7, "调度器"),
        "start_at_step" => (8, "起始步数"),
        "end_at_step" => (9, "结束步数"),
        "transition_step" => (10, "切换步数"),
        "shift" => (11, "采样偏移"),
        "crf" => (12, "编码质量"),
        "quality" => (13, "输出质量"),
        other => (14, other),
    }
}

fn active_nodes(wf: &Workflow) -> BTreeSet<&str> {
    let mut seen = BTreeSet::new();
    let mut pending: Vec<_> = wf.output_node.as_deref().into_iter().collect();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        for value in wf.graph[id]["inputs"]
            .as_object()
            .into_iter()
            .flat_map(|n| n.values())
        {
            if let Some(pair) = value.as_array()
                && pair.len() == 2
                && pair[1].is_u64()
                && let Some(source) = pair[0].as_str()
                && wf.graph[source].is_object()
            {
                pending.push(source);
            }
        }
    }
    seen
}

pub(super) fn discover(preset: &WorkflowPreset) -> Vec<Literal> {
    let Some(wf) = &preset.workflow else {
        return vec![];
    };
    let bound = wf
        .bindings
        .values()
        .flatten()
        .map(String::as_str)
        .chain(preset.slots.iter().map(|s| s.target.as_str()))
        .collect::<BTreeSet<_>>();
    let mut items = Vec::new();
    for id in active_nodes(wf) {
        let node = &wf.graph[id];
        let class = node["class_type"].as_str().unwrap_or("");
        for (name, value) in node["inputs"].as_object().into_iter().flatten() {
            if value.is_array() || value.is_object() {
                continue;
            }
            let target = format!("{id}.{name}");
            if bound.contains(target.as_str()) || !editable_scalar_target(&wf.graph, &target) {
                continue;
            }
            // Restrict free strings to short, conventional selector inputs.
            // Prompt data, weight names and arbitrary text remain private.
            if value.is_string()
                && !matches!(
                    name.as_str(),
                    "sampler"
                        | "sampler_name"
                        | "scheduler"
                        | "method"
                        | "upscale_method"
                        | "interpolation"
                        | "noise_mode"
                        | "blend_mode"
                        | "add_noise"
                        | "return_with_leftover_noise"
                )
            {
                continue;
            }
            let (rank, label) = friendly(name);
            let mut fields = Fields::default();
            fields.put("value", display(value));
            items.push((
                rank,
                Literal {
                    target,
                    class: class.to_owned(),
                    label: label.to_owned(),
                    original: value.clone(),
                    fields,
                },
            ));
        }
    }
    items.sort_by_key(|(rank, _)| *rank);
    items.into_iter().map(|(_, item)| item).collect()
}

fn display(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}

impl Literal {
    pub(super) fn changed(&self) -> bool {
        self.fields.get("value") != display(&self.original)
    }

    pub(super) fn summary(&self) -> Option<String> {
        // Only recognise well-known safe input names in the overview.
        // The complete set remains available inside the parameter editor.
        let (_, name) = self.target.split_once('.')?;
        let (rank, label) = friendly(name);
        if rank >= 14 {
            return None;
        }
        Some(format!("{label} {}", display(&self.original)))
    }

    fn current(&self) -> Result<Value> {
        let raw = self.fields.get("value");
        let invalid = || format!("{} · 请检查节点 {} 的输入值", self.label, self.target);
        if self.original.is_string() {
            if raw.is_empty() {
                return Err(invalid());
            }
            return Ok(Value::String(raw.to_owned()));
        }
        let value = serde_json::from_str::<Value>(raw).map_err(|_| invalid())?;
        let valid = if self.original.is_boolean() {
            value.is_boolean()
        } else if self.original.is_u64() {
            value.is_u64()
        } else if self.original.is_i64() {
            value.is_i64()
        } else {
            value.is_number()
        };
        if !valid {
            return Err(invalid());
        }
        Ok(value)
    }
}

pub(super) fn apply(draft: &Draft, preset: &mut WorkflowPreset) -> Result<()> {
    let Some(graph) = preset.workflow.as_mut() else {
        return Ok(());
    };
    let mut serial = 0;
    for literal in draft.literals.iter().filter(|item| item.changed()) {
        let value = literal.current()?;
        if value == literal.original {
            continue;
        }
        if graph
            .bindings
            .values()
            .flatten()
            .any(|target| target == &literal.target)
        {
            return Err(format!(
                "{} 已有绑定，请恢复原值或解除重复绑定",
                literal.target
            ));
        }
        if !editable_scalar_target(&graph.graph, &literal.target) {
            return Err("此节点输入不支持修改".into());
        }
        let key = loop {
            serial += 1;
            let key = format!("fixed_{serial}");
            if !graph.bindings.contains_key(&key) && !preset.parameters.iter().any(|p| p.key == key)
            {
                break key;
            }
        };
        graph
            .bindings
            .insert(key.clone(), vec![literal.target.clone()]);
        preset.parameters.push(WorkflowParameter {
            key,
            label: literal.label.clone(),
            default: value,
            ..Default::default()
        });
    }
    Ok(())
}

fn literal(d: &Draft, i: usize, item: &Literal, w: f32, managed: bool) -> El {
    let width = if w >= 420. { w * 0.38 } else { w };
    let source = format!("{} · {}", item.class, item.target);
    let input = if let Some(value) = item.original.as_bool() {
        let value = item.fields.get("value").parse::<bool>().unwrap_or(value);
        let mut switches = line(width);
        for (key, caption, on) in [("on", "开启", true), ("off", "关闭", false)] {
            switches = switches.child(edit(
                format!("cfg-flow-literal-{i}-{key}"),
                caption,
                cell(width, 2),
                Some(on == value),
                managed,
                move |d| {
                    if let Some(item) = d.literals.get_mut(i) {
                        item.fields.put("value", on.to_string());
                    }
                },
            ));
        }
        col()
            .w(width)
            .gap(space::XXS)
            .child(note(&item.label, width))
            .child(switches)
    } else {
        field(
            d,
            Row::Literal(i),
            "value",
            &item.label,
            "模型默认值",
            width,
            managed,
        )
    };
    let info_w = if w >= 420. { w - width - space::XS } else { w };
    let details = line(info_w).child(note(source, info_w - 76.)).child(edit(
        format!("cfg-flow-literal-{i}-reset"),
        "恢复",
        68.,
        None,
        managed || !item.changed(),
        move |d| {
            if let Some(item) = d.literals.get_mut(i) {
                item.fields.put("value", display(&item.original));
            }
        },
    ));
    let row = if w >= 420. { line(w) } else { column(w) };
    row.key(format!("cfg-flow-literal-row-{i}"))
        .child(input)
        .child(details)
}

pub(super) fn render(d: &Draft, w: f32, managed: bool) -> El {
    const COUNT: usize = 8;
    let mut body = column(w)
        .key("cfg-flow-literals")
        .child(title("其他节点输入", w));
    if d.literals.is_empty() {
        return body.child(note("没有其他可调的数值、开关或采样选项。", w));
    }
    let query = d.fields.get("literal-search").to_lowercase();
    let matches = d
        .literals
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            query.is_empty()
                || [&item.target, &item.class, &item.label]
                    .iter()
                    .any(|text| text.to_lowercase().contains(&query))
        })
        .collect::<Vec<_>>();
    if !managed && d.literals.len() > COUNT {
        body = body.child(field(
            d,
            Row::Base,
            "literal-search",
            "搜索节点或输入",
            "如 CFG、采样器、LoRA、节点编号",
            w,
            false,
        ));
    }
    let pages = matches.len().div_ceil(COUNT).max(1);
    let page = d.literal_page.min(pages - 1);
    if pages > 1 {
        let mut pager = line(w).child(note(
            format!("{} 项 · 第 {} / {pages} 页", matches.len(), page + 1),
            w - 160.,
        ));
        for (key, caption, next, disabled) in [
            ("prev", "上一页", page.saturating_sub(1), page == 0),
            ("next", "下一页", page + 1, page + 1 >= pages),
        ] {
            pager = pager.child(button(
                format!("cfg-flow-literals-{key}"),
                caption,
                72.,
                None,
                disabled,
                move |s, _| {
                    if let Some(item) = s
                        .gen_ui
                        .editor
                        .as_mut()
                        .and_then(|f| f.model_modal.as_mut())
                        .and_then(|m| m.flow.as_mut())
                        .and_then(super::Editor::active_mut)
                    {
                        item.literal_page = next;
                    }
                },
            ));
        }
        body = body.child(pager);
    }
    if matches.is_empty() {
        return body.child(note("未找到匹配的输入。", w));
    }
    for (i, item) in matches.into_iter().skip(page * COUNT).take(COUNT) {
        body = body.child(literal(d, i, item, w, managed));
    }
    body
}
