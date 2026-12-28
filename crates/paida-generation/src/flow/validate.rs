//! Keep disabled drafts editable. Enabling, planning and dispatch run the
//! same structural and semantic checks; none require live service access.
use super::{compile::Layout, *};
use crate::{Driver, Profile};
use serde_json::json;
use std::collections::BTreeSet;

const MAX_GRAPH_BYTES: usize = 4 * 1024 * 1024;

impl WorkflowPreset {
    pub fn validate(&self) -> Result<()> {
        if self.enabled {
            self.validated_layout()?;
        } else {
            self.bounded()?;
        }
        Ok(())
    }

    pub fn issues(&self) -> Vec<String> {
        self.validated_layout().err().into_iter().collect()
    }

    fn bounded(&self) -> Result<()> {
        if self.model_id.trim().is_empty()
            || self.model_id.len() > 256
            || self.model_id.chars().any(char::is_control)
            || self.model_id.starts_with(['/', '\\', '.'])
            || self.model_id.contains("://")
            || self.model_id.contains('\\')
            || self
                .model_id
                .split('/')
                .any(|s| s == "." || s == ".." || !params::safe_text(s, 256))
            || !params::id(&self.variant_id)
            || !params::safe_text(&self.variant_id, 64)
            || !params::safe_text(&self.label, 160)
            || self.version == 0
            || !self.capability.picture()
        {
            return Err("请检查工作流名称、标识、版本及关联模型".into());
        }
        if self.parameters.len() > 64
            || self.slots.len() > 24
            || self.formats.len() > 256
            || self.durations.len() > 600
            || self.slots.iter().any(|s| {
                s.target.len() > 256
                    || s.optional_inputs.len() > 64
                    || s.optional_inputs.iter().any(|p| p.len() > 256)
            })
            || serde_json::to_vec(self)
                .map_err(|_| "工作流配置无效")?
                .len()
                > MAX_GRAPH_BYTES
        {
            return Err("工作流或参数表过大，请仅保留必要内容".into());
        }
        if let Some(w) = &self.workflow {
            w.check_graph()?;
        }
        if let Some(ref a) = self.analysis
            && (a.nodes > 2500
                || a.links > 50_000
                || a.groups > 2500
                || a.sources.len() > 128
                || a.required_classes.len() > 2500
                || a.weight_hints.len() > 2500
                || a.hints.len() > 256
                || a.warnings.len() > 256
                || a.hints.iter().chain(&a.warnings).any(|s| s.len() > 1024))
        {
            return Err("画布诊断信息太大".into());
        }
        Ok(())
    }

    pub(super) fn validated_layout(&self) -> Result<Layout> {
        self.bounded()?;
        if self.workflow.is_none() {
            return Err("画布仅供分析，需先配对或导入 API 格式工作流".into());
        }
        let mut keys = BTreeSet::new();
        for param in &self.parameters {
            param.check_definition()?;
            if !keys.insert(&param.key) {
                return Err("工作流参数名不能重复".into());
            }
        }
        self.check_format_definitions()?;
        self.check_timing()?;
        Layout::new(self)
    }

    fn check_format_definitions(&self) -> Result<()> {
        if let Some(d) = self.dimensions {
            d.checked()?;
            if !self.formats.is_empty() {
                return Err("请在固定尺寸和可切换规格表之间选择一项".into());
            }
        }
        let mut keys = BTreeSet::new();
        for row in &self.formats {
            row.dimensions().checked()?;
            if !params::safe_text(&row.ratio, 32)
                || !params::safe_text(&row.resolution, 64)
                || row
                    .megapixels
                    .is_some_and(|mp| !mp.is_finite() || mp <= 0.0 || mp > 36.0)
                || row
                    .ratio_label
                    .as_ref()
                    .is_some_and(|s| !params::safe_text(s, 128))
                || !keys.insert((&row.ratio, &row.resolution))
            {
                return Err("画幅规格重复或无效".into());
            }
        }
        let ratio = self
            .parameter("aspect_ratio")
            .and_then(|p| p.default.as_str());
        let resolution = self
            .parameter("resolution")
            .and_then(|p| p.default.as_str());
        self.choose_format(None, ratio, resolution)?;
        Ok(())
    }

    fn check_timing(&self) -> Result<()> {
        if !self.capability.video() {
            if self.fps.is_some()
                || self.frames.is_some()
                || self.timing != Timing::Fixed
                || !self.durations.is_empty()
                || !matches!(
                    self.audio,
                    AudioControl::Unknown | AudioControl::Unsupported
                )
            {
                return Err("只有视频工作流可以配置帧率、时长或音频".into());
            }
            return Ok(());
        }
        if self.fps.is_some_and(|f| !(1..=240).contains(&f))
            || self.frames.is_some_and(|f| !(1..=144_000).contains(&f))
            || self.durations.iter().any(|s| !(1..=600).contains(s))
            || self.durations.iter().collect::<BTreeSet<_>>().len() != self.durations.len()
        {
            return Err("工作流帧率、帧数或时长列表无效".into());
        }
        if self
            .parameter("seconds")
            .is_some_and(|param| !self.durations.iter().any(|s| param.default == json!(s)))
        {
            return Err("默认时长必须位于工作流的时长列表".into());
        }
        match self.timing {
            Timing::Fixed => {
                if self.durations.len() > 1 || self.frames.is_some() && self.fps.is_none() {
                    return Err("固定时长工作流只能声明一个时长，指定帧数时请填写帧率".into());
                }
                if let (Some(frames), Some(fps)) = (self.frames, self.fps)
                    && (frames > 600 * fps + 16
                        || self.durations.first().is_some_and(|s| {
                            let direct = *s * fps;
                            direct != frames
                                && plan::h3_frames(*s, fps) != frames
                                && (frames + fps / 2) / fps != *s
                        }))
                {
                    return Err("声明时长与固定帧数、帧率不匹配".into());
                }
            }
            Timing::Seconds | Timing::H3 => {
                if self.durations.is_empty() || self.frames.is_some() {
                    return Err("可变时长需声明可选秒数，且不能再固定总帧数".into());
                }
                if self.timing == Timing::H3 && self.fps != Some(24) {
                    return Err("H3 帧数换算要求 24 帧/秒".into());
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn validate_catalogue(p: &Profile) -> Result<()> {
    if p.driver != Driver::Comfyui {
        return Err("只有 ComfyUI 服务可配置模型工作流".into());
    }
    if p.workflows.len() > 256 {
        return Err("每个连接最多保存 256 个工作流版本".into());
    }
    let mut ids = BTreeSet::new();
    let mut defaults = BTreeSet::new();
    for wf in &p.workflows {
        wf.validate()?;
        let caps = if p.models.is_empty() {
            (p.model.trim() == wf.model_id).then_some(&p.capabilities)
        } else {
            p.models
                .iter()
                .find(|m| m.id == wf.model_id)
                .map(|m| &m.capabilities)
        }
        .ok_or("工作流关联的模型不存在")?;
        if wf.enabled
            && (!caps.contains(&wf.capability) || !p.capabilities.contains(&wf.capability))
        {
            return Err("请先在对应模型中启用工作流声明的生成方式".into());
        }
        if !ids.insert((&wf.model_id, &wf.variant_id, wf.version)) {
            return Err("同一模型的工作流标识和版本不能重复".into());
        }
        if wf.ready() && wf.default && !defaults.insert((&wf.model_id, wf.capability)) {
            return Err("每个模型的同一生成方式只能选择一个默认工作流".into());
        }
    }
    if p.empty_connection() {
        return Ok(());
    }
    if p.workflows.is_empty() {
        return p
            .workflow
            .as_ref()
            .ok_or("请导入 ComfyUI API 格式工作流")?
            .validate(p);
    }
    if let Some(w) = &p.workflow {
        w.check_graph()?;
        let caps = p
            .models
            .iter()
            .filter(|m| !p.workflows.iter().any(|wf| wf.model_id == m.id))
            .flat_map(|m| m.capabilities.iter().copied())
            .collect::<BTreeSet<_>>();
        for cap in caps {
            w.prepare(cap, usize::from(cap.reference()), false)?;
        }
    }
    Ok(())
}

impl Profile {
    /// A connection can be configured and probed before its first model.
    /// This state must never manufacture a usable generation capability.
    pub(crate) fn empty_connection(&self) -> bool {
        self.driver == Driver::Comfyui
            && self.model.trim().is_empty()
            && self.models.is_empty()
            && self.workflows.is_empty()
            && self.workflow.is_none()
    }
    pub(crate) fn has_route(&self, id: &str, cap: Capability) -> bool {
        if let Some((m, tela)) = self.tela_model(id) {
            return tela.advertised(self, m, cap);
        }
        if self.workflows.is_empty() {
            return !self.empty_connection();
        }
        if !self.workflows.iter().any(|f| f.model_id == id) {
            return self.workflow.is_some();
        }
        self.current_routes(id, cap)
            .any(|route| self.viable_inputs(route))
    }
}
