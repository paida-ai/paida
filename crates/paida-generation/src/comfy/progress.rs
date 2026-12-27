//! Only translate events belonging to the accepted prompt. Neither the global
//! queue length nor the number of graph nodes measures how much work is left.
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Update {
    pub text: String,
    pub percent: Option<u8>,
}

impl Update {
    pub fn stage(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            percent: None,
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Signal {
    Progress(Update),
    CheckHistory,
}

#[derive(Clone, Copy)]
enum Phase {
    Sampling,
    Other(&'static str),
}

impl Phase {
    // Labels come from a closed vocabulary. Do not expose provider-supplied
    // titles, node identifiers, exception messages, file paths or prompt text.
    fn from_class(class: &str) -> Self {
        match class {
            "KSamplerSelect" | "BasicScheduler" | "RandomNoise" => Self::Other("准备采样"),
            name if name.contains("Sampler") => Self::Sampling,
            "UNETLoader"
            | "CLIPLoader"
            | "VAELoader"
            | "DualCLIPLoader"
            | "TripleCLIPLoader"
            | "CheckpointLoaderSimple"
            | "LoraLoader"
            | "LoraLoaderModelOnly" => Self::Other("加载模型"),
            "CLIPTextEncode" | "CLIPTextEncodeSDXL" => Self::Other("编码提示词"),
            "LoadImage" | "LoadImageMask" | "LoadAudio" | "VHS_LoadVideo" => {
                Self::Other("处理输入")
            }
            "MiniMaxH3ReferenceToVideo" => Self::Other("处理全能参考"),
            "MiniMaxH3ImageToVideo" | "MiniMaxH3AddGuide" => Self::Other("处理引导帧"),
            "VAEEncode" | "VAEEncodeTiled" => Self::Other("编码画面"),
            "VAEDecode" | "VAEDecodeTiled" => Self::Other("解码画面"),
            "VAEDecodeAudio" => Self::Other("解码声音"),
            "CreateVideo" | "VHS_VideoCombine" => Self::Other("合成视频"),
            "SaveVideo" | "SaveImage" | "SaveAnimatedWEBP" => Self::Other("保存输出"),
            _ => Self::Other("执行节点"),
        }
    }

    fn stage(self) -> &'static str {
        match self {
            Self::Sampling => "采样中",
            Self::Other(text) => text,
        }
    }

    fn reading(self, data: &Value) -> Option<Update> {
        let (value, max) = (data["value"].as_f64()?, data["max"].as_f64()?);
        if !value.is_finite() || !max.is_finite() || value <= 0. || max <= 0. || value > max {
            return None;
        }
        // Some nodes use fractional progress rather than an integer step counter.
        let integral = max <= 9999. && value.fract() == 0. && max.fract() == 0.;
        let text = match self {
            Self::Sampling if integral => format!("采样 {value:.0}/{max:.0} 步"),
            _ => self.stage().to_owned(),
        };
        let percent = ((value / max * 100.).round() as u8).min(100);
        Some(Update {
            text,
            // Never display a rounded-up 100% before a step really finishes.
            percent: (percent > 0).then_some(if value < max { percent.min(99) } else { 100 }),
        })
    }
}

pub(super) struct Meter {
    phases: BTreeMap<String, Phase>,
    active: Option<(String, Phase)>,
}

impl Meter {
    pub fn new(prompt: &Value) -> Self {
        let phases = prompt
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(id, record)| {
                let name = record["class_type"].as_str()?;
                Some((id.clone(), Phase::from_class(name)))
            })
            .collect();
        Self {
            phases,
            active: None,
        }
    }

    fn node(&mut self, id: &str, data: &Value, count: bool) -> Option<Signal> {
        if id.is_empty() || id.len() > 256 {
            return None;
        }
        // progress_state identifies a dynamic child's display node. A
        // following progress packet often carries only the child ID.
        let previous = self.active.as_ref().filter(|(name, _)| name == id);
        let phase = self
            .phases
            .get(id)
            .or_else(|| self.phases.get(data["display_node_id"].as_str()?))
            .or_else(|| self.phases.get(data["display_node"].as_str()?))
            .copied()
            .or_else(|| previous.map(|(_, phase)| *phase))
            .unwrap_or(Phase::Other("执行节点"));
        let reading = if count && data["value"].as_f64() != Some(0.) {
            Some(phase.reading(data)?)
        } else {
            None
        };
        let new = previous.is_none();
        if let Some((_, old)) = self.active.as_mut().filter(|(name, _)| name == id) {
            *old = phase;
        } else {
            self.active = Some((id.to_owned(), phase));
        }
        let update = reading.or_else(|| new.then(|| Update::stage(phase.stage())))?;
        Some(Signal::Progress(update))
    }

    pub fn decode(&mut self, prompt_id: &str, event: &Value) -> Option<Signal> {
        let data = event.get("data")?;
        if data["prompt_id"].as_str()? != prompt_id {
            return None;
        }
        match event["type"].as_str()? {
            "execution_start" => Some(Signal::Progress(Update::stage("开始执行"))),
            "executing" if data.get("node")?.is_null() => Some(Signal::CheckHistory),
            kind @ ("executing" | "progress") => {
                let count = kind == "progress";
                match &data["node"] {
                    Value::String(id) => self.node(id, data, count),
                    Value::Number(n) => self.node(&n.as_u64()?.to_string(), data, count),
                    // Some add-ons report job-scoped progress without a node.
                    // Do not guess the node for a job with no executing event.
                    Value::Null if kind == "progress" => {
                        let current = self
                            .active
                            .as_ref()
                            .map(|(_, phase)| *phase)
                            .unwrap_or(Phase::Other("执行工作流"));
                        current.reading(data).map(Signal::Progress)
                    }
                    _ => None,
                }
            }
            "progress_state" => {
                let nodes = data["nodes"].as_object()?;
                // This snapshot contains every *finished* node too. Prefer
                // the current running one even when keys are out of order.
                let running = |s: &Value| {
                    s["state"] == "running"
                        && s.get("prompt_id")
                            .is_none_or(|p| p.as_str() == Some(prompt_id))
                };
                let active = self
                    .active
                    .as_ref()
                    .and_then(|(id, _)| nodes.get_key_value(id))
                    .filter(|(_, s)| running(s));
                let (id, readout) = active.or_else(|| nodes.iter().find(|(_, s)| running(s)))?;
                self.node(id, readout, true)
            }
            // Only /history is authoritative for failure, output and receipt state.
            "execution_success" | "execution_error" | "execution_interrupted" => {
                Some(Signal::CheckHistory)
            }
            _ => None,
        }
    }
}
