//! Explicit MCP bridge grant state, dependency interlocks, popover layout,
//! and object-safe host boundary. Zero dependency on apps, core, service,
//! Rune, or sibling feature crates.
#![forbid(unsafe_code)]

use paida_kernel::{HostEvent, HostFeedback, Rect, Size};

pub const PANEL_WIDTH: f32 = 340.;
pub const PANEL_MARGIN: f32 = 12.;
pub const HEADER_OFFSET: f32 = 43.;
pub const ROW_START_Y: f32 = 74.;
pub const ROW_STRIDE: f32 = 38.;
pub const ROW_HEIGHT: f32 = 36.;
pub const ROW_WIDTH: f32 = 301.;
pub const ROW_X: f32 = 15.;

/// Individual operator-controlled MCP capability switches shown in the bridge popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Grant {
    Write,
    ReadMedia,
    Generation,
    Director,
    CopyProject,
}

impl Grant {
    pub const ALL: [Self; 5] = [
        Self::Write,
        Self::ReadMedia,
        Self::Generation,
        Self::Director,
        Self::CopyProject,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Write => "允许修改画布",
            Self::ReadMedia => "允许读取素材",
            Self::Generation => "允许外部生成与传图",
            Self::Director => "允许导演对话与文本生成",
            Self::CopyProject => "允许复制到本机项目库",
        }
    }

    pub const fn enabled_in(self, flags: GrantFlags) -> bool {
        match self {
            Self::Write => flags.write,
            Self::ReadMedia => flags.read_media,
            Self::Generation => flags.allow_generation,
            Self::Director => flags.allow_director,
            Self::CopyProject => flags.allow_copy,
        }
    }
}

/// Mirror of service access grants owned by the desktop bridge UI.
/// Every privileged capability defaults to `false` and implies nothing silently.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GrantFlags {
    pub write: bool,
    pub read_media: bool,
    pub allow_generation: bool,
    pub allow_director: bool,
    pub allow_copy: bool,
    pub desktop: bool,
}

impl GrantFlags {
    /// Clears any dependent flag whose explicit prerequisites are not satisfied.
    pub const fn normalized(self) -> Self {
        let allow_generation = self.write && self.allow_generation;
        let allow_director = allow_generation && self.allow_director;
        let allow_copy = self.write && self.read_media && self.allow_copy;
        Self {
            write: self.write,
            read_media: self.read_media,
            allow_generation,
            allow_director,
            allow_copy,
            desktop: self.desktop,
        }
    }

    pub fn is_valid(self) -> bool {
        self == self.normalized()
    }

    pub const fn can_enable(self, grant: Grant, copy_library_available: bool) -> bool {
        match grant {
            Grant::Write | Grant::ReadMedia => true,
            Grant::Generation => self.write,
            Grant::Director => self.write && self.allow_generation,
            Grant::CopyProject => self.write && self.read_media && copy_library_available,
        }
    }

    /// Toggles one grant while preserving all prerequisite interlocks.
    /// Returns `true` when the normalized flag set changed.
    pub fn toggle(&mut self, grant: Grant, copy_library_available: bool) -> bool {
        let before = *self;
        let next = self.normalized();
        let mut updated = next;
        match grant {
            Grant::Write => {
                updated.write = !next.write;
                if !updated.write {
                    updated.allow_generation = false;
                    updated.allow_director = false;
                    updated.allow_copy = false;
                }
            }
            Grant::ReadMedia => {
                updated.read_media = !next.read_media;
                if !updated.read_media {
                    updated.allow_copy = false;
                }
            }
            Grant::Generation => {
                if next.write {
                    updated.allow_generation = !next.allow_generation;
                    if !updated.allow_generation {
                        updated.allow_director = false;
                    }
                }
            }
            Grant::Director => {
                if next.write && next.allow_generation {
                    updated.allow_director = !next.allow_director;
                }
            }
            Grant::CopyProject => {
                if next.allow_copy || (next.write && next.read_media && copy_library_available) {
                    updated.allow_copy = !next.allow_copy;
                }
            }
        }
        *self = updated.normalized();
        *self != before
    }
}

/// View model for one switch row inside the MCP bridge popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrantRow {
    pub grant: Grant,
    pub label: &'static str,
    pub on: bool,
    pub enabled: bool,
    pub tooltip: &'static str,
}

/// Non-generic desktop bridge UI state owning grant interlocks and lock flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BridgeState {
    pub menu: bool,
    pub grants: GrantFlags,
    pub live: bool,
    pub from_cli: bool,
}

impl BridgeState {
    pub const fn locked(&self) -> bool {
        self.live || self.from_cli
    }

    pub fn rows(&self, copy_library_available: bool) -> [GrantRow; 5] {
        let locked = self.locked();
        let flags = self.grants.normalized();
        Grant::ALL.map(|grant| {
            let on = grant.enabled_in(flags);
            let enabled = !locked && (on || flags.can_enable(grant, copy_library_available));
            let tooltip = row_tooltip(grant, flags, locked, copy_library_available);
            GrantRow {
                grant,
                label: grant.label(),
                on,
                enabled,
                tooltip,
            }
        })
    }

    pub const fn footer_note(&self) -> Option<&'static str> {
        if self.grants.allow_director && !self.grants.read_media {
            Some("导演含图另需开启读取素材")
        } else {
            None
        }
    }

    pub const fn panel_height(&self, has_local_link: bool) -> f32 {
        if has_local_link {
            366.
        } else if self.from_cli {
            328.
        } else {
            342.
        }
    }
}

const fn row_tooltip(
    grant: Grant,
    flags: GrantFlags,
    locked: bool,
    copy_library_available: bool,
) -> &'static str {
    if locked {
        return "请先关闭连接再修改权限";
    }
    match grant {
        Grant::Write => "允许创建、编辑、编组和撤销画布节点",
        Grant::ReadMedia => "允许分块读取项目媒体；导演附带参考图也需此项",
        Grant::Generation => {
            if flags.write {
                "允许调用生成服务与查询任务（提交仍需 confirm=true）"
            } else {
                "需先开启“允许修改画布”"
            }
        }
        Grant::Director => {
            if !flags.write || !flags.allow_generation {
                "需先开启“允许修改画布”与“允许外部生成与传图”"
            } else if !flags.read_media {
                "可对话和生成文本。附带参考图还需开启“允许读取素材”"
            } else {
                "允许生成文本、查看历史、发起对话、停止任务与确认提案"
            }
        }
        Grant::CopyProject => {
            if !flags.write || !flags.read_media {
                "需先开启“允许修改画布”与“允许读取素材”"
            } else if !copy_library_available {
                "尚未配置本机项目库目录"
            } else {
                "允许将当前项目复制到预授权的项目库"
            }
        }
    }
}

/// Vertical offset for switch row `index` (0..5) inside the popover panel.
pub const fn row_y(index: usize) -> f32 {
    ROW_START_Y + index as f32 * ROW_STRIDE
}

/// Clamps the bridge popover inside `viewport` so all 5 switches and controls
/// remain fully visible at both `1370x932` and `840x560`.
pub fn panel_rect(
    viewport: Size,
    header_y: f32,
    state: &BridgeState,
    has_local_link: bool,
) -> Rect {
    let h = state.panel_height(has_local_link);
    let max_x = (viewport.width - PANEL_WIDTH - PANEL_MARGIN).max(PANEL_MARGIN);
    let max_y = (viewport.height - h - PANEL_MARGIN).max(PANEL_MARGIN);
    let x = (viewport.width - (PANEL_WIDTH + 20.)).clamp(PANEL_MARGIN, max_x);
    let y = (header_y + HEADER_OFFSET).clamp(PANEL_MARGIN, max_y);
    Rect::new(x, y, PANEL_WIDTH, h)
}

/// Feature events emitted by bridge state transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeEvent {
    GrantsChanged(GrantFlags),
    MenuChanged(bool),
}

/// Object-safe host boundary implemented by the desktop shell adapter.
pub trait McpHost: HostFeedback {
    fn bridge_state_mut(&mut self) -> &mut BridgeState;
    fn copy_library_available(&self) -> bool;
    fn on_bridge_event(&mut self, event: BridgeEvent);
}

/// Toggles one grant through an object-safe [`McpHost`], rejecting edits while live or CLI-owned.
pub fn toggle_grant(host: &mut dyn McpHost, grant: Grant) -> bool {
    let copy_ok = host.copy_library_available();
    let (changed, next_flags) = {
        let state = host.bridge_state_mut();
        if state.locked() {
            return false;
        }
        let changed = state.grants.toggle(grant, copy_ok);
        (changed, state.grants)
    };
    if changed {
        host.emit(HostEvent::ClearHints);
        host.on_bridge_event(BridgeEvent::GrantsChanged(next_flags));
        host.emit(HostEvent::RequestRedraw);
    }
    changed
}

/// Updates popover visibility through an object-safe [`McpHost`].
pub fn set_menu(host: &mut dyn McpHost, open: bool) {
    let changed = {
        let state = host.bridge_state_mut();
        if state.menu == open {
            false
        } else {
            state.menu = open;
            true
        }
    };
    if changed {
        host.emit(HostEvent::ClearHints);
        host.on_bridge_event(BridgeEvent::MenuChanged(open));
        host.emit(HostEvent::RequestRedraw);
    }
}

/// Locks bridge state to operator-supplied CLI grants.
pub fn apply_cli_grants(host: &mut dyn McpHost, grants: GrantFlags) {
    let normalized = grants.normalized();
    {
        let state = host.bridge_state_mut();
        state.grants = normalized;
        state.from_cli = true;
        state.live = true;
    }
    host.on_bridge_event(BridgeEvent::GrantsChanged(normalized));
    host.emit(HostEvent::RequestRedraw);
}

/// Validates and normalizes grants before opening a live desktop MCP listener.
pub fn prepare_live_open(host: &mut dyn McpHost) -> Option<GrantFlags> {
    let state = host.bridge_state_mut();
    if state.locked() {
        return None;
    }
    state.grants.desktop = true;
    state.grants = state.grants.normalized();
    Some(state.grants)
}

pub fn mark_live_opened(host: &mut dyn McpHost) {
    host.bridge_state_mut().live = true;
    host.emit(HostEvent::RequestRedraw);
}

pub fn mark_live_closed(host: &mut dyn McpHost) {
    let state = host.bridge_state_mut();
    if !state.from_cli {
        state.live = false;
    }
    host.emit(HostEvent::RequestRedraw);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHost {
        state: BridgeState,
        copy_ok: bool,
        host_events: Vec<HostEvent>,
        bridge_events: Vec<BridgeEvent>,
    }

    impl Default for MockHost {
        fn default() -> Self {
            Self {
                state: BridgeState::default(),
                copy_ok: true,
                host_events: Vec::new(),
                bridge_events: Vec::new(),
            }
        }
    }

    impl HostFeedback for MockHost {
        fn emit(&mut self, event: HostEvent) {
            self.host_events.push(event);
        }
    }

    impl McpHost for MockHost {
        fn bridge_state_mut(&mut self) -> &mut BridgeState {
            &mut self.state
        }

        fn copy_library_available(&self) -> bool {
            self.copy_ok
        }

        fn on_bridge_event(&mut self, event: BridgeEvent) {
            self.bridge_events.push(event);
        }
    }

    #[test]
    fn defaults_disable_all_privileged_grants_and_enforce_interlocks() {
        let mut flags = GrantFlags::default();
        assert!(flags.is_valid());
        assert!(!flags.write);
        assert!(!flags.read_media);
        assert!(!flags.allow_generation);
        assert!(!flags.allow_director);
        assert!(!flags.allow_copy);
        assert!(!flags.desktop);

        // Cannot turn on generation, director, or copy without prerequisites.
        assert!(!flags.toggle(Grant::Generation, true));
        assert!(!flags.toggle(Grant::Director, true));
        assert!(!flags.toggle(Grant::CopyProject, true));

        // Write enables generation, not director yet.
        assert!(flags.toggle(Grant::Write, true));
        assert!(!flags.toggle(Grant::Director, true));
        assert!(!flags.toggle(Grant::CopyProject, true));

        // Generation enables director; media is not required for text-only director.
        assert!(flags.toggle(Grant::Generation, true));
        assert!(flags.toggle(Grant::Director, true));
        assert!(flags.allow_director && !flags.read_media);

        // Turning off read_media leaves director on, clears copy only.
        assert!(flags.toggle(Grant::ReadMedia, true));
        assert!(flags.toggle(Grant::CopyProject, true));
        assert!(flags.toggle(Grant::ReadMedia, true));
        assert!(!flags.allow_copy);
        assert!(flags.allow_director);

        // Turning off generation clears director.
        assert!(flags.toggle(Grant::Generation, true));
        assert!(!flags.allow_generation);
        assert!(!flags.allow_director);

        // Re-enable chain then turn off write -> clears all dependents.
        assert!(flags.toggle(Grant::Generation, true));
        assert!(flags.toggle(Grant::Director, true));
        assert!(flags.toggle(Grant::ReadMedia, true));
        assert!(flags.toggle(Grant::CopyProject, true));
        assert!(flags.toggle(Grant::Write, true));
        assert!(!flags.allow_generation);
        assert!(!flags.allow_director);
        assert!(!flags.allow_copy);
        assert!(flags.read_media);

        // Copy requires configured project library.
        assert!(flags.toggle(Grant::Write, false));
        assert!(!flags.toggle(Grant::CopyProject, false));
    }

    #[test]
    fn normalized_strips_impossible_flag_combinations() {
        let bad = GrantFlags {
            write: false,
            read_media: true,
            allow_generation: true,
            allow_director: true,
            allow_copy: true,
            desktop: true,
        };
        assert!(!bad.is_valid());
        let fixed = bad.normalized();
        assert!(fixed.is_valid());
        assert!(!fixed.allow_generation);
        assert!(!fixed.allow_director);
        assert!(!fixed.allow_copy);
        assert!(fixed.read_media);
        assert!(fixed.desktop);

        let missing_gen = GrantFlags {
            write: true,
            allow_generation: false,
            allow_director: true,
            ..Default::default()
        };
        assert!(!missing_gen.normalized().allow_director);
    }

    #[test]
    fn object_safe_host_locks_while_live_or_cli_owned() {
        let mut host = MockHost::default();
        assert!(toggle_grant(&mut host, Grant::Write));
        assert!(toggle_grant(&mut host, Grant::Generation));
        assert!(toggle_grant(&mut host, Grant::Director));
        assert_eq!(host.state.footer_note(), Some("导演含图另需开启读取素材"));

        let opened = prepare_live_open(&mut host).unwrap();
        assert!(opened.desktop && opened.allow_director && opened.is_valid());
        mark_live_opened(&mut host);

        assert!(!toggle_grant(&mut host, Grant::Director));
        assert!(host.state.rows(true).iter().all(|r| !r.enabled));
        assert!(prepare_live_open(&mut host).is_none());

        mark_live_closed(&mut host);
        assert!(toggle_grant(&mut host, Grant::Director));
        assert!(!host.state.grants.allow_director);

        apply_cli_grants(
            &mut host,
            GrantFlags {
                write: true,
                allow_director: true,
                ..Default::default()
            },
        );
        assert!(host.state.from_cli && host.state.locked());
        assert!(!host.state.grants.allow_director);
        assert!(!toggle_grant(&mut host, Grant::Write));

        set_menu(&mut host, true);
        assert!(host.state.menu);
        assert!(host.bridge_events.contains(&BridgeEvent::MenuChanged(true)));
    }

    #[test]
    fn popover_fits_within_1370x932_and_840x560_for_all_states() {
        for (w, h) in [(1370., 932.), (840., 560.)] {
            for header_y in [21., 58.] {
                for (live, from_cli, has_link) in [
                    (false, false, false),
                    (true, false, true),
                    (true, true, false),
                ] {
                    let state = BridgeState {
                        menu: true,
                        grants: GrantFlags {
                            write: true,
                            allow_generation: true,
                            allow_director: true,
                            ..Default::default()
                        },
                        live,
                        from_cli,
                    };
                    let rect = panel_rect(Size::new(w, h), header_y, &state, has_link);
                    assert!(rect.x >= PANEL_MARGIN);
                    assert!(rect.y >= PANEL_MARGIN);
                    assert!(rect.right() <= w - PANEL_MARGIN);
                    assert!(rect.bottom() <= h - PANEL_MARGIN);
                    let last_row_bottom = row_y(4) + ROW_HEIGHT;
                    assert!(last_row_bottom < rect.height - 56.);
                }
            }
        }
    }
}
