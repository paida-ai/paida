//! The desktop owns its Session on the event loop. External commands arrive
//! here through a bounded inbox. No transport thread touches a Rune object.
use super::*;
use paida_service::{Access, Endpoint, Envelope, LocalLink, Options, Permission, PlayerAction};
use serde_json::json;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct Bridge {
    pub menu: bool,
    pub access: Access,
    pub startup: Option<Options>,
    pub local: Option<LocalLink>,
    pub inbox: Option<Receiver<Envelope>>,
    pub from_cli: bool,
}
impl Studio {
    pub(super) fn start_remote(&mut self) {
        let Some(options) = self.bridge.startup.take() else {
            return;
        };
        self.session.copy_library = options.copy_library;
        self.bridge.access = options.access;
        self.bridge.from_cli = true;
        let (endpoint, rx) = Endpoint::new(options.access, self.session.wake.clone());
        let wake = self.session.wake.clone();
        self.bridge.inbox = Some(rx);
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
            self.session.jobs.note("本机 MCP 连接已关闭");
            return;
        }
        if self.session.storage.project.is_none() {
            self.session.jobs.note("请先打开项目");
            return;
        }
        self.bridge.access.desktop = true;
        let (endpoint, rx) = Endpoint::new(self.bridge.access, self.session.wake.clone());
        match LocalLink::open(endpoint) {
            Ok(live) => {
                self.bridge.local = Some(live);
                self.bridge.inbox = Some(rx);
            }
            Err(e) => self.session.jobs.note(format!("无法打开本机连接 · {e}")),
        }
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
                    let edit = !matches!(
                        env.operation().permission(),
                        Permission::Read | Permission::Media
                    );
                    if edit
                        && (self.shell.blocking()
                            || self.editor_blocking()
                            || self.gen_ui.visible()
                            || self.tasks_menu
                            || self.lab.expanded
                            || self.moving_nodes()
                            || self.lab.navigating()
                            || self.editor.wire.is_some()
                            || self.draft.input.focused)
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
                    if self.bridge.from_cli {
                        tx.quit();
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
                        self.compare = Some((t.node, index));
                        self.deck.stop();
                        self.reconcile();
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
    let root = root
        .child(super::tasks::menu_button(s, w - 271., header_y))
        .child(
            row()
                .key("service-settings")
                .label("生成服务")
                .button_role()
                .absolute(w - 263., header_y)
                .size(105., 32.)
                .gap(6.)
                .center()
                .fill(c(tone::PANEL))
                .border(1., c(tone::EDGE))
                .hover(c(tone::ACCENT_ACTIVE))
                .radius(16.)
                .cursor(Cursor::Pointer)
                .child(glyph("star", 15., tone::BLUE))
                .child(label("生成服务", 13., tone::SECONDARY))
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
                .size(82., 32.)
                .center()
                .gap(7.)
                .fill(if live {
                    c(tone::SUCCESS_BG)
                } else {
                    c(tone::PANEL)
                })
                .border(
                    1.,
                    if live {
                        c(tone::OUTLINE)
                    } else {
                        c(tone::EDGE)
                    },
                )
                .hover(c(tone::ACCENT_ACTIVE))
                .radius(16.)
                .cursor(Cursor::Pointer)
                .child(glyph("link", 16., accent))
                .child(label("MCP", 12., accent))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.tasks_menu = false;
                    s.tasks_filter_node = None;
                    s.bridge.menu = !s.bridge.menu;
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
    let live = s.bridge.inbox.is_some();
    if s.tasks_menu {
        return super::tasks::overlay(s, w, h, header_y, root);
    }
    if !s.bridge.menu {
        return root;
    }
    root = root.child(
        super::shell::scrim(w, h)
            .fill(c(tone::SHADE).alpha(0.20))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                s.bridge.menu = false;
                tx.instant();
            }),
    );
    let mut panel = shell()
        .key("bridge-settings")
        .role("dialog")
        .label("MCP 本机连接")
        .modal(true, |s: &mut Studio| s.bridge.menu = false)
        .hit()
        .size(340., if live { 354. } else { 315. })
        .absolute(w - 360., header_y + 43.)
        .child(label("MCP 本机连接", 16., tone::INK).absolute(20., 16.))
        .child(
            controls::icon("mcp-close", "close", "收起", false, |s, _| {
                s.bridge.menu = false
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
            .absolute(20., 48.),
        );
    let access = s.bridge.access;
    for (i, (name, on)) in [
        ("允许修改画布", access.write),
        ("允许读取素材", access.read_media),
        ("允许外部生成与传图", access.allow_generation),
        ("允许复制到本机项目库", access.allow_copy),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("mcp-right-{i}");
        let blocked = live
            || (i == 2 && !access.write)
            || (i == 3 && !(access.write && access.read_media && s.session.copy_library.is_some()));
        let line = paida_ui::controls::switch(
            key,
            name,
            [301., 39.],
            on,
            !blocked,
            move |s: &mut Studio, _| {
                let flags = &mut s.bridge.access;
                match i {
                    0 => {
                        flags.write = !flags.write;
                        if !flags.write {
                            flags.allow_generation = false;
                            flags.allow_copy = false;
                        }
                    }
                    1 => {
                        flags.read_media = !flags.read_media;
                        if !flags.read_media {
                            flags.allow_copy = false;
                        }
                    }
                    2 => flags.allow_generation = !flags.allow_generation,
                    _ => flags.allow_copy = !flags.allow_copy,
                }
            },
        )
        .absolute(15., 79. + i as f32 * 40.)
        .child(label(name, tone::font::BODY, tone::INK).absolute(6., 10.));
        panel = panel.child(if blocked {
            line
        } else {
            line.hover(c(tone::ROW.hover))
        });
    }
    if let Some(link) = &s.bridge.local {
        panel = panel.child(label(&link.url, 12., tone::BLUE).absolute(20., 250.));
        for (i, name) in ["复制地址", "复制令牌"].into_iter().enumerate() {
            panel = panel.child(
                el().key(format!("mcp-copy-{i}"))
                    .button_role()
                    .label(name)
                    .absolute(18. + 96. * i as f32, 293.)
                    .size(89., 37.)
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
                .absolute(218., 296.),
        );
    } else if s.bridge.from_cli {
        panel = panel.child(
            label("命令行连接 · 退出窗口后停止服务", 12., tone::SECONDARY).absolute(20., 266.),
        );
    } else {
        panel = panel.child(
            el().key("mcp-enable")
                .button_role()
                .label("开启本机 MCP 服务")
                .size(300., 38.)
                .absolute(20., 255.)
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
