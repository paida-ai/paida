use super::*;
use paida_core::template::TemplateKind;
use paida_service::{
    Operation,
    operations::{ArrangeMode, ArrangeNodes, GroupNodes, Link, Ungroup},
};

impl Studio {
    pub fn editor_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if self.editor.transfer.is_some() {
            return send::key(self, e, tx);
        }
        if self.editor.resize.is_some() {
            if e.key == Key::Escape {
                self.editor.resize = None;
                tx.instant();
            }
            return true;
        }
        if let Some(picker) = self.editor.tag_picker {
            return picker.key(self, e, tx);
        }
        if let Some(menu) = self.editor.view_menu {
            return controls::view::key(self, menu, e, tx);
        }
        if self.editor.group_rename.is_some() {
            if self.group_name_key(e, tx) {
                return true;
            }
            // Prevent accidental window/tab/canvas commands while editing a group title.
            return e.is_command('w')
                || e.is_command('t')
                || e.is_command('n')
                || e.is_command('0');
        }
        if self.editor.template_open {
            match e.key {
                Key::Escape => self.editor.template_open = false,
                Key::Left | Key::Up => {
                    let n = TemplateKind::ALL.len();
                    self.editor.template_hot = (self.editor.template_hot + n - 1) % n;
                }
                Key::Right | Key::Down => {
                    let n = TemplateKind::ALL.len();
                    self.editor.template_hot = (self.editor.template_hot + 1) % n;
                }
                Key::Enter => {
                    let kind = TemplateKind::ALL[self.editor.template_hot];
                    self.apply_canvas_template(kind);
                }
                _ => {}
            }
            tx.instant();
            return true;
        }
        if e.key == Key::Escape && self.draft.popover_open() {
            self.draft.close_popover();
            tx.instant();
            return true;
        }
        if e.key == Key::Escape && self.editor.selected_link.is_some() {
            self.editor.selected_link = None;
            tx.instant();
            return true;
        }
        if e.key == Key::Escape && self.fold_selection_prompt(tx) {
            return true;
        }
        if matches!(e.key, Key::Delete | Key::Backspace)
            && let Some((from, to)) = self.editor.selected_link.take()
        {
            self.edit(Operation::Disconnect(Link { from, to }));
            tx.instant();
            return true;
        }
        if e.is_command('g') {
            if e.mods.shift {
                self.ungroup_selection();
            } else {
                self.group_selection();
            }
            tx.instant();
            return true;
        }
        if e.is_command('c') && !self.session.selected.is_empty() {
            self.copy_selection();
            tx.instant();
            return true;
        }
        if e.is_command('v') && !self.editor.clipboard.is_empty() {
            self.paste_clipboard();
            tx.instant();
            return true;
        }
        if e.is_command('d') && !self.session.selected.is_empty() {
            self.clone_ids(self.session.selected.clone());
            tx.instant();
            return true;
        }
        if e.is_command('a') && !self.session.board.nodes.is_empty() {
            self.editor.selected_link = None;
            self.session.selected = self.session.board.nodes.keys().copied().collect();
            self.sync_text();
            tx.instant();
            return true;
        }
        // Option+Shift+F (macOS may produce "Ï" or "ƒ" when Option is held).
        if e.mods.alt
            && e.mods.shift
            && matches!(&e.key, Key::Text(k) if k.eq_ignore_ascii_case("f") || k == "Ï" || k == "ƒ")
        {
            let target = self.arrange_targets();
            if target.len() >= 2 {
                self.edit(Operation::ArrangeNodes(ArrangeNodes {
                    node_ids: target,
                    mode: ArrangeMode::TidyGrid,
                    gap: None,
                    columns: None,
                }));
            }
            tx.instant();
            return true;
        }
        if e.is_command('z') && !self.editor_blocking() {
            if e.mods.shift {
                self.redo();
            } else {
                self.undo();
            }
            tx.instant();
            return true;
        }
        // Fit canvas: Shift+1 or Cmd/Ctrl+Shift+0 in production; Cmd/Ctrl+0 when !shell.enabled.
        let fit_shortcut = (!self.shell.enabled && e.is_command('0'))
            || (e.is_command('0') && e.mods.shift)
            || (e.mods.shift
                && !e.mods.cmd
                && !e.mods.ctrl
                && matches!(&e.key, Key::Text(k) if k == "!" || k == "1"));
        if fit_shortcut {
            self.fit();
            tx.instant();
            return true;
        }
        false
    }

    pub(crate) fn group_selection(&mut self) {
        if self.session.selected.is_empty() {
            return;
        }
        self.edit(Operation::GroupNodes(GroupNodes {
            node_ids: self.session.selected.clone(),
            title: None,
            color: None,
        }));
    }

    pub(crate) fn ungroup_selection(&mut self) {
        let mut gids = Vec::new();
        for &id in &self.session.selected {
            if let Some(gid) = self.session.board.group_of(id)
                && !gids.contains(&gid)
            {
                gids.push(gid);
            }
        }
        for gid in gids {
            self.edit(Operation::Ungroup(Ungroup { group_id: gid }));
        }
    }

    fn arrange_targets(&self) -> Vec<crate::canvas::Id> {
        if self.session.selected.len() >= 2 {
            self.session.selected.clone()
        } else {
            self.session.board.nodes.keys().copied().collect()
        }
    }
}
