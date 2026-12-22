//! The desktop owns its Session on the event loop. External commands arrive
//! here through a bounded inbox. No transport thread touches a Rune object.
use super::*;
use paida_service::{
    Access, Endpoint, Envelope, LocalLink, Operation, Options, Permission, PlayerAction, dispatch,
};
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
                        && (self.gen_ui.visible()
                            || self.lab.expanded
                            || self.moving_nodes()
                            || self.lab.navigating()
                            || self.editor.wire.is_some()
                            || self.draft.input.focused)
                    {
                        env.reject("正在进行手动操作，完成后请重新读取画布");
                        continue;
                    }
                    env.respond(|request| self.external(request));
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
    fn external(&mut self, request: dispatch::Request) -> paida_service::Output {
        self.sync_text();
        if request
            .expected
            .is_some_and(|rev| rev != self.session.revision)
        {
            return Err("项目已变化，请重新读画布".into());
        }
        if let Operation::Player(params) = request.operation {
            return self.external_player(params);
        }
        let changed = matches!(
            request.operation,
            Operation::Select(_)
                | Operation::Undo(_)
                | Operation::Redo(_)
                | Operation::Choose(_)
                | Operation::Delete(_)
                | Operation::Text(_)
                | Operation::Batch(_)
                | Operation::Create(_)
                | Operation::Duplicate(_)
        );
        let stop = matches!(
            request.operation,
            Operation::Choose(_) | Operation::Redo(_) | Operation::Undo(_)
        );
        let before = self.session.revision;
        let result = dispatch::execute(&mut self.session, request)?;
        if stop {
            self.deck.stop();
            self.reconcile();
            self.compare = None;
        }
        if changed {
            self.after_edit();
            if self
                .compare
                .is_some_and(|(n, _)| self.board.get(n).is_none())
            {
                self.compare = None;
            }
        }
        if self.session.revision != before {
            self.release_outside_view();
        }
        Ok(result)
    }
    fn external_player(&mut self, p: paida_service::Player) -> paida_service::Output {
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
        Ok(
            json!({"revision":self.session.revision,"node_id":self.deck.active().map(|v|v.node),
            "take_id":self.deck.active().map(|v|v.take),"position":self.shown_time(),
            "mode":format!("{:?}",self.deck.mode()),"muted":self.deck.muted(),"expanded":self.deck.expanded(),
            "comparing":self.compare.is_some()}),
        )
    }
}

pub(super) fn menu(s: &Studio, w: f32, h: f32, root: El) -> El {
    use super::controls::{glyph, shell};
    use rune::row;
    let live = s.bridge.inbox.is_some();
    let accent = if live { surface::MINT } else { 0xadb3bb };
    let mut root = root
        .child(
            row()
                .key("service-settings")
                .label("生成服务")
                .role("button")
                .absolute(w - 350., 21.)
                .size(105., 32.)
                .gap(6.)
                .center()
                .fill(c(0x1b1d21))
                .border(1., c(0x35383c))
                .hover(c(0x32413b))
                .radius(16.)
                .cursor(Cursor::Pointer)
                .child(glyph("star", 15., surface::MINT))
                .child(label("生成服务", 13., 0xe0e4e6))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.configure();
                    tx.instant();
                }),
        )
        .child(
            row()
                .key("mcp-menu")
                .label("MCP 本机连接")
                .role("button")
                .absolute(w - 235., 21.)
                .size(82., 32.)
                .center()
                .gap(7.)
                .fill(if live { c(0x203b35) } else { c(0x1b1d21) })
                .border(1., if live { c(0x39695d) } else { c(0x35383c) })
                .hover(c(0x32413b))
                .radius(16.)
                .cursor(Cursor::Pointer)
                .child(glyph("link", 16., accent))
                .child(label("MCP", 12., accent))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.bridge.menu = !s.bridge.menu;
                    tx.instant();
                }),
        );
    if !s.bridge.menu {
        return root;
    }
    root = root.child(
        el().size(w, h)
            .absolute(0., 0.)
            .fill(Color::BLACK.alpha(0.20))
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                s.bridge.menu = false;
                tx.instant();
            }),
    );
    let mut panel = shell()
        .key("bridge-settings")
        .hit()
        .size(340., if live { 314. } else { 275. })
        .absolute(w - 360., 64.)
        .child(label("MCP 本机连接", 16., 0xf4f6f8).absolute(20., 16.))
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
                0xa0a6ac,
            )
            .absolute(20., 48.),
        );
    let access = s.bridge.access;
    for (i, (name, on)) in [
        ("允许修改画布", access.write),
        ("允许读取素材", access.read_media),
        ("允许外部生成与传图", access.allow_generation),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("mcp-right-{i}");
        let blocked = live || i == 2 && !access.write;
        let mut line = row()
            .key(key)
            .label(name)
            .role("button")
            .radius(8.)
            .size(310., 39.)
            .absolute(15., 79. + i as f32 * 40.)
            .items_center()
            .px(6.)
            .child(label(name, 13., if blocked { 0x8d979c } else { 0xedf1f5 }))
            .child(
                el().absolute(267., 10.)
                    .size(34., 19.)
                    .radius(10.)
                    .fill(c(if on { surface::MINT } else { 0x40454b }))
                    .child(
                        el().size(13., 13.)
                            .radius(7.)
                            .absolute(if on { 18. } else { 3. }, 3.)
                            .fill(c(if on { 0x14362e } else { 0xb8bec3 })),
                    ),
            );
        if !blocked {
            line = line.cursor(Cursor::Pointer).hover(c(0x2f3339)).on_press(
                move |s: &mut Studio, tx: &mut Tx| {
                    let flags = &mut s.bridge.access;
                    match i {
                        0 => {
                            flags.write = !flags.write;
                            if !flags.write {
                                flags.allow_generation = false;
                            }
                        }
                        1 => flags.read_media = !flags.read_media,
                        _ => flags.allow_generation = !flags.allow_generation,
                    }
                    tx.instant();
                },
            );
        }
        panel = panel.child(line);
    }
    if let Some(link) = &s.bridge.local {
        panel = panel.child(label(&link.url, 12., surface::MINT).absolute(20., 210.));
        for (i, name) in ["复制地址", "复制令牌"].into_iter().enumerate() {
            panel = panel.child(
                el().key(format!("mcp-copy-{i}"))
                    .role("button")
                    .label(name)
                    .absolute(18. + 96. * i as f32, 253.)
                    .size(89., 37.)
                    .center()
                    .radius(10.)
                    .fill(c(0x34383d))
                    .hover(c(0x3c454b))
                    .cursor(Cursor::Pointer)
                    .child(label(name, 13., 0xededee))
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
                .fill(c(0x53373d))
                .absolute(218., 256.),
        );
    } else if s.bridge.from_cli {
        panel = panel
            .child(label("命令行连接 · 退出窗口后停止服务", 12., 0xc5ccc9).absolute(20., 226.));
    } else {
        panel = panel.child(
            el().key("mcp-enable")
                .role("button")
                .label("开启本机 MCP 服务")
                .size(300., 38.)
                .absolute(20., 215.)
                .center()
                .radius(11.)
                .fill(c(surface::MINT))
                .hover(c(0x74d2bb))
                .cursor(Cursor::Pointer)
                .child(label("开启本机连接", 14., 0x14332b))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.toggle_bridge();
                    tx.instant();
                }),
        );
    }
    root.child(panel)
}
