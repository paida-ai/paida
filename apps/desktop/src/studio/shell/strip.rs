//! Project tabs share geometry with the reference shell. Stable path identity
//! is kept out of accessibility IDs and all filenames stay outside captions.
use super::*;
use crate::studio::services::CreateMode;
use rune::{ChromeInsets, Phase};
use std::rc::Rc;
use tabs::Slot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabId {
    Project(usize),
    Create(CreateMode),
}

fn creation_title(mode: CreateMode) -> &'static str {
    match mode {
        CreateMode::Image => "图片生成",
        CreateMode::Video => "视频生成",
    }
}

fn creation_icon(mode: CreateMode) -> &'static str {
    match mode {
        CreateMode::Image => "image",
        CreateMode::Video => "video",
    }
}

fn creation_key(mode: CreateMode) -> &'static str {
    match mode {
        CreateMode::Image => "creation-tab-image",
        CreateMode::Video => "creation-tab-video",
    }
}

fn creation_close_key(mode: CreateMode) -> &'static str {
    match mode {
        CreateMode::Image => "close-creation-image",
        CreateMode::Video => "close-creation-video",
    }
}

#[derive(Default)]
pub(super) struct Strip {
    pub over: Option<usize>,
    pub over_creation: Option<CreateMode>,
    pub moving: Option<(usize, f32)>,
}
impl Studio {
    fn picked_tab(&mut self, index: usize) {
        if self.project_transition_pending() {
            return;
        }
        if let Some(path) = self.shell.desk.order.get(index).cloned() {
            let on_create = self.gen_ui.page().is_some();
            if on_create {
                self.gen_ui.close_page();
            }
            if on_create && path == self.session.root && !self.shell.home_visible {
                self.shell.reset_hover();
            } else if self.shell.home_visible || on_create || path != self.session.root {
                self.visit_project(path)
            }
        }
    }
    pub(super) fn reopen(&mut self) {
        if let Some((path, _)) = self.shell.desk.closed.last().cloned() {
            self.visit_project(path)
        } else {
            self.session.jobs.note("没有可恢复的标签页");
        }
    }
    pub(super) fn tab_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if self.deck.expanded() || self.compare.is_some() {
            return false;
        }
        let order = &self.shell.desk.order;
        let open_create = self.gen_ui.open_tabs().to_vec();
        if key.mods.ctrl && key.key == Key::Tab {
            let total = order.len() + open_create.len() + 1;
            let i = if let Some(mode) = self.gen_ui.page() {
                open_create
                    .iter()
                    .position(|m| *m == mode)
                    .map_or(0, |k| order.len() + 1 + k)
            } else if self.shell.home_visible {
                0
            } else {
                order
                    .iter()
                    .position(|v| *v == self.session.root)
                    .map_or(0, |i| i + 1)
            };
            let next = (i + if key.mods.shift { total - 1 } else { 1 }) % total;
            if next == 0 {
                self.go_home()
            } else if next <= order.len() {
                self.picked_tab(next - 1)
            } else {
                self.open_creation(open_create[next - 1 - order.len()]);
            }
        } else if key.is_command('0') {
            self.go_home()
        } else if key.is_command('w') {
            if let Some(mode) = self.gen_ui.page() {
                self.gen_ui.close_tab(mode);
                if self.gen_ui.page().is_none() && self.shell.desk.order.is_empty() {
                    self.shell.home_visible = true;
                }
            } else if !self.shell.home_visible {
                let result = self.close_project();
                self.note_result(result);
            } else {
                return false;
            }
        } else if key.is_command('t') {
            if key.mods.shift {
                self.reopen()
            } else {
                self.create_workspace()
            }
        } else if let Some(n) = (1..=9u8).find(|n| key.is_command((b'0' + n) as char)) {
            let count = order.len() + open_create.len();
            let index = if n == 9 {
                count.saturating_sub(1)
            } else {
                n as usize - 1
            };
            if index < order.len() {
                self.picked_tab(index);
            } else if let Some(mode) = open_create.get(index - order.len()).copied() {
                self.open_creation(mode);
            }
        } else {
            return false;
        }
        tx.instant();
        true
    }
}
fn item(s: &Studio, slot: Slot<TabId>, slots: &Rc<Vec<Slot<TabId>>>) -> El {
    let TabId::Project(i) = slot.page else {
        return el();
    };
    let (x, tw) = (slot.x, slot.w);
    let path = &s.shell.desk.order[i];
    let label = s.title_for(path);
    let live = path == &s.session.root;
    let stage = if live {
        s.shell.work.stage
    } else {
        s.shell.desk.parked_stage(path).unwrap_or_default()
    };
    let glyph = match stage {
        Stage::Script | Stage::Shots | Stage::Assets | Stage::AssetList => "clip",
        Stage::Edit => "cut",
        Stage::Canvas => "project-mark",
    };
    let active = live && !s.shell.home_visible && s.gen_ui.page().is_none();
    let state = &s.shell.strip;
    let hover = state.over == Some(i);
    let shift = state
        .moving
        .filter(|(p, _)| *p == i)
        .map_or(0., |(_, dx)| dx);
    let held = shift.abs() >= space::XXS;
    let fg = if active || hover || held { INK } else { LESS };
    let motion = Rc::clone(slots);
    let key = if live {
        "current-project".to_owned()
    } else {
        format!("project-tab-{i}")
    };
    let clipped = tabs::measure(&label) > tw - 55.;
    let help = clipped.then(|| (key.clone(), label.clone()));
    let mut tab = tabs::tab(&key, &label, x + shift, tw, active, hover || held)
        .on_pointer_move_local(move |s: &mut Studio, _, tx| {
            if s.shell.strip.over == Some(i) || s.shell.strip.moving.is_some() {
                tx.live_only();
            } else {
                s.shell.strip.over = Some(i);
                tx.instant();
            }
        })
        .on_hover_change(move |s: &mut Studio, on, tx| {
            if let Some((key, title)) = &help {
                s.shell.hints.enter(key, title, on);
                tx.wake_after(std::time::Duration::ZERO);
            }
            if !on && s.shell.strip.over == Some(i) {
                s.shell.strip.over = None;
                tx.instant();
            }
        })
        .on_secondary_press(move |s: &mut Studio, p, tx| {
            s.tab_context(i, [p.x, p.y]);
            tx.instant();
        })
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.picked_tab(i);
            tx.instant()
        })
        .on_drag(move |s: &mut Studio, d, tx| {
            let proj: Vec<Slot<usize>> = motion
                .iter()
                .filter_map(|q| match q.page {
                    TabId::Project(pi) => Some(Slot {
                        page: pi,
                        x: q.x,
                        w: q.w,
                    }),
                    TabId::Create(_) => None,
                })
                .collect();
            match d.phase {
                Phase::Down => s.shell.strip.moving = Some((i, 0.)),
                Phase::Move => {
                    if let Some(hot) = proj.iter().find(|q| q.page == i) {
                        let lo = proj[0].x - hot.x;
                        let hi = proj.last().unwrap().end() - hot.end();
                        let dx = d.dx.clamp(lo.min(0.), hi.max(0.));
                        s.shell.strip.moving = Some((i, dx));
                    }
                }
                Phase::Up => {
                    s.shell.strip.moving = None;
                    if !d.cancelled() {
                        if d.dx.abs() < space::XXS {
                            s.picked_tab(i);
                        } else if let Some(to) = tabs::position(&proj, i, d.dx) {
                            let pos = proj[0].page + to;
                            let order = &mut s.shell.desk.order;
                            if i != pos && i < order.len() && pos < order.len() {
                                let item = order.remove(i);
                                order.insert(pos, item);
                                s.shell.strip.over = None;
                                let focus = if order[pos] == s.session.root {
                                    "current-project".to_string()
                                } else {
                                    format!("project-tab-{pos}")
                                };
                                tx.focus(focus, false);
                                s.shell.save_device();
                            }
                        }
                    }
                }
            }
            tx.instant();
        })
        .child(icon(glyph, 15., fg).absolute(9., 8.5))
        .child(
            box_at(30., 0., tw - 55., metrics::HIT)
                .center_y()
                .clip_rounded(0.)
                .child(
                    caption(
                        &label,
                        font::BODY,
                        if active { font::MEDIUM } else { font::NORMAL },
                        fg,
                    )
                    .max_w(tw - 55.)
                    .single_line()
                    .truncate_fade(),
                ),
        );
    let owner = s.opened(path);
    if owner.is_some_and(|v| v.busy() || v.is_saving()) {
        tab = tab.child(rect(11., 27., 10., 2., 1., BLUE));
    } else if owner.is_some_and(|v| v.storage.error.is_some())
        || owner.is_none() && s.shell.index.issue(path).is_some()
    {
        tab = tab.child(rect(13., 26., 4., 4., 2., WARNING));
    }
    if hover && !held {
        tab = tab.child(
            controls::tool(
                if live {
                    "close-project".to_string()
                } else {
                    format!("tab-close-{i}")
                },
                "close",
                "关闭标签页",
                21.,
                21.,
                Style::Plain,
                move |s: &mut Studio, _| {
                    if let Some(path) = s.shell.desk.order.get(i).cloned() {
                        let result = s.close_tabs(vec![path], None);
                        s.note_result(result);
                    }
                },
            )
            .absolute(tw - 26., 5.5),
        );
    }
    if clipped { tab.help(label) } else { tab }
}

fn creation_item(s: &Studio, slot: Slot<TabId>, mode: CreateMode) -> El {
    let (x, tw) = (slot.x, slot.w);
    let active = s.gen_ui.page() == Some(mode);
    let hover = s.shell.strip.over_creation == Some(mode);
    let fg = if active || hover { INK } else { LESS };
    let label = creation_title(mode);
    let mut tab = tabs::tab(creation_key(mode), label, x, tw, active, hover)
        .on_pointer_move_local(move |s: &mut Studio, _, tx| {
            if s.shell.strip.over_creation == Some(mode) {
                tx.live_only();
            } else {
                s.shell.strip.over_creation = Some(mode);
                tx.instant();
            }
        })
        .on_hover_change(move |s: &mut Studio, on, tx| {
            if !on && s.shell.strip.over_creation == Some(mode) {
                s.shell.strip.over_creation = None;
                tx.instant();
            }
        })
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.open_creation(mode);
            tx.instant();
        })
        .child(icon(creation_icon(mode), 15., fg).absolute(9., 8.5))
        .child(
            box_at(30., 0., tw - 55., metrics::HIT)
                .center_y()
                .clip_rounded(0.)
                .child(
                    caption(
                        label,
                        font::BODY,
                        if active { font::MEDIUM } else { font::NORMAL },
                        fg,
                    )
                    .max_w(tw - 55.)
                    .single_line()
                    .truncate_fade(),
                ),
        );
    if hover {
        tab = tab.child(
            controls::tool(
                creation_close_key(mode),
                "close",
                "关闭标签页",
                21.,
                21.,
                Style::Plain,
                move |s: &mut Studio, _| {
                    s.shell.strip.over_creation = None;
                    s.gen_ui.close_tab(mode);
                    if s.gen_ui.page().is_none() && s.shell.desk.order.is_empty() {
                        s.shell.home_visible = true;
                    }
                },
            )
            .absolute(tw - 26., 5.5),
        );
    }
    tab
}

pub(super) fn view(s: &Studio, w: f32, margin: ChromeInsets) -> El {
    let on_create = s.gen_ui.page();
    let home = s.shell.home_visible && on_create.is_none();
    let x = margin.leading.max(if cfg!(target_os = "macos") {
        90.
    } else {
        space::SM
    });
    let order = &s.shell.desk.order;
    let active_id = if let Some(mode) = on_create {
        Some(TabId::Create(mode))
    } else {
        order
            .iter()
            .position(|p| *p == s.session.root)
            .map(TabId::Project)
    };
    let ids: Vec<TabId> = (0..order.len())
        .map(TabId::Project)
        .chain(s.gen_ui.open_tabs().iter().copied().map(TabId::Create))
        .collect();
    let (slots, extra) =
        tabs::layout(
            &ids,
            active_id,
            x + 44.,
            w - margin.trailing - 90.,
            |id| match id {
                TabId::Project(i) => s.title_for(&order[i]),
                TabId::Create(mode) => creation_title(mode).to_owned(),
            },
        );
    let slots = Rc::new(slots);
    let mut bar = tabs::strip(w).child(
        controls::tool(
            "fixed-home",
            "home",
            "首页",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, _| s.go_home(),
        )
        .role("tab")
        .a11y_selected(home)
        .fill(c(if home { RAIL_ACTIVE } else { TAB.normal }))
        .absolute(x, 6.),
    );
    let moving_id = s
        .shell
        .strip
        .moving
        .filter(|(_, dx)| dx.abs() >= space::XXS)
        .map(|(i, dx)| (TabId::Project(i), dx));
    let preview = tabs::preview(&slots, moving_id);
    let hide = |id: TabId| match id {
        TabId::Project(i) => {
            (!home && on_create.is_none() && active_id == Some(TabId::Project(i)))
                || s.shell.strip.over == Some(i)
        }
        TabId::Create(mode) => on_create == Some(mode) || s.shell.strip.over_creation == Some(mode),
    };
    let moving = moving_id.map(|(id, _)| id);
    if preview.first().is_some_and(|q| !hide(q.page)) {
        bar = bar.child(rect(x + 40., 16., 1., 12., 0., PROJECT_DOT).key("home-separator"));
    }
    let mut held = None;
    for (n, q) in preview.iter().enumerate() {
        if !hide(q.page) && preview.get(n + 1).is_none_or(|v| !hide(v.page)) && moving.is_none() {
            bar = bar.child(
                rect(q.end() + 2., 16., 1., 12., 0., PROJECT_DOT).key(format!("slot-divider-{n}")),
            );
        }
        let node = match q.page {
            TabId::Project(_) => item(s, *q, &slots),
            TabId::Create(mode) => creation_item(s, *q, mode),
        };
        if moving == Some(q.page) {
            held = Some(node);
        } else {
            bar = bar.child(node);
        }
    }
    let px = slots.last().map_or(x + 44., |q| q.end() + space::SM);
    bar = bar.child(
        controls::tool(
            "tab-create",
            "add",
            "新建画布",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, _| s.create_workspace(),
        )
        .absolute(px, 6.),
    );
    if extra {
        bar = bar.child(
            controls::tool(
                "overflow",
                "drop",
                "所有标签页",
                metrics::HIT,
                metrics::HIT,
                Style::Plain,
                move |s: &mut Studio, _| s.all_tabs(px + 64.),
            )
            .absolute(px + 34., 6.),
        );
    }
    if let Some(node) = held {
        bar = bar.child(node);
    }
    bar
}
