//! Reopen an exact saved edit against its own source, never against whichever
//! version happens to be the main take. Reuse is separate from cutting a copy.
use super::*;
use paida_core::video::RecutRecord;

pub(super) struct Reuse {
    pub version: usize,
    pub record: Box<RecutRecord>,
}

impl Editor {
    pub(super) fn previous(&self, s: &Studio) -> Option<(Target, usize)> {
        if !self.original.is_local_recut() || self.reuse.is_some() {
            return None;
        }
        let record = self.original.recut.as_ref()?;
        if !record.full_length() || record.source_take_id == self.target.take {
            return None;
        }
        let node = s.board.get(self.target.node)?;
        let index = node
            .roll
            .iter()
            .position(|c| c.id == record.source_take_id)?;
        let target = Target {
            node: self.target.node,
            take: record.source_take_id,
        };
        Some((target, index + 1))
    }
}

impl Studio {
    pub(super) fn reuse_recut(&mut self) {
        let Some(ed) = self
            .recut
            .as_ref()
            .filter(|e| e.editable() && e.valid(self))
        else {
            return;
        };
        if ed.timeline.as_ref().is_none_or(Timeline::edited) {
            return;
        }
        let Some((target, _)) = ed.previous(self) else {
            return;
        };
        let Some(node) = self.board.get(target.node) else {
            return;
        };
        let Some(index) = node.roll.iter().position(|c| c.id == ed.target.take) else {
            return;
        };
        let Some(record) = ed.original.recut.clone() else {
            return;
        };
        self.close_recut(true);
        self.open_recut(target);
        if let Some(ed) = &mut self.recut {
            ed.reuse = Some(Reuse {
                version: index + 1,
                record,
            });
        }
    }

    pub(super) fn recut_ready(&mut self, source: RecutSource) {
        let mut line = Timeline::new(source);
        let mut warning = None;
        if let Some(previous) = self.recut.as_ref().and_then(|ed| ed.reuse.as_ref()) {
            let record = &previous.record;
            if !record.matches(&line.source) {
                self.recut.as_mut().unwrap().error =
                    Some("原片或剪辑记录已变化，未套用原有时点。请返回对比页核对。".into());
                return;
            }
            let sound = Sound {
                node: record.ambience_node_id,
                asset: record.ambience_asset_id,
            };
            let available = sound::resolve(self, sound).is_some();
            if !available {
                warning = Some("上版环境声已更换或移除，请重新选择。".into());
            }
            line.change(|draft| {
                draft.timing.restore(record);
                draft.sound = available.then_some(sound);
            });
        }
        let frame = line.draft.timing.current().map_or(0, |m| m.source);
        if let Some(ed) = &mut self.recut {
            ed.timeline = Some(line);
            ed.error = warning;
        }
        self.recut_reveal_sound();
        self.recut_seek(frame, false);
    }
}
