//! A model may impose a narrower output contract than its workflow. Keep
//! the signed preset intact, and intersect only the creator-facing view.
use super::*;
use crate::{ModelEntry, Profile};
use std::collections::BTreeSet;

impl ModelEntry {
    pub(super) fn check_workflow_output(
        &self,
        cap: Capability,
        seconds: Option<u32>,
        format: Option<&WorkflowFormat>,
    ) -> Result<()> {
        if cap.video() {
            return self.validate_video_combo(
                seconds,
                format.map(|f| f.resolution.as_str()),
                format.map(|f| f.ratio.as_str()),
            );
        }
        if let Some(f) = format {
            if !self.resolutions.is_empty() && !self.resolutions.contains(&f.resolution) {
                return Err(format!("所选模型不支持 {} 分辨率", f.resolution));
            }
            if !self.aspect_ratios.is_empty() && !self.aspect_ratios.contains(&f.ratio) {
                return Err(format!("所选模型不支持 {} 画幅", f.ratio));
            }
        }
        Ok(())
    }
}

impl CreationSpec {
    pub(super) fn apply_model_limits(&mut self, model: &ModelEntry) -> Result<()> {
        let cap = self.capability;
        let seconds = self.seconds_default();
        // Validate before pruning. Otherwise dropping the first row would
        // silently turn the next legal row into a new implicit default.
        model
            .check_workflow_output(cap, seconds, self.choose_format(None, None))
            .map_err(|e| format!("工作流默认值与模型规格冲突。{e}。请调整镜头参数中的默认值。"))?;
        if cap.video()
            && !model.video_profiles.is_empty()
            && !self.formats.is_empty()
            && !self.durations.is_empty()
        {
            self.intersect_profiles(model)?;
        } else {
            self.durations
                .retain(|&s| model.check_workflow_output(cap, Some(s), None).is_ok());
            self.formats
                .retain(|f| model.check_workflow_output(cap, seconds, Some(f)).is_ok());
        }
        // The CLI also sees explicitly declared parameter choices. Retain the
        // exact same vocabulary there as on the standard shot controls.
        for p in &mut self.parameters {
            p.choices.retain(|v| match p.key.as_str() {
                "seconds" => self
                    .durations
                    .iter()
                    .any(|n| v.as_u64() == Some(u64::from(*n))),
                "resolution" => self
                    .formats
                    .iter()
                    .any(|f| v.as_str() == Some(f.resolution.as_str())),
                "aspect_ratio" => self
                    .formats
                    .iter()
                    .any(|f| v.as_str() == Some(f.ratio.as_str())),
                _ => true,
            });
        }
        Ok(())
    }

    fn intersect_profiles(&mut self, model: &ModelEntry) -> Result<()> {
        // One row is an indivisible ratio + resolution pair. The standard
        // duration control is independent, so do not advertise a Cartesian
        // product when different rows actually require different durations.
        let durations = self.durations.iter().copied().collect::<BTreeSet<_>>();
        let mut complete = BTreeSet::new();
        let mut rows = Vec::new();
        for f in &self.formats {
            let supported = model
                .video_profiles
                .iter()
                .filter_map(|p| {
                    let ratios = if p.aspect_ratios.is_empty() {
                        &model.aspect_ratios
                    } else {
                        &p.aspect_ratios
                    };
                    (p.resolution == f.resolution
                        && durations.contains(&p.seconds)
                        && (ratios.is_empty() || ratios.contains(&f.ratio)))
                    .then_some(p.seconds)
                })
                .collect::<BTreeSet<_>>();
            if !supported.is_empty() {
                complete.extend(supported.iter().copied());
                rows.push((f, supported));
            }
        }
        for (f, allowed) in &rows {
            if let Some(s) = complete.difference(allowed).next() {
                return Err(format!(
                    "模型不支持 {s} 秒、{}、{} 的组合。请在镜头参数中缩小时长或画幅规格范围。",
                    f.ratio, f.resolution
                ));
            }
        }
        self.durations.retain(|s| complete.contains(s));
        self.formats = rows.into_iter().map(|(f, _)| f.clone()).collect();
        Ok(())
    }
}

impl Profile {
    pub(super) fn advertisable(&self, wf: &WorkflowPreset) -> bool {
        let Some(model) = self.models.iter().find(|m| m.id == wf.model_id) else {
            return true;
        };
        // Most catalogues are the union of the authored workflow rows. In
        // the common case no projection or graph inspection is needed here.
        if model.video_profiles.is_empty()
            && (model.durations.is_empty()
                || !wf.durations.is_empty()
                    && wf.durations.iter().all(|s| model.durations.contains(s)))
            && wf.formats.iter().all(|f| {
                (model.resolutions.is_empty() || model.resolutions.contains(&f.resolution))
                    && (model.aspect_ratios.is_empty() || model.aspect_ratios.contains(&f.ratio))
            })
        {
            return true;
        }
        self.preview_workflow(wf).is_ok()
    }

    /// Check newly staged releases only. Older revisions stay available to
    /// their pinned jobs, regardless of the editor's current default.
    pub fn check_workflow_options(&self, id: &str) -> Result<()> {
        for wf in self
            .workflows
            .iter()
            .filter(|wf| wf.model_id == id && self.is_current_route(wf))
        {
            self.preview_workflow(wf)
                .map_err(|e| format!("{} · {e}", wf.display_label()))?;
        }
        Ok(())
    }
}
