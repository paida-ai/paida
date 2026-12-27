//! Model dialog input buffers. Never write through to a live workflow while
//! typing. Keep the graph and unknown bindings intact, including dotted keys.
use super::diagnostics::Check;
use paida_generation::{
    Dimensions, Result,
    flow::{Placement, SlotKind, WorkflowFormat, WorkflowParameter, WorkflowPreset, WorkflowSlot},
};
use rune::TextEdit;
use serde_json::Value;
use std::{collections::BTreeMap, str::FromStr};

pub(super) const ROLES: &[(&str, &str, &str)] = &[
    ("prompt", "正向提示词", "84.value"),
    ("seed", "随机种子", "201.seed"),
    ("width", "宽度", "5.width"),
    ("height", "高度", "5.height"),
    ("resolution", "分辨率选项", "5.resolution"),
    ("aspect_ratio", "比例", "5.aspect_ratio"),
    ("megapixels", "百万像素", "73.megapixels"),
    ("ratio_label", "比例选项", "73.aspect_ratio"),
    ("seconds", "秒数", "74.value"),
    ("fps", "实际帧率", "32.fps"),
    ("frames", "帧数", "31.length"),
    ("last_index", "尾帧位置", "32.frame_idx"),
    ("generate_audio", "成片音频开关", "33.enabled"),
];

pub(super) const STANDARD: &[&str] = &[
    "seed",
    "seconds",
    "resolution",
    "aspect_ratio",
    "generate_audio",
];

#[derive(Default)]
pub(super) struct Fields(pub BTreeMap<String, TextEdit>);

fn opt_text<T: ToString>(v: Option<T>) -> String {
    v.map_or_else(String::new, |v| v.to_string())
}

fn csv(v: &str) -> Vec<String> {
    v.split([',', '，'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Fields {
    pub fn put(&mut self, name: &str, v: impl Into<String>) {
        self.0.insert(name.to_owned(), TextEdit::new(v.into()));
    }
    pub fn get(&self, key: &str) -> &str {
        self.0.get(key).map_or("", |f| f.text.trim())
    }
    fn number<T: FromStr>(&self, name: &str, label: &str) -> Result<T> {
        self.get(name).parse().map_err(|_| format!("请检查{label}"))
    }
    fn optional<T: FromStr>(&self, name: &str, label: &str) -> Result<Option<T>> {
        if self.get(name).is_empty() {
            Ok(None)
        } else {
            self.number(name, label).map(Some)
        }
    }

    pub fn format(row: &WorkflowFormat) -> Self {
        let mut f = Self::default();
        f.put("ratio", row.ratio.clone());
        f.put("resolution", row.resolution.clone());
        f.put("width", opt_text((row.width > 0).then_some(row.width)));
        f.put("height", opt_text((row.height > 0).then_some(row.height)));
        f.put("mp", opt_text(row.megapixels));
        f.put("ratio-label", opt_text(row.ratio_label.as_ref()));
        f
    }

    fn build_format(&self) -> Result<WorkflowFormat> {
        let ratio_label = self.get("ratio-label");
        Ok(WorkflowFormat {
            ratio: self.get("ratio").into(),
            resolution: self.get("resolution").into(),
            width: self.number("width", "规格宽度")?,
            height: self.number("height", "规格高度")?,
            megapixels: self.optional("mp", "百万像素")?,
            ratio_label: (!ratio_label.is_empty()).then(|| ratio_label.to_owned()),
        })
    }
}

#[derive(Clone, Copy)]
pub(super) enum Row {
    Base,
    Parameter(usize),
    Literal(usize),
    Slot(usize),
    Format(usize),
}

impl Row {
    pub fn prefix(self) -> String {
        match self {
            Self::Base => "cfg-flow".into(),
            Self::Parameter(i) => format!("cfg-flow-param-{i}"),
            Self::Literal(i) => format!("cfg-flow-literal-{i}"),
            Self::Slot(i) => format!("cfg-flow-slot-{i}"),
            Self::Format(i) => format!("cfg-flow-format-{i}"),
        }
    }
}

pub(super) struct Slot {
    pub ui_key: u64,
    pub kind: SlotKind,
    pub required: bool,
    pub fields: Fields,
}

impl Slot {
    pub fn from(s: &WorkflowSlot) -> Self {
        let mut fields = Fields::default();
        fields.put("target", s.target.clone());
        fields.put("omit", s.optional_inputs.join(", "));
        Self {
            ui_key: super::next_key(),
            kind: s.kind,
            required: s.required,
            fields,
        }
    }

    fn build(&self) -> WorkflowSlot {
        WorkflowSlot {
            kind: self.kind,
            target: self.fields.get("target").into(),
            required: self.required,
            optional_inputs: if self.required {
                vec![]
            } else {
                csv(self.fields.get("omit"))
            },
        }
    }
}

pub(super) struct Parameter {
    pub builtin: bool,
    pub fields: Fields,
    pub placement: Placement,
    pub expanded: bool,
}

pub(super) fn fix_model_inputs(p: &mut WorkflowPreset) {
    for param in &mut p.parameters {
        if !param.standard() {
            param.placement = Placement::Fixed;
        }
    }
}

fn display_scalar(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(v) if serde_json::from_str::<Value>(v).is_err() => v.clone(),
        _ => value.to_string(),
    }
}

impl Parameter {
    pub fn from(item: &WorkflowParameter, targets: &[String]) -> Self {
        let mut fields = Fields::default();
        fields.put("key", item.key.clone());
        fields.put("label", item.label.clone());
        fields.put("value", display_scalar(&item.default));
        fields.put("min", opt_text(item.min));
        fields.put("max", opt_text(item.max));
        fields.put("step", opt_text(item.step));
        fields.put(
            "choices",
            if item.choices.is_empty() {
                String::new()
            } else {
                Value::Array(item.choices.clone()).to_string()
            },
        );
        fields.put("target", targets.join(", "));
        Self {
            builtin: item.standard(),
            fields,
            placement: if item.standard() {
                item.placement
            } else {
                Placement::Fixed
            },
            expanded: false,
        }
    }

    fn build(&self) -> Result<WorkflowParameter> {
        let f = &self.fields;
        let name = f.get("key");
        if !self.builtin && STANDARD.contains(&name) {
            return Err(format!("请从内置参数列表添加 {name}，避免覆盖原有绑定"));
        }
        if name.is_empty() || f.get("label").is_empty() || f.get("value").is_empty() {
            return Err("请填写参数标识、显示名称和默认值".into());
        }
        let raw = f.get("value");
        let default = serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()));
        if !matches!(
            default,
            Value::Number(_) | Value::Bool(_) | Value::String(_)
        ) {
            return Err(format!("{name} 的默认值只能是数值、开关或选项"));
        }
        let choices = if f.get("choices").is_empty() {
            vec![]
        } else {
            serde_json::from_str(f.get("choices"))
                .map_err(|_| format!("{name} 的可选值需为 JSON 数组"))?
        };
        Ok(WorkflowParameter {
            key: name.into(),
            label: f.get("label").into(),
            default,
            placement: if self.builtin {
                self.placement
            } else {
                Placement::Fixed
            },
            choices,
            min: f.optional("min", "最小值")?,
            max: f.optional("max", "最大值")?,
            step: f.optional("step", "步长")?,
        })
    }
}

pub(super) struct Draft {
    pub preset: WorkflowPreset,
    // Project a potentially large graph once, never once per paint. Editing
    // the active draft invalidates this, switching the visible tab does not.
    pub preview: std::cell::OnceCell<Result<super::capabilities::Preview>>,
    pub persisted: bool,
    pub published: bool,
    pub fields: Fields,
    pub slots: Vec<Slot>,
    pub formats: Vec<Fields>,
    pub parameters: Vec<Parameter>,
    pub literals: Vec<super::constants::Literal>,
    pub literal_page: usize,
    pub shot_fields: bool,
    pub show_nodes: bool,
    pub page: usize,
    pub more_bindings: bool,
    pub check: Check,
}

impl Draft {
    pub fn from(preset: WorkflowPreset, persisted: bool) -> Self {
        let mut fields = Fields::default();
        fields.put("label", preset.display_label());
        fields.put("width", opt_text(preset.dimensions.map(|s| s.width)));
        fields.put("height", opt_text(preset.dimensions.map(|s| s.height)));
        fields.put("fps", opt_text(preset.fps));
        fields.put("frames", opt_text(preset.frames));
        fields.put(
            "durations",
            preset
                .durations
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        );
        fields.put("filter", "");
        fields.put("literal-search", "");
        let graph = preset.workflow.as_ref();
        fields.put(
            "output",
            opt_text(graph.and_then(|g| g.output_node.as_ref())),
        );
        for (key, _, _) in ROLES {
            fields.put(&format!("bind-{key}"), "");
        }
        if let Some(graph) = graph {
            for (key, targets) in &graph.bindings {
                if !STANDARD.contains(&key.as_str()) && preset.parameter(key).is_some() {
                    continue;
                }
                fields.put(&format!("bind-{key}"), targets.join(", "));
            }
        }
        let parameters = preset
            .parameters
            .iter()
            .map(|p| {
                let targets = graph.and_then(|g| g.bindings.get(&p.key));
                Parameter::from(p, targets.map_or(&[], Vec::as_slice))
            })
            .collect();
        let slots = preset.slots.iter().map(Slot::from).collect();
        let formats = preset.formats.iter().map(Fields::format).collect();
        Self {
            literals: super::constants::discover(&preset),
            preview: std::cell::OnceCell::new(),
            literal_page: 0,
            shot_fields: false,
            published: persisted && preset.ready(),
            preset,
            persisted,
            fields,
            formats,
            slots,
            parameters,
            show_nodes: false,
            page: 0,
            more_bindings: false,
            check: Check::default(),
        }
    }

    pub fn at(&self, row: Row) -> &Fields {
        match row {
            Row::Base => &self.fields,
            Row::Parameter(i) => &self.parameters[i].fields,
            Row::Literal(i) => &self.literals[i].fields,
            Row::Slot(i) => &self.slots[i].fields,
            Row::Format(i) => &self.formats[i],
        }
    }

    pub fn at_mut(&mut self, row: Row) -> Option<&mut Fields> {
        match row {
            Row::Base => Some(&mut self.fields),
            Row::Parameter(i) => Some(&mut self.parameters.get_mut(i)?.fields),
            Row::Literal(i) => Some(&mut self.literals.get_mut(i)?.fields),
            Row::Slot(i) => Some(&mut self.slots.get_mut(i)?.fields),
            Row::Format(i) => self.formats.get_mut(i),
        }
    }

    pub fn build(&self, id: &str) -> Result<WorkflowPreset> {
        let f = &self.fields;
        let mut p = self.preset.clone();
        p.model_id = id.trim().to_owned();
        if f.get("label") != self.preset.display_label() {
            p.label = f.get("label").to_owned();
        }
        if p.workflow.is_none() {
            p.enabled = false;
            p.default = false;
            return Ok(p);
        }
        p.dimensions = if f.get("width").is_empty() && f.get("height").is_empty() {
            None
        } else {
            Some(
                Dimensions {
                    width: f.number("width", "固定宽度")?,
                    height: f.number("height", "固定高度")?,
                }
                .checked()?,
            )
        };
        p.durations = csv(f.get("durations"))
            .iter()
            .map(|v| v.parse().map_err(|_| "请用逗号分隔可选秒数".to_owned()))
            .collect::<Result<_>>()?;
        p.fps = f.optional("fps", "帧率")?;
        p.frames = f.optional("frames", "帧数")?;
        p.slots = self.slots.iter().map(Slot::build).collect();
        p.formats = self
            .formats
            .iter()
            .map(Fields::build_format)
            .collect::<Result<_>>()?;
        p.parameters = self
            .parameters
            .iter()
            .map(Parameter::build)
            .collect::<Result<_>>()?;
        if let Some(graph) = p.workflow.as_mut() {
            let output = f.get("output");
            graph.output_node = (!output.is_empty()).then(|| output.to_owned());
            graph.bindings.clear();
            for (key, edit) in &f.0 {
                if let Some(role) = key.strip_prefix("bind-") {
                    let targets = csv(&edit.text);
                    if !targets.is_empty() {
                        graph.bindings.insert(role.into(), targets);
                    }
                }
            }
            for (param, row) in p.parameters.iter().zip(&self.parameters) {
                if STANDARD.contains(&param.key.as_str()) {
                    continue;
                }
                let targets = csv(row.fields.get("target"));
                if !targets.is_empty()
                    && graph.bindings.insert(param.key.clone(), targets).is_some()
                {
                    return Err(format!("{} 已有绑定，请更换参数标识", param.key));
                }
            }
        }
        super::constants::apply(self, &mut p)?;
        // Existing receipt fingerprints include legacy placement flags. Do
        // not rewrite an untouched revision merely because it was inspected.
        if self.persisted
            && self
                .preset
                .parameters
                .iter()
                .any(|v| !v.standard() && v.placement != Placement::Fixed)
        {
            let mut old = self.preset.clone();
            fix_model_inputs(&mut old);
            old.default = p.default;
            old.enabled = p.enabled;
            if old == p {
                p.parameters.clone_from(&self.preset.parameters);
            }
        }
        Ok(p)
    }
}
