//! The producer supplies a trusted, localized stage and an optional measurement
//! for that stage. Never extrapolate progress from elapsed time or queue length.
use super::{Receipt, sanitize_text};
use paida_core::jobs::Jobs;
use paida_ui::{paint::c, tabs::measure, tokens as tone};
use rune::{El, el};

pub(in crate::studio) struct LiveProgress {
    stage: String,
    percent: Option<u8>,
    lane: Option<(usize, usize)>,
}

impl LiveProgress {
    pub(in crate::studio) fn new(stage: &str, percent: Option<u8>) -> Self {
        let stage = sanitize_text(stage);
        Self {
            stage: if stage.is_empty() {
                "正在生成".into()
            } else {
                stage
            },
            // Old adapters reported 0 merely to acknowledge the request.
            percent: percent.filter(|p| (1..=100).contains(p)),
            lane: None,
        }
    }

    pub(in crate::studio) fn from_receipt(r: &Receipt) -> Self {
        if r.status == "stopping" {
            return Self::new("正在停止接收", None);
        }
        let stage = if !r.message.is_empty() {
            r.message.as_str()
        } else if r.kind.is_none() && r.service_id.is_none() {
            "正在导入"
        } else {
            "正在生成"
        };
        Self::new(stage, r.percent)
    }

    /// Receipts are newest first. Use the canvas order for both surfaces
    /// so a task's stop button has the same lane even when siblings tie.
    pub(super) fn for_task(jobs: &Jobs, r: &Receipt) -> Self {
        let mut live = Self::from_receipt(r);
        if let Some(node) = r.node_id {
            let ids = jobs.generating_all(node);
            if ids.len() > 1
                && let Some(index) = ids.iter().position(|&id| id == r.task_id)
            {
                live.lane = Some((index + 1, ids.len()));
            }
        }
        live
    }

    /// Follow the same live task as the stop button. Never borrow a percentage
    /// from a sibling take if this one is queued or still loading a model.
    pub(in crate::studio) fn for_node(jobs: &Jobs, node: u64) -> Self {
        if let Some(task) = jobs.active_generating(node)
            && let Some(r) = jobs.receipt(task)
        {
            return Self::for_task(jobs, r);
        }
        if let Some(r) = jobs
            .receipts()
            .find(|r| r.node_id == Some(node) && matches!(r.status, "running" | "stopping"))
        {
            if r.status == "running"
                && r.message.is_empty()
                && jobs
                    .picture_task()
                    .is_some_and(|(_, source)| node == source)
            {
                return Self::new("正在制作", None);
            }
            return Self::for_task(jobs, r);
        }
        Self::new("正在处理", None)
    }

    pub(in crate::studio) fn text(&self) -> String {
        let stage = match self.percent {
            Some(p) => format!("{} · {p}%", self.stage),
            None => self.stage.clone(),
        };
        match self.lane {
            Some((i, n)) => format!("第 {i}/{n} 路 · {stage}"),
            None => stage,
        }
    }

    /// Narrow cards always keep the percentage or the current indeterminate
    /// phase legible. The complete wording stays available on the AX label.
    pub(in crate::studio) fn fitted(&self, available: f32) -> String {
        let full = self.text();
        if measure(&full) <= available {
            return full;
        }
        let stage = self.stage.split_whitespace().next().unwrap_or_default();
        if let Some(p) = self.percent {
            let compact = match self.lane {
                Some((i, n)) => format!("{i}/{n} 路 {p}%"),
                None => format!("{stage} {p}%"),
            };
            if measure(&compact) <= available {
                return compact;
            }
            return format!("{p}%");
        }
        if let Some((i, n)) = self.lane {
            let compact = format!("{i}/{n} 路 {stage}");
            if measure(&compact) <= available {
                return compact;
            }
            return format!("{i}/{n} 路");
        }
        if measure(&self.stage) <= available {
            return self.stage.clone();
        }
        stage.to_owned()
    }

    pub(in crate::studio) fn measured(&self) -> bool {
        self.percent.is_some()
    }

    pub(in crate::studio) fn meter(&self, key: String, width: f32) -> Option<El> {
        let p = self.percent?;
        let height = tone::space::HAIR * 2.;
        Some(
            el().key(key)
                .size(width, height)
                .radius(height)
                .fill(c(tone::ACCENT_SOFT))
                .child(
                    el().size(width * f32::from(p) / 100., height)
                        .radius(height)
                        .fill(c(tone::BLUE)),
                ),
        )
    }
}
