//! A bounded converter for the known SelfLift H3 editor layout.
//! Never run editor JavaScript or evaluate expressions. Unknown layouts
//! stay as analysis-only drafts and can be paired with an exported API graph.
use super::*;
use serde_json::{Map, json};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;
mod widgets;

type Id = u64;
type Fields = Map<String, Value>;

struct Canvas<'a> {
    nodes: BTreeMap<Id, &'a Value>,
    links: BTreeMap<Id, &'a Value>,
    setters: BTreeMap<&'a str, Id>,
}

fn relay(node: &Value) -> Option<&str> {
    node["widgets_values"][0]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
}

impl<'a> Canvas<'a> {
    fn read(value: &'a Value) -> Option<Self> {
        if value["version"].as_f64()? != 0.4
            || value["definitions"]["subgraphs"]
                .as_array()
                .is_some_and(|v| !v.is_empty())
        {
            return None;
        }
        let mut nodes = BTreeMap::new();
        let mut setters = BTreeMap::new();
        let mut links = BTreeMap::new();
        for n in value["nodes"].as_array()? {
            let id = n["id"].as_u64()?;
            if id == 0 || nodes.insert(id, n).is_some() {
                return None;
            }
            if n["type"] == "SetNode" && setters.insert(relay(n)?, id).is_some() {
                return None;
            }
        }
        for l in value["links"].as_array()? {
            if l.as_array()?.len() != 6 || links.insert(l[0].as_u64()?, l).is_some() {
                return None;
            }
        }
        Some(Self {
            nodes,
            links,
            setters,
        })
    }

    fn live(&self, id: Id) -> Option<&'a Value> {
        self.nodes.get(&id).copied().filter(|n| n["mode"] == 0)
    }

    /// Cross-check both ends of the link. The source output index matters
    /// for width/height, integer math, latent inputs, and video vs. audio.
    fn source(&self, node: Id, index: usize) -> Option<(Id, u64)> {
        let port = &self.live(node)?["inputs"][index];
        let link_id = port["link"].as_u64()?;
        let link = self.links.get(&link_id)?;
        if link[3] != node || link[4] != index as u64 {
            return None;
        }
        let parent = link[1].as_u64()?;
        let slot = link[2].as_u64()?;
        let source = self.live(parent)?;
        let output = source["outputs"]
            .as_array()?
            .get(usize::try_from(slot).ok()?)?;
        let exact = link[5] == output["type"] && link[5] == port["type"];
        let relay_input = self.live(node)?["type"] == "SetNode"
            && link[5] == "*"
            && output["type"] == port["type"];
        let duration = self.live(node)?["type"] == "ComfyMathExpression"
            && port["name"] == "values.a"
            && link[5] == "FLOAT,INT,BOOLEAN"
            && port["type"] == link[5]
            && output["type"] == "FLOAT";
        if !output["links"]
            .as_array()?
            .iter()
            .any(|item| item == link_id)
            || !(exact || relay_input || duration)
        {
            return None;
        }
        if source["type"] != "GetNode" {
            return Some((parent, slot));
        }
        if slot != 0 {
            return None;
        }
        let setter = *self.setters.get(relay(source)?)?;
        let input = self.live(setter)?["inputs"].as_array()?;
        if input.len() != 1 || input[0]["type"] != output["type"] {
            return None;
        }
        // Only a single named relay is understood. Reject cycles and chains.
        let upstream = self.links.get(&input[0]["link"].as_u64()?)?[1].as_u64()?;
        if self.live(upstream)?["type"] == "GetNode" {
            return None;
        }
        self.source(setter, 0)
    }

    fn graph(&self, output: Id) -> Option<Value> {
        let mut graph = Map::new();
        let mut pending = vec![output];
        let mut singletons = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if graph.contains_key(&id.to_string()) {
                continue;
            }
            let n = self.live(id)?;
            let class = n["type"].as_str()?;
            if matches!(
                class,
                "SelfLiftAvatarH3Sampler"
                    | "MiniMaxH3ReferenceToVideo"
                    | "PrimitiveStringMultiline"
                    | "ResolutionSelector"
                    | "ComfyMathExpression"
                    | "PrimitiveFloat"
                    | "VHS_VideoCombine"
            ) && !singletons.insert(class)
            {
                return None;
            }
            let mut fields = Fields::new();
            for (i, port) in n["inputs"].as_array().into_iter().flatten().enumerate() {
                if port["link"].is_null() {
                    continue;
                }
                let (parent, slot) = self.source(id, i)?;
                let key = port["name"].as_str()?;
                if !widgets::socket(class, key)
                    || fields
                        .insert(key.into(), json!([parent.to_string(), slot]))
                        .is_some()
                {
                    return None;
                }
                pending.push(parent);
            }
            widgets::decode(class, n, &mut fields)?;
            graph.insert(id.to_string(), json!({"class_type":class,"inputs":fields}));
        }
        if singletons.len() != 7 || graph.len() > 256 {
            return None;
        }
        Some(Value::Object(graph))
    }
}

fn offer_standard_sizes(preset: &mut WorkflowPreset) -> Option<()> {
    let source = preset.formats.first()?.clone();
    let fixed = source.ratio_label.as_ref()?;
    let graph = preset.workflow.as_ref()?.graph.as_object()?;
    let selector = graph
        .values()
        .find(|v| v["class_type"] == "ResolutionSelector")?;
    let alignment = u32::try_from(selector["inputs"]["multiple"].as_u64()?).ok()?;
    // Retain the original defaults even when the editor used a custom size.
    let mut choices = Vec::new();
    let mut active = source.resolution.clone();
    let mut found = false;
    for label in ["16:9 (Widescreen)", "9:16 (Portrait Widescreen)"] {
        for (resolution, mp) in [("448P", 0.32), ("480P", 0.4), ("720P", 0.9), ("1080P", 2.0)] {
            let d = resolution_selector_dimensions(label, mp, alignment).ok()?;
            if d.width % 32 != 0 || d.height % 32 != 0 {
                continue;
            }
            if fixed == label && source.megapixels == Some(mp) {
                active = resolution.into();
                found = true;
            }
            choices.push(WorkflowFormat {
                ratio: label.split_whitespace().next()?.into(),
                resolution: resolution.into(),
                width: d.width,
                height: d.height,
                megapixels: Some(mp),
                ratio_label: Some(label.into()),
            });
        }
    }
    if !found {
        choices.push(source);
    }
    preset.formats = choices;
    preset
        .parameters
        .iter_mut()
        .find(|p| p.key == "resolution")?
        .default = json!(active);
    preset.durations.extend([5, 8, 10, 14]);
    preset.durations.sort_unstable();
    preset.durations.dedup();
    Some(())
}

pub(super) fn convert(
    value: &Value,
    model: &str,
    report: &WorkflowAnalysis,
) -> Option<WorkflowPreset> {
    let output = report.output_node.as_deref()?.parse::<Id>().ok()?;
    let editor = Canvas::read(value)?;
    if editor.live(output)?["type"] != "VHS_VideoCombine" {
        return None;
    }
    let api = editor.graph(output)?;
    // Reuse the API importer including media sanitization, role inference,
    // scalar bindings, active-output analysis and node validation.
    let mut p = WorkflowPreset::import(api, model, Capability::ReferenceToVideo).ok()?;
    if p.timing != Timing::H3
        || p.fps != Some(24)
        || p.audio != AudioControl::AlwaysOn
        || p.slots.is_empty()
        || p.slots.iter().any(|s| s.required)
    {
        return None;
    }
    offer_standard_sizes(&mut p)?;
    p.validated_layout().ok()?;
    let mut analysis = report.clone();
    analysis
        .hints
        .retain(|s| !s.starts_with("画布只提供分析线索"));
    analysis.hints.push(
        "已识别 SelfLift 双采。已移除示例提示词、示例媒体和输出元数据，请核对模型参数与依赖。"
            .into(),
    );
    analysis.sources = p.slots.clone();
    p.analysis = Some(analysis);
    Some(p)
}
