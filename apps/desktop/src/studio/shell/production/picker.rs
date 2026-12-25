//! Canvas navigation is scoped to the active project. Item IDs are stable
//! even when a filter, pin or drag changes their visible row indices.
use super::*;
use crate::canvas::CanvasInfo;
use paida_service::operations::{CanvasDelete, CanvasMove, CanvasPin, CanvasRestore};

mod view;
pub(super) use view::view;

const PITCH: f32 = metrics::CANVAS_LIST_ROW;
const HEAD: f32 = metrics::CANVAS_LIST_HEADER;
const MORE_KEYS: [&str; 3] = [
    "production-canvas-pin",
    "production-canvas-rename",
    "production-canvas-delete",
];

#[derive(Default)]
pub(super) struct Picker {
    search: bool,
    removed: bool,
    query: TextEdit,
    hot: Option<Id>,
    actions: Option<Actions>,
    moving: Option<Moving>,
    error: Option<String>,
}

struct Actions {
    target: CanvasInfo,
    at: Point,
    hot: Option<usize>,
    confirm: bool,
}
#[derive(Clone, Copy)]
struct Moving {
    id: Id,
    target: Id,
    after: bool,
}

fn row_key(id: Id) -> String {
    format!("production-canvas-{id}")
}

impl Picker {
    fn rows(&self, s: &Studio) -> Vec<CanvasInfo> {
        let mut rows = if self.removed {
            s.board.deleted_canvases()
        } else {
            s.board.canvas_pages()
        };
        let needle = self.query.text.trim().to_lowercase();
        if self.search && !needle.is_empty() {
            rows.retain(|page| page.name.to_lowercase().contains(&needle));
        }
        rows
    }
}

impl Studio {
    fn picker(&self) -> &Picker {
        &self.shell.work.production.picker
    }

    fn picker_mut(&mut self) -> &mut Picker {
        &mut self.shell.work.production.picker
    }

    fn leave_picker(&mut self, tx: &mut Tx) {
        self.shell.work.production.close_menu();
        tx.focus("production-switch", false);
        tx.instant();
    }

    fn picker_layer_back(&mut self, tx: &mut Tx) {
        let picker = self.picker_mut();
        if let Some(menu) = picker.actions.as_mut() {
            if menu.confirm {
                menu.confirm = false;
                menu.hot = None;
                tx.focus(MORE_KEYS[0], false);
            } else {
                let key = row_key(menu.target.id);
                picker.actions = None;
                tx.focus(&key, false);
            }
            picker.error = None;
        } else if picker.removed {
            *picker = Picker::default();
            tx.focus("production-canvas-search", false);
        } else {
            self.leave_picker(tx);
        }
        tx.instant();
    }

    fn inspect_canvas(&mut self, id: Id, at: Point, tx: &mut Tx) {
        let Some(target) = self
            .board
            .canvas_pages()
            .into_iter()
            .find(|page| page.id == id)
        else {
            self.leave_picker(tx);
            return;
        };
        let p = self.picker_mut();
        p.actions = Some(Actions {
            target,
            at,
            hot: None,
            confirm: false,
        });
        p.hot = Some(id);
        p.error = None;
        tx.focus(MORE_KEYS[0], false);
        tx.instant();
    }

    fn manage_canvas(&mut self, operation: Operation, tx: &mut Tx) -> bool {
        if self.project_transition_pending()
            || !matches!(self.shell.work.production.menu, Some((Menu::View, _)))
        {
            return false;
        }
        if !self.edit(operation) {
            self.picker_mut().error = Some(self.session.jobs.message.clone());
            tx.instant();
            return false;
        }
        self.session.save_soon();
        self.picker_mut().error = None;
        tx.instant();
        true
    }

    fn canvas_action(&mut self, choice: usize, tx: &mut Tx) {
        let Some(menu) = &self.picker().actions else {
            return;
        };
        let id = menu.target.id;
        let name = menu.target.name.clone();
        if self.board.canvas_name(id) != Some(name.as_str()) {
            self.picker_mut().actions = None;
            self.picker_mut().error = Some("画布已变化，请重新选择".into());
            tx.instant();
            return;
        }
        match choice {
            0 => {
                let pinned = !menu.target.pinned;
                if self.manage_canvas(
                    Operation::CanvasPin(CanvasPin {
                        canvas_id: id,
                        pinned,
                    }),
                    tx,
                ) {
                    self.picker_mut().actions = None;
                    tx.scroll_into_view(row_key(id));
                    tx.focus(&row_key(id), false);
                }
            }
            1 => {
                self.shell.work.production.close_menu();
                self.request_project_canvas(Some(id), tx);
            }
            2 if self.board.has_multiple_canvases() => {
                if let Some(more) = &mut self.picker_mut().actions {
                    more.confirm = true;
                    more.hot = None;
                }
                tx.focus("canvas-delete-cancel", false);
                tx.instant();
            }
            3 if menu.confirm => {
                let op = Operation::CanvasDelete(CanvasDelete {
                    canvas_id: id,
                    confirm_name: name,
                });
                if self.manage_canvas(op, tx) {
                    self.leave_picker(tx);
                }
            }
            _ => {}
        }
    }

    fn activate_picker_row(&mut self, id: Id, tx: &mut Tx) {
        if self.picker().removed {
            let op = Operation::CanvasRestore(CanvasRestore { canvas_id: id });
            if self.manage_canvas(op, tx) {
                *self.picker_mut() = Picker::default();
                self.picker_mut().hot = Some(id);
                tx.scroll_into_view(row_key(id));
                tx.focus(&row_key(id), false);
            }
        } else if self.board.canvas_name(id).is_some() {
            self.shell.work.production.close_menu();
            self.switch_production_canvas(id, tx);
        }
    }

    fn new_picker_canvas(&mut self, tx: &mut Tx) {
        self.shell.work.production.close_menu();
        self.request_project_canvas(None, tx);
    }

    fn search_canvases(&mut self, enabled: bool, tx: &mut Tx) {
        *self.picker_mut() = Picker {
            search: enabled,
            ..Picker::default()
        };
        tx.focus(
            if enabled {
                "canvas-search-input"
            } else {
                "production-canvas-search"
            },
            false,
        );
        tx.instant();
    }

    fn move_picker_row(&mut self, moving: Moving, tx: &mut Tx) {
        let Moving { id, target, after } = moving;
        if id == target {
            return;
        }
        let op = Operation::CanvasMove(CanvasMove {
            canvas_id: id,
            target_id: target,
            after,
        });
        if self.manage_canvas(op, tx) {
            self.picker_mut().hot = Some(id);
            tx.focus(&row_key(id), false);
            tx.scroll_into_view(row_key(id));
        }
    }

    fn picker_drag(&mut self, id: Id, d: &rune::Drag, bounds: [f32; 4], tx: &mut Tx) {
        if self.picker().search || self.picker().removed || self.picker().actions.is_some() {
            return;
        }
        let [left, top, w, h] = bounds;
        let [x, y] = d.window_point();
        let outside = x < left || x > left + w || y < top || y > top + h;
        let mut moving = Moving {
            id,
            target: id,
            after: false,
        };
        if !outside && d.dy.abs() >= space::XXS {
            let rows = self.board.canvas_pages();
            let Some(from) = rows.iter().position(|p| p.id == id) else {
                return;
            };
            let dy = (d.y - d.start_y) / PITCH;
            let to = (from as f32 + dy.round()).clamp(0., (rows.len() - 1) as f32) as usize;
            if rows[from].pinned == rows[to].pinned {
                moving.target = rows[to].id;
                moving.after = to > from;
                if matches!(d.phase, Phase::Move) {
                    tx.scroll_into_view(row_key(moving.target));
                }
            }
        }
        match d.phase {
            Phase::Down | Phase::Move => self.picker_mut().moving = Some(moving),
            Phase::Up => {
                let started = self.picker_mut().moving.take().is_some_and(|m| m.id == id);
                if started && !d.cancelled() && !outside {
                    self.move_picker_row(moving, tx);
                }
            }
        }
        tx.instant();
    }

    fn picker_action_key(&mut self, e: &KeyEvent, tx: &mut Tx) {
        let can_delete = self.board.has_multiple_canvases();
        let Some(menu) = &mut self.picker_mut().actions else {
            return;
        };
        if e.key == Key::Escape || e.key == Key::Left {
            self.picker_layer_back(tx);
        } else if menu.confirm {
            let confirm = tx.focused() == Some("canvas-delete-confirm");
            match e.key {
                Key::Tab | Key::Right | Key::Down | Key::Up => {
                    tx.focus(
                        if confirm {
                            "canvas-delete-cancel"
                        } else {
                            "canvas-delete-confirm"
                        },
                        false,
                    );
                }
                Key::Enter => {
                    if confirm {
                        self.canvas_action(3, tx)
                    } else {
                        self.picker_layer_back(tx)
                    }
                }
                _ => {}
            }
        } else {
            match e.key {
                Key::Up | Key::Down | Key::Tab => {
                    let up = e.key == Key::Up || (e.key == Key::Tab && e.mods.shift);
                    menu.hot = menu::advance(menu.hot, 3, up, |i| i != 2 || can_delete);
                    if let Some(i) = menu.hot {
                        tx.focus(MORE_KEYS[i], false);
                    }
                }
                Key::Enter => {
                    let i = menu.hot.unwrap_or(0);
                    self.canvas_action(i, tx);
                }
                _ => {}
            }
        }
    }

    pub(super) fn canvas_picker_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if self.picker().actions.is_some() {
            self.picker_action_key(e, tx);
            tx.instant();
            return true;
        }
        let editing = tx.focused() == Some("canvas-search-input");
        if editing
            && (self.picker().query.is_composing()
                || !matches!(
                    e.key,
                    Key::Escape | Key::Up | Key::Down | Key::Tab | Key::Enter
                ))
        {
            return false;
        }
        if e.key == Key::Escape {
            self.picker_layer_back(tx);
            return true;
        }
        if e.is_command('f') && !self.picker().removed {
            self.search_canvases(true, tx);
            return true;
        }
        let rows = self.picker().rows(self);
        let pos = self
            .picker()
            .hot
            .and_then(|id| rows.iter().position(|p| p.id == id));
        match e.key {
            Key::Tab => {
                let mut keys: Vec<String> = if self.picker().search {
                    vec!["canvas-search-input".into(), "canvas-search-cancel".into()]
                } else if self.picker().removed {
                    vec!["canvas-trash-back".into()]
                } else {
                    let mut items = vec![
                        "production-canvas-search".into(),
                        "production-canvas-new".into(),
                    ];
                    if !self.board.deleted_canvases().is_empty() {
                        items.insert(0, "canvas-trash".into());
                    }
                    items
                };
                for row in &rows {
                    keys.push(row_key(row.id));
                    if !self.picker().removed {
                        keys.push(format!("canvas-more-{}", row.id));
                    }
                }
                let current = keys.iter().position(|k| Some(k.as_str()) == tx.focused());
                if let Some(next) = menu::advance(current, keys.len(), e.mods.shift, |_| true) {
                    self.picker_mut().hot = rows
                        .iter()
                        .find(|p| {
                            keys[next] == row_key(p.id)
                                || keys[next] == format!("canvas-more-{}", p.id)
                        })
                        .map(|p| p.id);
                    tx.focus(&keys[next], false);
                    tx.scroll_into_view(&keys[next]);
                }
            }
            Key::Up | Key::Down => {
                let up = e.key == Key::Up;
                if e.mods.alt && !self.picker().removed && !self.picker().search {
                    if let Some(i) = pos {
                        let to = if up {
                            i.saturating_sub(1)
                        } else {
                            (i + 1).min(rows.len() - 1)
                        };
                        if rows[to].pinned == rows[i].pinned {
                            self.move_picker_row(
                                Moving {
                                    id: rows[i].id,
                                    target: rows[to].id,
                                    after: !up,
                                },
                                tx,
                            );
                        }
                    }
                } else if let Some(i) = menu::advance(pos, rows.len(), up, |_| true) {
                    let id = rows[i].id;
                    self.picker_mut().hot = Some(id);
                    tx.focus(&row_key(id), false);
                    tx.scroll_into_view(row_key(id));
                }
            }
            Key::Enter | Key::Right => {
                let focus = tx.focused().unwrap_or_default().to_string();
                if e.key == Key::Enter {
                    match focus.as_str() {
                        "production-canvas-search" => self.search_canvases(true, tx),
                        "canvas-search-cancel" => self.search_canvases(false, tx),
                        "production-canvas-new" => self.new_picker_canvas(tx),
                        "canvas-trash" => self.show_removed(tx),
                        "canvas-trash-back" => self.picker_layer_back(tx),
                        _ => {
                            if let Some(row) = rows.get(pos.unwrap_or(0)) {
                                if focus.starts_with("canvas-more-") {
                                    self.inspect_canvas(row.id, [0., 0.], tx);
                                } else {
                                    self.activate_picker_row(row.id, tx);
                                }
                            }
                        }
                    }
                } else if let Some(i) = pos
                    && !self.picker().removed
                {
                    self.inspect_canvas(rows[i].id, [0., 0.], tx);
                }
            }
            _ => {}
        }
        tx.instant();
        true
    }

    fn show_removed(&mut self, tx: &mut Tx) {
        *self.picker_mut() = Picker {
            removed: true,
            ..Picker::default()
        };
        tx.focus("canvas-trash-back", false);
        tx.instant();
    }
}
