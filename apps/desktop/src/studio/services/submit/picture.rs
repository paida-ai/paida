//! Resolve the masked operation at preview time and verify it again before
//! authorization. The worker receives the same explicit model, seed and input
//! fingerprint. No authorization is created by opening or switching a model.
use super::{Capability, Driver, Id, Profile, Review, Studio, explicit_model_id, shot_ui};
use crate::studio::lab::PictureApproval;
use paida_core::{Session, render::Estimate};

const STALE: &str = "模型、服务或原图已变更，请重新预检";

impl Studio {
    pub(super) fn picture_model(&self, id: Id, op: Capability) -> (Option<String>, Option<String>) {
        // A picture may have been created with a different capability.
        // Preserve its selection if that exact model can also edit it.
        let choice = self
            .draft
            .prefs_for(id)
            .map(|p| (p.service_id.as_deref(), p.model_id.as_deref()))
            .or_else(|| {
                self.board
                    .get(id)?
                    .shot
                    .as_deref()
                    .map(|p| (p.service_id.as_deref(), p.model_id.as_deref()))
            });
        let Some((Some(service), model)) = choice else {
            return (None, None);
        };
        let Ok(profile) = self.session.services.resolve(op, Some(service)) else {
            return (None, None);
        };
        let model = model.filter(|id| profile.select_model(op, Some(id)).is_ok());
        (Some(service.to_owned()), model.map(str::to_owned))
    }
}

impl Review {
    pub(super) fn plan_picture(
        &self,
        session: &Session,
        profile: &Profile,
        model_id: &str,
        op: Capability,
    ) -> Result<(Estimate, Option<u32>), String> {
        let service = Some(profile.id.as_str());
        let model = explicit_model_id(profile, model_id);
        let seed = if profile.has_model_routes(model_id) {
            // The same model can have several routes. Only the matched
            // graph knows if a seed is absent, locked, or can be randomized.
            let preview = session.picture_plan_with_model(
                self.id,
                op,
                &self.prompt.text,
                service,
                model.as_deref(),
            )?;
            let workflow = preview.workflow.as_ref().ok_or(STALE)?;
            if workflow.seed_fixed {
                // The planner already resolved a locked value (including
                // None for a graph with no writable seed). Reuse that image
                // digest instead of reading the full source a second time.
                let resolved = workflow.seed;
                if preview.model != model || preview.input_fingerprint.is_empty() {
                    return Err(STALE.into());
                }
                return Ok((preview, resolved));
            }
            Some(self.frozen_seed)
        } else {
            (profile.driver != Driver::Openai).then_some(self.frozen_seed)
        };
        let approved = session.picture_plan_with_seed(
            self.id,
            op,
            &self.prompt.text,
            service,
            model.as_deref(),
            seed,
        )?;
        if approved.model != model || approved.input_fingerprint.is_empty() {
            return Err(STALE.into());
        }
        Ok((approved, seed))
    }

    pub(in crate::studio::services) fn approve_picture(
        &self,
        session: &Session,
        provider: &Profile,
        op: Capability,
    ) -> Result<PictureApproval<'_>, String> {
        if let Some(error) = &self.model_error {
            return Err(error.clone());
        }
        if self.revision != session.revision
            || self.operation != Some(op)
            || self.selected.as_deref() != Some(provider.id.as_str())
            || self.uploads.as_slice() != [self.id]
        {
            return Err(STALE.into());
        }
        let model_id = self.model.as_deref().ok_or("请显式选择模型")?;
        let model = explicit_model_id(provider, model_id);
        let cached = self.cached_quote(&session.services).ok_or(STALE)?;
        let accepted = cached.approved.as_ref().ok_or_else(|| {
            cached
                .plan_error
                .clone()
                .unwrap_or_else(|| STALE.to_owned())
        })?;
        if cached.provider_digest.as_ref() != Some(&shot_ui::profile_digest(provider)?) {
            return Err(STALE.into());
        }
        let edit = self
            .picture
            .as_ref()
            .filter(|p| p.describes(self.id, op, &self.prompt.text))
            .ok_or("请返回图片编辑器，重新确认提示词和选区")?;
        let current = session.picture_plan_with_seed(
            self.id,
            op,
            &self.prompt.text,
            Some(&provider.id),
            model.as_deref(),
            cached.seed,
        )?;
        if current != *accepted || current.input_fingerprint.is_empty() || current.model != model {
            return Err(STALE.into());
        }
        Ok(PictureApproval {
            picture: edit,
            service_id: provider.id.clone(),
            model,
            input_fingerprint: current.input_fingerprint,
            revision: self.revision,
            seed: cached.seed,
        })
    }
}
