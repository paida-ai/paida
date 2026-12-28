//! Standalone task receipts never grant access to a previous local file.
//! After a restart, reuse keeps the intended input roles and the user must
//! replace them or explicitly clear them before a new request can be sent.
use super::*;
use paida_core::render::{self, WorkflowTrace};
use std::borrow::Cow;

const ROLES: [(RefKind, &str, &str, usize); 3] = [
    (RefKind::Image, "Picture", "图片", 16),
    (RefKind::Video, "Video", "视频", 3),
    (RefKind::Audio, "Audio", "音频", 3),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct MissingInputs {
    pub capability: Capability,
    // Counts only. These are never interpreted as permission to upload.
    counts: [usize; 3],
}

fn placeholder(name: &str, number: usize) -> String {
    format!("〔待选{name} {number}〕")
}

/// A result can outlive its input files or be sent to another project.
/// Neither provider ordinals nor standalone IDs are canvas node IDs.
fn without_bindings(source: &str, pending: bool) -> String {
    let mut text = source.to_owned();
    if pending && text.contains("〔待选") {
        for (_, _, name, limit) in ROLES {
            for n in 1..=limit {
                text = text.replace(&placeholder(name, n), "");
            }
        }
    }
    let mut marks: Vec<_> = render::image_mentions(&text)
        .chain(render::video_mentions(&text))
        .chain(render::audio_mentions(&text))
        .map(|(range, _)| range)
        .collect();
    marks.sort_by_key(|r| r.start);
    for range in marks.into_iter().rev() {
        text.replace_range(range, "");
    }
    text.trim().to_owned()
}

impl HistoryEntry {
    pub(super) fn has_standalone_inputs(&self) -> bool {
        use Capability::*;
        matches!(
            self.params.capability,
            Edit | ImageToVideo | FirstLastFrame | ReferenceToVideo
        )
    }

    pub(super) fn canvas_prompt(&self) -> String {
        if !self.has_standalone_inputs() {
            return self.prompt.clone();
        }
        // Live shots retain the user's original text. A reopened journal
        // stores only the ordered prompt, without access to previous files.
        let recovered;
        let shot = match &self.shot {
            Some(shot) => shot,
            None => {
                recovered = Shot::from_journal(self.params.capability, &self.prompt, None);
                &recovered
            }
        };
        without_bindings(&shot.local_prompt, shot.missing.is_some())
    }

    pub(super) fn prompt_label(&self) -> Cow<'_, str> {
        match &self.shot {
            Some(shot) => shot.prompt_label(&self.prompt),
            None => Cow::Borrowed(&self.prompt),
        }
    }
}

impl Shot {
    /// Show the same role and ordering as the editor without altering the
    /// wire prompt saved for recovery, or the IDs necessary for a retake.
    pub(super) fn prompt_label<'a>(&'a self, wire: &'a str) -> Cow<'a, str> {
        if self.missing.is_some() {
            return Cow::Borrowed(self.local_prompt.trim());
        }
        if self.refs.is_empty() || !self.local_prompt.contains('@') {
            return Cow::Borrowed(wire);
        }
        let mut text = self.local_prompt.trim().to_owned();
        for (kind, _, name, _) in ROLES {
            for (i, item) in self.refs.iter().filter(|r| r.kind == kind).enumerate() {
                text = text.replace(&kind.mention(item.id), &format!("〔{name} {}〕", i + 1));
            }
        }
        Cow::Owned(text)
    }

    pub(super) fn journal_trace(&self, plan: WorkflowPlan, params: &GenParams) -> WorkflowTrace {
        // RefItem IDs belong to this standalone shot. No paths, labels, raw
        // bytes, or preview locations are retained or resolved on restart.
        let source_fingerprints = self
            .refs
            .iter()
            .chain(self.last_frame.iter())
            .filter(|r| r.kind == RefKind::Image)
            .map(|r| (r.id, paida_generation::sha256_hex(&r.bytes)))
            .collect();
        WorkflowTrace {
            requested: Some(self.requested(params)),
            source_fingerprints,
            video_reference_ids: self.ids(RefKind::Video),
            audio_reference_ids: self.ids(RefKind::Audio),
            plan,
        }
    }

    pub(super) fn from_journal(
        capability: Capability,
        prompt: &str,
        trace: Option<&WorkflowTrace>,
    ) -> Self {
        use Capability::*;
        let mut shot = Self {
            local_prompt: prompt.to_owned(),
            model_managed: trace.is_some(),
            seed: trace.and_then(|t| t.requested.as_ref()?.seed),
            ..Self::default()
        };
        let mut counts = match capability {
            FirstLastFrame | ImageToVideo => {
                shot.video_mode = VideoMode::FirstLastFrame;
                [if capability == FirstLastFrame { 2 } else { 1 }, 0, 0]
            }
            ReferenceToVideo | Edit => trace.map_or([0; 3], |t| {
                [
                    t.source_fingerprints.len(),
                    t.video_reference_ids.len(),
                    t.audio_reference_ids.len(),
                ]
            }),
            _ => return shot,
        };
        if capability == Edit {
            counts[0] = counts[0].max(1);
        }
        // Older journals contain only the provider-facing prompt. An ordinal
        // is a lower bound on the original role count, never a local file ID.
        if matches!(capability, ReferenceToVideo | Edit) {
            for (i, (_, wire, name, limit)) in ROLES.into_iter().enumerate() {
                for n in 1..=limit {
                    let token = format!("<{wire} {n}>");
                    if shot.local_prompt.contains(&token) {
                        counts[i] = counts[i].max(n);
                        shot.local_prompt =
                            shot.local_prompt.replace(&token, &placeholder(name, n));
                    }
                }
            }
        }
        shot.missing = Some(MissingInputs { capability, counts });
        shot
    }
}

impl CreationState {
    pub(super) fn replaces_placeholder(&self, kind: RefKind) -> bool {
        self.missing.is_some()
            && ROLES.into_iter().any(|(role, _, name, _)| {
                role == kind
                    && self
                        .prompt
                        .text
                        .contains(&placeholder(name, self.reference_count(kind) + 1))
            })
    }

    pub(super) fn recovery_hint(&self) -> Option<String> {
        let missing = self.missing?;
        let mut needs = Vec::new();
        if matches!(
            missing.capability,
            Capability::FirstLastFrame | Capability::ImageToVideo
        ) {
            if self.refs.is_empty() {
                needs.push("首帧".to_owned());
            }
            if missing.capability == Capability::FirstLastFrame && self.last_frame.is_none() {
                needs.push("尾帧".to_owned());
            }
        } else {
            for (i, (kind, _, label, _)) in ROLES.into_iter().enumerate() {
                let n = missing.counts[i].saturating_sub(self.reference_count(kind));
                if n > 0 {
                    needs.push(format!("{label} {n}"));
                }
            }
            if needs.is_empty() && self.refs.is_empty() {
                // No ordinal and no stored counts in an old reference shot.
                needs.push("参考素材".into());
            }
        }
        (!needs.is_empty()).then(|| format!("请补选{}，或展开清空素材", needs.join("、")))
    }

    pub(super) fn rebind_recovered_inputs(&mut self) {
        if self.missing.is_none() {
            return;
        }
        self.handoff_note = self.recovery_hint();
        if self.handoff_note.is_some() {
            return;
        }
        // Restore the old ordinals against independently ordered lists only
        // after explicit selection. Subsequent reordering uses normal chips.
        let mut text = self.prompt.text.clone();
        for (kind, _, name, _) in ROLES {
            for (i, item) in self.refs.iter().filter(|r| r.kind == kind).enumerate() {
                text = text.replace(&placeholder(name, i + 1), &kind.mention(item.id));
            }
        }
        if self.prompt.text != text {
            self.prompt = crate::studio::panel::media_editor(&text);
        }
        self.missing = None;
    }

    pub(super) fn clear_recovered_inputs(&mut self) {
        if self.missing.take().is_none() {
            return;
        }
        let text = without_bindings(&self.prompt.text, true);
        self.prompt = crate::studio::panel::media_editor(&text);
        self.handoff_note = None;
    }
}
