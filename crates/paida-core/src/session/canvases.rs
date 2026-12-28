//! Only the active canvas receives graph edits. Each has independent undo
//! and redo stacks, including edits delivered by workers while another is open.
use super::*;

#[derive(Default)]
pub(super) struct CanvasHistory {
    undo: Vec<Change>,
    redo: Vec<Change>,
}

impl Session {
    /// Older projects had no kind. Only the desktop can supply its previously
    /// recorded preference. Never change a project with an explicit kind.
    pub fn bind_legacy_kind(&mut self, was_drama: bool) {
        let kind = if was_drama {
            crate::canvas::ProjectKind::Drama
        } else {
            crate::canvas::ProjectKind::Canvas
        };
        self.board.kind.get_or_insert(kind);
    }

    fn ensure_canvas_navigation(&self) -> Result<()> {
        if self.board.project_kind() != crate::canvas::ProjectKind::Drama {
            return Err("仅短剧项目支持项目内画布操作".into());
        }
        if self.collecting {
            return Err("不能在批量编辑中切换画布".into());
        }
        Ok(())
    }

    pub fn create_canvas(&mut self, name: &str) -> Result<Id> {
        self.ensure_canvas_navigation()?;
        let id = self.board.insert_canvas(name)?;
        self.forget_reused_name(name.trim());
        self.switch_canvas(id)?;
        Ok(id)
    }

    pub fn rename_canvas(&mut self, id: Id, raw: &str) -> Result<()> {
        self.ensure_canvas_navigation()?;
        if id != self.board.active_canvas_id() {
            return Err("当前画布已切换，请重新选择要改名的画布".into());
        }
        let name = self.board.check_canvas_name(raw, Some(id))?;
        if name != self.board.active_canvas_name() {
            self.forget_reused_name(name);
            let previous = self.board.change_canvas_name(name.to_owned());
            self.record(Change::CanvasName(previous));
        }
        Ok(())
    }

    /// The overflow menu may target an inactive row. Require its displayed
    /// name so older clients cannot accidentally rename a stale selection.
    pub fn rename_listed_canvas(
        &mut self,
        id: Id,
        name: &str,
        expected: Option<&str>,
    ) -> Result<()> {
        self.ensure_canvas_navigation()?;
        let Some(title) = expected else {
            return self.rename_canvas(id, name);
        };
        if self.board.canvas_name(id) != Some(title) {
            return Err("画布已变化，请刷新后再重命名".into());
        }
        self.on_origin_canvas(id, |s| s.rename_canvas(id, name))
    }

    pub fn pin_canvas(&mut self, id: Id, pinned: bool) -> Result<()> {
        self.ensure_canvas_navigation()?;
        if self.board.pin_page(id, pinned)? {
            self.changed();
        }
        Ok(())
    }

    pub fn move_canvas(&mut self, id: Id, target_id: Id, after: bool) -> Result<()> {
        self.ensure_canvas_navigation()?;
        if self.board.move_page(id, target_id, after)? {
            self.changed();
        }
        Ok(())
    }

    pub fn delete_canvas(&mut self, id: Id, confirmed: &str) -> Result<()> {
        self.ensure_canvas_navigation()?;
        if self.board.canvas_name(id) != Some(confirmed) {
            return Err("画布已变化，请重新确认要删除的画布".into());
        }
        let assistant_here = self.director_busy()
            && self
                .director_current()
                .and_then(|thread| thread.messages.last())
                .is_none_or(|message| message.canvas_id.unwrap_or(0) == id);
        if self.jobs.working_on(id)
            || assistant_here
            || self.uploads.values().any(|u| u.canvas_id == id)
        {
            return Err("这张画布还有任务或素材传输，请完成后再删除".into());
        }
        let pages = self.board.canvas_pages();
        let idx = pages.iter().position(|p| p.id == id).ok_or("找不到画布")?;
        let next = pages
            .get(idx + 1)
            .or_else(|| idx.checked_sub(1).and_then(|previous| pages.get(previous)))
            .ok_or("项目需要至少保留一张画布")?;
        if self.board.active_canvas_id() == id {
            self.activate_page(next.id)?;
            self.selected.clear();
        }
        self.board.set_removed(id, true)?;
        self.changed();
        Ok(())
    }

    pub fn restore_canvas(&mut self, id: Id) -> Result<()> {
        self.ensure_canvas_navigation()?;
        self.board.set_removed(id, false)?;
        self.changed();
        Ok(())
    }

    pub fn set_project_cut(&mut self, ids: Vec<Id>) -> Result<()> {
        self.ensure_canvas_navigation()?;
        self.replace_project_cut(ids)
    }

    // Timeline input edits can be part of a reversible graph transaction.
    // Only the existing project order changes; the active canvas never moves.
    pub(super) fn replace_project_cut(&mut self, ids: Vec<Id>) -> Result<()> {
        if self.board.project_kind() != crate::canvas::ProjectKind::Drama {
            return Err("多轨剪辑器仅用于短剧项目".into());
        }
        self.board.validate_cut(&ids, false)?;
        if ids == self.board.cut_ids() {
            return Ok(());
        }
        // Archived clips stay hidden and regain their position on restore.
        let mut sequence = ids;
        for (pos, &id) in self.board.cut.iter().enumerate() {
            if self.board.project_node(id).is_none() {
                sequence.insert(pos.min(sequence.len()), id);
            }
        }
        let before = std::mem::replace(&mut self.board.cut, sequence);
        self.record(Change::Cut(before));
        Ok(())
    }

    pub(super) fn invalidate_other_cuts(&mut self) {
        for history in self.histories.values_mut() {
            history.undo.retain_mut(Change::retain_without_cut);
            history.redo.retain_mut(Change::retain_without_cut);
        }
    }

    pub(super) fn invalidate_other_continuity_packs(&mut self) {
        for history in self.histories.values_mut() {
            history
                .undo
                .retain_mut(Change::retain_without_continuity_pack);
            history
                .redo
                .retain_mut(Change::retain_without_continuity_pack);
        }
    }

    /// The transport's undo button must not undo unrelated writing or
    /// canvas edits. Global keyboard undo keeps the regular project order.
    pub fn can_undo_timeline(&self, id: Id) -> bool {
        self.undo
            .last()
            .is_some_and(|c| self.is_timeline_edit(id, c))
    }
    pub fn can_redo_timeline(&self, id: Id) -> bool {
        self.redo
            .last()
            .is_some_and(|c| self.is_timeline_edit(id, c))
    }
    fn is_timeline_edit(&self, id: Id, change: &Change) -> bool {
        if self.board.get(id).is_none_or(|n| n.kind != Kind::Timeline) {
            return false;
        }
        match change {
            Change::Cut(_) => true,
            Change::Link(_, target, _) => *target == id,
            Change::Main(clip, _) => self.board.cut.contains(clip),
            Change::Group(items) => {
                !items.is_empty() && items.iter().all(|c| self.is_timeline_edit(id, c))
            }
            _ => false,
        }
    }

    // A title freed on A can be taken by B. Do not let an old undo on A
    // resurrect that duplicate title or discard the unrelated graph edits.
    fn forget_reused_name(&mut self, name: &str) {
        let keep = |c: &Change| !matches!(c, Change::CanvasName(n) if n == name);
        self.undo.retain(keep);
        self.redo.retain(keep);
        for history in self.histories.values_mut() {
            history.undo.retain(keep);
            history.redo.retain(keep);
        }
    }

    fn activate_page(&mut self, id: Id) -> Result<()> {
        let previous = self.board.active_canvas_id();
        if previous == id {
            return Ok(());
        }
        self.board.activate_canvas(id)?;
        let next = self.histories.remove(&id).unwrap_or_default();
        let before = CanvasHistory {
            undo: std::mem::replace(&mut self.undo, next.undo),
            redo: std::mem::replace(&mut self.redo, next.redo),
        };
        if !before.undo.is_empty() || !before.redo.is_empty() {
            self.histories.insert(previous, before);
        }
        self.jobs.canvas_id = id;
        Ok(())
    }

    pub fn switch_canvas(&mut self, id: Id) -> Result<()> {
        self.ensure_canvas_navigation()?;
        if self.board.active_canvas_id() != id {
            self.activate_page(id)?;
            self.selected.clear();
            self.changed();
        }
        Ok(())
    }

    /// Called synchronously by worker completions, upload commits and named
    /// edits to inactive rows after validation. Do not publish or save
    /// this temporary page selection, even if the attachment fails.
    pub(crate) fn on_origin_canvas<T>(&mut self, id: Id, f: impl FnOnce(&mut Self) -> T) -> T {
        let active = self.board.active_canvas_id();
        if active == id {
            return f(self);
        }
        self.activate_page(id)
            .expect("job canvas belongs to its project");
        let selected = std::mem::take(&mut self.selected);
        let result = f(self);
        self.activate_page(active).expect("restore active canvas");
        self.selected = selected;
        result
    }

    pub(super) fn discard_inactive_project_titles(&mut self) {
        for history in self.histories.values_mut() {
            history.undo.retain(|c| !matches!(c, Change::Title(_)));
            history.redo.retain(|c| !matches!(c, Change::Title(_)));
        }
    }
}

impl Change {
    pub(super) fn contains_cut(&self) -> bool {
        match self {
            Self::Cut(_) => true,
            Self::Group(items) => items.iter().any(Self::contains_cut),
            _ => false,
        }
    }
    fn retain_without_cut(&mut self) -> bool {
        match self {
            Self::Cut(_) => false,
            Self::Group(items) => {
                items.retain_mut(Self::retain_without_cut);
                !items.is_empty()
            }
            _ => true,
        }
    }
    pub(super) fn contains_continuity_pack(&self) -> bool {
        match self {
            Self::ContinuityPack(..) => true,
            Self::Group(items) => items.iter().any(Self::contains_continuity_pack),
            _ => false,
        }
    }
    fn retain_without_continuity_pack(&mut self) -> bool {
        match self {
            Self::ContinuityPack(..) => false,
            Self::Group(items) => {
                items.retain_mut(Self::retain_without_continuity_pack);
                !items.is_empty()
            }
            _ => true,
        }
    }
}
