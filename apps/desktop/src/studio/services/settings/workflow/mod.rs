//! A workflow belongs to a single model. Only this local settings dialog can
//! import a graph, publish a revision or read the remote node catalogue.
mod bindings;
mod capabilities;
mod constants;
mod controls;
mod diagnostics;
mod draft;
mod operations;
mod overview;
mod package;
mod parameters;
mod storage;
#[cfg(test)]
mod tests;

use super::super::{Form, Studio};
use super::state::ModelModalState;
use draft::Draft;
use paida_generation::{Capability, Driver, ModelEntry, Profile, ProviderKind};
use rune::{El, Tx};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) use controls::{TABS_H, tabs};
pub(super) use overview::{basic_summary, provider_summary};
pub(super) use package::Package;
pub(super) use package::open as open_package;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Basic,
    Workflow,
    Parameters,
    Bindings,
    Dependencies,
}

pub(in crate::studio::services) struct Editor {
    session: u64,
    service_id: String,
    tab: Tab,
    drafts: Vec<Draft>,
    index: usize,
    purpose: Capability,
    confirm_remove: bool,
    original_id: Option<String>,
    legacy_route: bool,
    replace_legacy: bool,
}

fn next_key() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(super) fn purpose_name(cap: Capability) -> &'static str {
    match cap {
        Capability::FirstLastFrame => "首尾帧",
        Capability::ImageToVideo => "首帧引导",
        _ => cap.label(),
    }
}

fn name_for(cap: Capability, name: &str) -> String {
    let role = purpose_name(cap);
    let name = cap.display_workflow_label(name.trim());
    if name.is_empty() || name == role {
        role.to_owned()
    } else if name.starts_with(&format!("{role} · ")) {
        name.to_owned()
    } else {
        format!("{role} · {name}")
    }
}

fn title_for(cap: Capability, name: &str, version: u32) -> String {
    format!("{} · v{version}", name_for(cap, name))
}

fn variant_title(draft: &Draft) -> String {
    title_for(
        draft.preset.capability,
        draft.fields.get("label"),
        draft.preset.version,
    )
}

impl Editor {
    pub(super) fn new(profile: &Profile, model: Option<&ModelEntry>) -> Option<Self> {
        if profile.driver != Driver::Comfyui || profile.effective_kind() != ProviderKind::Media {
            return None;
        }
        let mut drafts: Vec<Draft> = Vec::new();
        if let Some(m) = model {
            for wf in profile.workflows.iter().filter(|wf| wf.model_id == m.id) {
                if let Some(prev) = drafts
                    .iter_mut()
                    .find(|d| d.preset.variant_id == wf.variant_id)
                {
                    if prev.preset.version < wf.version {
                        *prev = Draft::from(wf.clone(), true);
                    }
                } else {
                    drafts.push(Draft::from(wf.clone(), true));
                }
            }
        }
        for d in &mut drafts {
            d.published = profile.workflows.iter().any(|p| {
                p.model_id == d.preset.model_id && p.variant_id == d.preset.variant_id && p.ready()
            });
        }
        let index = drafts.iter().position(|d| d.preset.default).unwrap_or(0);
        let purpose = drafts
            .get(index)
            .map(|d| d.preset.capability)
            .or_else(|| {
                model
                    .map(|m| &m.capabilities)
                    .unwrap_or(&profile.capabilities)
                    .iter()
                    .copied()
                    .find(|c| c.picture())
            })
            .unwrap_or(Capability::Image);
        Some(Self {
            session: next_key(),
            service_id: profile.id.clone(),
            tab: Tab::Basic,
            original_id: model.filter(|_| !drafts.is_empty()).map(|m| m.id.clone()),
            legacy_route: (model.is_some() || profile.models.is_empty())
                && drafts.is_empty()
                && profile.workflow.is_some(),
            replace_legacy: false,
            drafts,
            index,
            purpose,
            confirm_remove: false,
        })
    }

    pub(super) fn show_basic(&self) -> bool {
        self.tab == Tab::Basic
    }

    pub(super) fn has_variants(&self) -> bool {
        !self.drafts.is_empty()
    }

    pub(super) fn only_drafts(&self) -> bool {
        self.has_variants()
            && self
                .drafts
                .iter()
                .all(|d| !d.preset.ready() && !d.published)
    }

    pub(super) fn has_persisted(&self) -> bool {
        self.original_id.is_some()
    }

    pub(super) fn scroll_key(&self) -> &'static str {
        match self.tab {
            Tab::Basic => "cfg-model-dialog-scroll",
            Tab::Workflow => "cfg-flow-workflow-scroll",
            Tab::Parameters => "cfg-flow-parameters-scroll",
            Tab::Bindings => "cfg-flow-bindings-scroll",
            Tab::Dependencies => "cfg-flow-dependencies-scroll",
        }
    }

    fn active(&self) -> Option<&Draft> {
        self.drafts.get(self.index)
    }

    fn active_mut(&mut self) -> Option<&mut Draft> {
        let draft = self.drafts.get_mut(self.index)?;
        draft.preview.take();
        Some(draft)
    }

    fn select(&mut self, i: usize) {
        self.index = i.min(self.drafts.len().saturating_sub(1));
        self.confirm_remove = false;
        if let Some(current) = self.active() {
            self.purpose = current.preset.capability;
        }
    }
}

fn form_mut(s: &mut Studio) -> Option<&mut Form> {
    if s.session.services.managed || s.session.services.issue.is_some() {
        return None;
    }
    s.gen_ui
        .editor
        .as_mut()
        .filter(|e| e.profile.driver == Driver::Comfyui)
}

fn modal_mut(s: &mut Studio) -> Option<&mut ModelModalState> {
    form_mut(s)?.model_modal.as_mut()
}

impl Studio {
    /// One entry point shared by the canvas and the dedicated generator.
    pub(in crate::studio) fn open_media_model_settings(
        &mut self,
        service_id: Option<String>,
        model_id: Option<String>,
    ) {
        if self.gen_ui.saving.is_some()
            || self.gen_ui.editor.as_ref().is_some_and(|e| {
                e.model_modal.is_some() || e.catalog_modal.is_some() || e.is_dirty()
            })
        {
            return;
        }
        self.configure_kind(ProviderKind::Media);
        if let Some(id) = service_id {
            if !self
                .session
                .services
                .profiles()
                .iter()
                .any(|p| p.id == id && p.effective_kind() == ProviderKind::Media)
            {
                return;
            }
            self.edit_service(id);
        }
        if let Some(edit) = &mut self.gen_ui.editor
            && let Some(id) = model_id
            && let Some(index) = edit.profile.models.iter().position(|m| m.id == id)
        {
            edit.open_model_modal_edit(index);
        }
    }
}

impl ModelModalState {
    pub(in crate::studio::services) fn poll_workflow(&mut self, tx: &mut Tx) -> bool {
        let Some(flow) = &mut self.flow else {
            return false;
        };
        flow.drafts
            .iter_mut()
            .fold(false, |changed, d| d.check.poll(tx) || changed)
    }
}

pub(super) fn page(form: &Form, editor: &Editor, w: f32, managed: bool) -> El {
    match editor.tab {
        Tab::Basic => unreachable!(),
        Tab::Workflow => overview::render(form, editor, w, managed),
        _ => {
            let Some(draft) = editor.active() else {
                return overview::empty(form, editor, w, managed);
            };
            let body = match editor.tab {
                Tab::Dependencies => diagnostics::render(draft, w, managed),
                _ if draft.preset.workflow.is_none() => overview::unpaired(draft, w, managed),
                Tab::Parameters => parameters::render(draft, w, managed),
                Tab::Bindings => bindings::render(draft, w, managed),
                _ => unreachable!(),
            };
            controls::column(w)
                .child(controls::context(editor, w))
                .child(body)
        }
    }
}
