//! The desktop owns its Session on the event loop. External commands arrive
//! here through a bounded inbox. No transport thread touches a Rune object.
use super::*;
use paida_feature_mcp::{
    BridgeEvent, BridgeState, Grant, GrantFlags, McpHost, ROW_HEIGHT, ROW_WIDTH, ROW_X,
    apply_cli_grants, mark_live_closed, mark_live_opened, panel_rect, prepare_live_open, row_y,
    set_menu, toggle_grant,
};
use paida_kernel::{HostEvent, HostFeedback, Size};
use paida_service::{
    Access, Endpoint, Envelope, LocalLink, Operation, Options, Permission, PlayerAction,
};
use serde_json::json;
use std::sync::mpsc::{Receiver, TryRecvError};

mod audio;

#[derive(Default)]
pub(super) struct Bridge {
    pub menu: bool,
    pub state: BridgeState,
    pub startup: Option<Options>,
    pub local: Option<LocalLink>,
    pub inbox: Option<Receiver<Envelope>>,
    pub from_cli: bool,
}

fn from_access(a: Access) -> GrantFlags {
    GrantFlags {
        write: a.write,
        read_media: a.read_media,
        allow_generation: a.allow_generation,
        allow_director: a.allow_director,
        allow_copy: a.allow_copy,
        desktop: a.desktop,
    }
}

fn to_access(g: GrantFlags) -> Access {
    Access {
        write: g.write,
        read_media: g.read_media,
        allow_generation: g.allow_generation,
        allow_director: g.allow_director,
        allow_copy: g.allow_copy,
        desktop: g.desktop,
    }
}

fn requires_idle_canvas(op: &Operation) -> bool {
    !matches!(op.permission(), Permission::Read | Permission::Media)
        && !matches!(
            op,
            Operation::DirectorHistory(_)
                | Operation::DirectorGenerationPlan(_)
                | Operation::DirectorThread(_)
                | Operation::DirectorCurrent(_)
                | Operation::TextGenerationStatus(_)
                | Operation::DirectorStop(_)
        )
}

struct BridgeHostAdapter<'a> {
    studio: &'a mut Studio,
}

impl HostFeedback for BridgeHostAdapter<'_> {
    fn emit(&mut self, event: HostEvent) {
        if matches!(event, HostEvent::ClearHints) {
            self.studio.shell.clear_hints();
        }
    }
}

impl McpHost for BridgeHostAdapter<'_> {
    fn bridge_state_mut(&mut self) -> &mut BridgeState {
        &mut self.studio.bridge.state
    }

    fn copy_library_available(&self) -> bool {
        self.studio.session.copy_library.is_some()
    }

    fn on_bridge_event(&mut self, event: BridgeEvent) {
        if let BridgeEvent::MenuChanged(open) = event {
            self.studio.bridge.menu = open;
        }
    }
}

impl Studio {
    fn synced_bridge_state(&self) -> BridgeState {
        let mut state = self.bridge.state;
        state.menu = self.bridge.menu;
        state.live = self.bridge.inbox.is_some();
        state.from_cli = self.bridge.from_cli;
        state
    }

    fn sync_bridge_state(&mut self) {
        let synced = self.synced_bridge_state();
        self.bridge.state = synced;
    }

    pub(super) fn start_remote(&mut self) {
        let Some(options) = self.bridge.startup.take() else {
            return;
        };
        self.session.copy_library = options.copy_library;
        self.bridge.from_cli = true;
        self.sync_bridge_state();
        let flags = from_access(options.access);
        let mut adapter = BridgeHostAdapter { studio: self };
        apply_cli_grants(&mut adapter, flags);
        let access = to_access(self.bridge.state.grants);
        let (endpoint, rx) = Endpoint::new(access, self.session.wake.clone());
        let wake = self.session.wake.clone();
        self.bridge.inbox = Some(rx);
        self.sync_bridge_state();
        std::thread::spawn(move || {
            if let Err(e) = paida_service::serve(endpoint, options.http) {
                eprintln!("MCP · {e}");
            }
            if let Some(w) = wake {
                w()
            }
        });
    }

    pub(super) fn toggle_bridge(&mut self) {
        if self.bridge.from_cli {
            return;
        }
        if self.bridge.local.take().is_some() {
            self.bridge.inbox = None;
            self.sync_bridge_state();
            let mut adapter = BridgeHostAdapter { studio: self };
            mark_live_closed(&mut adapter);
            self.session.jobs.note("本机 MCP 连接已关闭");
            return;
        }
        if self.session.storage.project.is_none() {
            self.session.jobs.note("请先打开项目");
            return;
        }
        self.sync_bridge_state();
        let grants = {
            let mut adapter = BridgeHostAdapter { studio: self };
            prepare_live_open(&mut adapter)
        };
        let Some(grants) = grants else {
            return;
        };
        let (endpoint, rx) = Endpoint::new(to_access(grants), self.session.wake.clone());
        match LocalLink::open(endpoint) {
            Ok(live) => {
                self.bridge.local = Some(live);
                self.bridge.inbox = Some(rx);
                self.sync_bridge_state();
                let mut adapter = BridgeHostAdapter { studio: self };
                mark_live_opened(&mut adapter);
            }
            Err(e) => self.session.jobs.note(format!("无法打开本机连接 · {e}")),
        }
    }

    pub(super) fn toggle_bridge_grant(&mut self, grant: Grant) {
        self.sync_bridge_state();
        let mut adapter = BridgeHostAdapter { studio: self };
        toggle_grant(&mut adapter, grant);
    }

    pub(super) fn set_bridge_menu(&mut self, open: bool) {
        self.sync_bridge_state();
        let mut adapter = BridgeHostAdapter { studio: self };
        set_menu(&mut adapter, open);
    }

    pub(super) fn drain_bridge(&mut self, tx: &mut Tx) -> bool {
        if self.bridge.inbox.is_none() {
            return false;
        }
        let mut changed = false;
        for _ in 0..5 {
            let result = self.bridge.inbox.as_ref().unwrap().try_recv();
            match result {
                Ok(env) => {
                    let edit = requires_idle_canvas(env.operation());
                    if edit
                        && (self.shell.blocking()
                            || self.editor_blocking()
                            || self.gen_ui.visible()
                            || self.recut.is_some()
                            || self.tasks_menu
                            || self.lab.expanded
                            || self.moving_nodes()
                            || self.lab.navigating()
                            || self.editor.wire.is_some()
                            || self.draft.input.focused
                            || self.text_card_busy())
                    {
                        env.reject("正在进行手动操作，完成后请重新读取画布");
                        continue;
                    }
                    env.respond(|request| self.commit_command(request));
                    changed |= edit;
                }
                Err(TryRecvError::Empty) => return changed,
                Err(TryRecvError::Disconnected) => {
                    self.bridge.inbox = None;
                    self.bridge.local = None;
                    self.sync_bridge_state();
                    let mut adapter = BridgeHostAdapter { studio: self };
                    mark_live_closed(&mut adapter);
                    if self.bridge.from_cli {
                        tx.request_quit();
                    } else {
                        self.session.jobs.note("本机 MCP 服务已结束");
                    }
                    return true;
                }
            }
        }
        tx.wake_after(Duration::ZERO);
        changed
    }

    pub(super) fn external_player(&mut self, p: paida_service::Player) -> paida_service::Output {
        use PlayerAction::*;
        let active = self.deck.active();
        let node = p.node_id.or(active.map(|t| t.node));
        let target = node.and_then(|id| {
            let roll = &self.board.get(id)?.roll;
            let clip = if let Some(t) = p.take_id {
                roll.clip(t)
            } else if let Some(t) = active.filter(|t| t.node == id) {
                roll.clip(t.take)
            } else {
                roll.main()
            }?;
            Some(Target {
                node: id,
                take: clip.id,
            })
        });
        match p.action {
            Status => {}
            Stop => {
                self.deck.stop();
                self.reconcile();
            }
            CloseCompare => {
                self.compare = None;
                self.compare_reference = None;
                self.compare_grid = false;
                self.deck.stop();
                self.reconcile();
            }
            Collapse => self.deck.collapse(),
            action => {
                let t = target.ok_or("找不到此视频候选")?;
                match action {
                    Preview => {
                        self.deck.stop();
                        self.deck.hover(t, self.now());
                        self.deck.clock(self.now() + 166);
                        self.reconcile();
                    }
                    Play => {
                        if active != Some(t) || self.deck.mode() != Mode::Playing {
                            self.play(t);
                        }
                    }
                    Pause => {
                        self.deck.pause(t);
                        self.reconcile();
                    }
                    Seek => {
                        let at = p
                            .seconds
                            .filter(|v| v.is_finite() && *v >= 0.)
                            .ok_or("请指定有效播放位置")?;
                        let duration = self
                            .board
                            .get(t.node)
                            .unwrap()
                            .roll
                            .clip(t.take)
                            .unwrap()
                            .duration;
                        self.deck.pause(t);
                        self.reconcile();
                        self.seek_media(t, at.min(duration), false);
                    }
                    NextFrame => self.single_step(t, 1),
                    PreviousFrame => self.single_step(t, -1),
                    ToggleMute => {
                        self.deck.silence(t);
                        self.reconcile();
                    }
                    Expand => {
                        self.deck.enlarge(t);
                        self.reconcile();
                    }
                    Compare => {
                        let roll = &self.board.get(t.node).unwrap().roll;
                        if roll.len() < 2 {
                            return Err("需要至少两条候选".into());
                        }
                        let index = roll
                            .iter()
                            .filter(|c| Some(*c) != roll.main())
                            .position(|c| c.id == t.take)
                            .unwrap_or(0);
                        self.start_comparison(t.node, index);
                    }
                    Retry => self.retry(t),
                    _ => unreachable!(),
                }
            }
        }
        let status = json!({
            "revision":self.session.revision,
            "node_id":self.deck.active().map(|v|v.node),
            "take_id":self.deck.active().map(|v|v.take),
            "position":self.shown_time(),
            "mode":format!("{:?}",self.deck.mode()),
            "muted":self.deck.muted(),
            "expanded":self.deck.expanded(),
            "comparing":self.compare.is_some(),
        });
        #[cfg(any(target_os = "linux", test))]
        let status = self.linux_start_status(status);
        Ok(status)
    }
}

pub(super) fn menu(s: &Studio, w: f32, h: f32, root: El) -> El {
    use super::controls::glyph;
    use rune::row;
    let live = s.bridge.inbox.is_some();
    let accent = if live { tone::BLUE } else { tone::LESS };
    let header_y = if s.shell.enabled {
        tone::metrics::TITLE_BAR + tone::space::MD - 2.
    } else {
        21.
    };
    if s.shell.enabled && w < tone::metrics::CANVAS_HEADER_COMPACT {
        use paida_ui::controls::{Style, tool};
        let mut page = root;
        for (i, (key, drawing, title, selected)) in [
            ("tasks-menu", "task", "任务中心", s.tasks_menu),
            ("service-settings", "star", "生成服务", false),
            ("mcp-menu", "link", "MCP 本机连接", s.bridge.menu || live),
        ]
        .into_iter()
        .enumerate()
        {
            page = page.child(
                tool(
                    key,
                    drawing,
                    title,
                    tone::metrics::HIT,
                    tone::metrics::HIT,
                    if selected {
                        Style::Selected
                    } else {
                        Style::Plain
                    },
                    move |s: &mut Studio, tx| {
                        if i == 0 {
                            s.toggle_task_menu();
                        } else {
                            s.tasks_menu = false;
                            s.tasks_filter_node = None;
                            if i == 1 {
                                s.configure();
                            } else {
                                s.set_bridge_menu(!s.bridge.menu);
                            }
                        }
                        tx.instant();
                    },
                )
                .absolute(
                    w - tone::metrics::CANVAS_ACTIONS_COMPACT + i as f32 * tone::metrics::ROW,
                    header_y,
                ),
            );
        }
        return page;
    }
    let drama = s.drama_canvas();
    let height = if drama {
        tone::metrics::ROW
    } else {
        tone::metrics::HIT
    };
    let corner = if drama {
        tone::radius::ELEMENT
    } else {
        height * 0.5
    };
    let surface = if drama { tone::drama::BAR } else { tone::PANEL };
    let stroke = if drama {
        tone::drama::BAR_EDGE
    } else {
        tone::EDGE
    };
    let root = root
        .child(super::tasks::menu_button(
            s,
            w - tone::metrics::TASKS_RIGHT,
            header_y,
        ))
        .child(
            row()
                .key("service-settings")
                .label("生成服务")
                .button_role()
                .absolute(w - 263., header_y)
                .size(105., height)
                .gap(6.)
                .center()
                .fill(c(surface))
                .border(1., c(stroke))
                .hover(c(tone::TOOL.hover))
                .press(c(tone::ROW.pressed))
                .radius(corner)
                .cursor(Cursor::Pointer)
                .child(glyph(
                    "star",
                    tone::font::SECTION,
                    if drama { tone::INK } else { tone::BLUE },
                ))
                .child(label(
                    "生成服务",
                    tone::font::BODY,
                    if drama { tone::INK } else { tone::SECONDARY },
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.tasks_menu = false;
                    s.tasks_filter_node = None;
                    s.configure();
                    tx.instant();
                }),
        )
        .child(
            row()
                .key("mcp-menu")
                .label("MCP 本机连接")
                .button_role()
                .absolute(w - 150., header_y)
                .size(82., height)
                .center()
                .gap(7.)
                .fill(if live {
                    c(tone::SUCCESS_BG)
                } else {
                    c(surface)
                })
                .border(1., if live { c(tone::OUTLINE) } else { c(stroke) })
                .hover(c(tone::TOOL.hover))
                .press(c(tone::ROW.pressed))
                .radius(corner)
                .cursor(Cursor::Pointer)
                .child(glyph("link", 16., accent))
                .child(label("MCP", 12., accent))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.tasks_menu = false;
                    s.tasks_filter_node = None;
                    let open = !s.bridge.menu;
                    s.set_bridge_menu(open);
                    tx.instant();
                }),
        );
    if s.shell.enabled {
        return root;
    }
    overlay(s, w, h, header_y, root)
}

/// Draw the dismiss surface above all sibling panels, including the assistant.
pub(super) fn overlay(s: &Studio, w: f32, h: f32, header_y: f32, mut root: El) -> El {
    use super::controls::shell;
    let state = s.synced_bridge_state();
    let live = state.live;
    let right = s.editor.viewport.get()[0].min(w);
    if s.tasks_menu {
        return super::tasks::overlay(s, w, h, header_y, right, root);
    }
    if !state.menu {
        return root;
    }
    root = root.child(
        super::shell::scrim(w, h)
            .fill(c(tone::SHADE).alpha(0.20))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                s.set_bridge_menu(false);
                tx.instant();
            }),
    );
    let has_link = s.bridge.local.is_some();
    let rect = panel_rect(Size::new(right, h), header_y, &state, has_link);
    let mut panel = shell()
        .key("bridge-settings")
        .role("dialog")
        .label("MCP 本机连接")
        .modal(true, |s: &mut Studio| s.set_bridge_menu(false))
        .hit()
        .on_wheel(|_: &mut Studio, _, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .size(rect.width, rect.height)
        .absolute(rect.x, rect.y)
        .child(label("MCP 本机连接", 16., tone::INK).absolute(20., 16.))
        .child(
            controls::icon("mcp-close", "close", "收起", false, |s, _| {
                s.set_bridge_menu(false)
            })
            .absolute(296., 9.),
        )
        .child(
            label(
                if live {
                    "连接仅可操作当前项目，关闭后失效"
                } else {
                    "只绑定当前项目，默认仅查看画布结构"
                },
                12.,
                tone::LESS,
            )
            .absolute(20., 46.),
        );
    let copy_lib_ok = s.session.copy_library.is_some();
    for (i, row) in state.rows(copy_lib_ok).into_iter().enumerate() {
        let key = format!("mcp-right-{i}");
        let grant = row.grant;
        let line = paida_ui::controls::switch(
            key.clone(),
            row.label,
            [ROW_WIDTH, ROW_HEIGHT],
            row.on,
            row.enabled,
            move |s: &mut Studio, _| s.toggle_bridge_grant(grant),
        )
        .absolute(ROW_X, row_y(i))
        .child(label(row.label, tone::font::BODY, tone::INK).absolute(6., 9.));
        let line = if row.enabled {
            line.hover(c(tone::ROW.hover))
        } else {
            line
        };
        panel = panel.child(paida_ui::hint::<Studio>(line, &key, row.tooltip));
    }
    if let Some(link) = &s.bridge.local {
        panel = panel.child(label(&link.url, 12., tone::BLUE).absolute(20., 268.));
        if let Some(note) = state.footer_note() {
            panel = panel.child(label(note, tone::font::MICRO, tone::LESS).absolute(20., 288.));
        }
        for (i, name) in ["复制地址", "复制令牌"].into_iter().enumerate() {
            panel = panel.child(
                el().key(format!("mcp-copy-{i}"))
                    .button_role()
                    .label(name)
                    .absolute(18. + 96. * i as f32, 310.)
                    .size(89., 36.)
                    .center()
                    .radius(10.)
                    .fill(c(tone::EDGE))
                    .hover(c(tone::ROW.hover))
                    .cursor(Cursor::Pointer)
                    .child(label(name, 13., tone::INK))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        if let Some(l) = &s.bridge.local {
                            tx.copy(if i == 0 { l.url.as_str() } else { l.token() }.to_owned());
                            s.session.jobs.note("已复制，请勿分享给不受信任的客户端");
                        }
                    }),
            );
        }
        panel = panel.child(
            button("mcp-off", "关闭连接", 102., Studio::toggle_bridge)
                .fill(c(tone::DANGER_BG))
                .absolute(218., 312.),
        );
    } else if state.from_cli {
        panel = panel.child(
            label("命令行连接 · 退出窗口后停止服务", 12., tone::SECONDARY).absolute(20., 276.),
        );
        if let Some(note) = state.footer_note() {
            panel = panel.child(label(note, tone::font::MICRO, tone::LESS).absolute(20., 298.));
        }
    } else {
        if let Some(note) = state.footer_note() {
            panel = panel.child(label(note, tone::font::MICRO, tone::LESS).absolute(20., 268.));
        }
        panel = panel.child(
            el().key("mcp-enable")
                .button_role()
                .label("开启本机 MCP 服务")
                .size(300., 36.)
                .absolute(20., 290.)
                .center()
                .radius(11.)
                .fill(c(tone::BLUE))
                .hover(c(tone::LINK))
                .cursor(Cursor::Pointer)
                .child(label("开启本机连接", 14., tone::ON_PRIMARY))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.toggle_bridge();
                    tx.instant();
                }),
        );
    }
    root.child(panel)
}
