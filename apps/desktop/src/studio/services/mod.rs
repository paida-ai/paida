//! Local-only settings, standalone Creation workspace, and explicit consent.
//! Neither the configuration store nor editable credentials are reachable from dispatch::Operation.
use super::controls::{glyph, icon};
use super::*;
use paida_feature_settings::{PluginPreview, SettingsEffect, SettingsEvent};
use paida_generation::{
    Capability, CatalogProbe, Catalogue, Driver, GenError, ModelEntry, Profile, ProviderKind,
};
use rune::{TextEdit, row, text_input};
use std::sync::mpsc::{self, Receiver, TryRecvError};

mod creation;
mod director_generation;
mod discovery;
pub(super) use director_generation::generation_view;
pub(in crate::studio) use director_generation::{generation_destination, generation_sources};
mod form;
mod media_limits;
mod media_options;
#[cfg(test)]
mod media_tests;
mod settings;
mod settings_exit;
pub(in crate::studio) mod shot_ui;
mod submit;
mod submit_sources;
mod submit_view;
mod widgets;

pub(in crate::studio) use creation::HistoryStatus;
use form::{ApiFormat, Auth, Field, Form};
pub(in crate::studio) use media_options::{MediaConstraints, MediaTuple};
use settings::autosave::{PendingAfterSave, SavingMeta};
use settings::toast::{ToastKind, ToastQueue, ToastRetry};
pub(super) use settings::{
    providers_pane, settings_modal_overlay, settings_popover_overlays, settings_view,
};
use std::time::Instant;
use submit::Review;
pub(super) use submit_view::generation_options_view;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio) enum CreateMode {
    Image,
    Video,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(in crate::studio) enum SettingsSection {
    #[default]
    Appearance,
    Preferences,
    TextModels,
    MediaModels,
    Mcp,
    About,
}

impl SettingsSection {
    pub const fn provider_kind(self) -> Option<ProviderKind> {
        match self {
            Self::TextModels => Some(ProviderKind::Text),
            Self::MediaModels => Some(ProviderKind::Media),
            _ => None,
        }
    }

    pub const fn is_providers(self) -> bool {
        self.provider_kind().is_some()
    }
}

enum Finish {
    Probe(Result<String, String>),
    ModelProbe(String, String, Result<(), String>),
    Catalog(std::result::Result<CatalogProbe, GenError>),
    ChatCatalog(Result<Vec<paida_generation::chat::DiscoveredModel>, String>),
    PluginModels(Result<Vec<ModelEntry>, String>),
    Change(Catalogue, Result<(), String>, Option<String>),
}

pub(super) struct Services {
    page: Option<CreateMode>,
    open_tabs: Vec<CreateMode>,
    standalone: bool,
    pub(in crate::studio::services) active_kind: ProviderKind,
    editor: Option<Form>,
    /// Only the optional settings panel lives here. A generate click never opens it.
    pub review: Option<Review>,
    direct: submit::DirectSubmissions,
    pub(super) generation: Option<director_generation::Dialog>,
    saving: Option<Receiver<Finish>>,
    saving_meta: Option<SavingMeta>,
    pending_exit: Option<settings_exit::Exit>,
    pending_after_save: Option<PendingAfterSave>,
    pub(in crate::studio::services) needs_resave: bool,
    pub(in crate::studio::services) needs_resave_message: Option<String>,
    pub top: usize,
    pub(super) last_result: Option<crate::canvas::Id>,
    pub picking_template: bool,
    pub(in crate::studio::services) toasts: ToastQueue,
    pub(in crate::studio) settings_search: TextEdit,
    pub(in crate::studio) creation: creation::CreationState,
}

impl Default for Services {
    fn default() -> Self {
        Self {
            page: None,
            open_tabs: Vec::new(),
            standalone: false,
            active_kind: ProviderKind::Media,
            editor: None,
            review: None,
            direct: Default::default(),
            generation: None,
            saving: None,
            saving_meta: None,
            pending_exit: None,
            pending_after_save: None,
            needs_resave: false,
            needs_resave_message: None,
            top: 0,
            last_result: None,
            picking_template: false,
            toasts: ToastQueue::default(),
            settings_search: TextEdit::new(""),
            creation: creation::CreationState::default(),
        }
    }
}

impl Services {
    pub fn page(&self) -> Option<CreateMode> {
        self.page
    }
    pub fn open_tabs(&self) -> &[CreateMode] {
        &self.open_tabs
    }
    pub fn open_page(&mut self, mode: CreateMode) {
        self.creation.set_mode(mode);
        self.page = Some(mode);
        if !self.open_tabs.contains(&mode) {
            self.open_tabs.push(mode);
        }
    }
    pub fn close_tab(&mut self, mode: CreateMode) {
        self.open_tabs.retain(|m| *m != mode);
        if self.page == Some(mode) {
            self.creation.stop_preview();
            self.page = self.open_tabs.last().copied();
            if let Some(next) = self.page {
                self.creation.set_mode(next);
            }
        }
    }
    pub fn close_page(&mut self) {
        self.creation.stop_preview();
        self.page = None;
    }
    pub fn handoff_on_switch(&mut self, next: &mut Self) {
        self.creation.stop_preview();
        self.handoff_device_write(next);
        std::mem::swap(&mut self.creation, &mut next.creation);
        std::mem::swap(&mut self.open_tabs, &mut next.open_tabs);
        next.page = None;
        next.review = None;
        next.generation = None;
        next.standalone = false;
        next.last_result = self.last_result;
    }
    pub fn visible(&self) -> bool {
        (self.standalone && self.editor.is_some())
            || self.review.is_some()
            || self.generation.is_some()
    }
    pub fn settings(&self) -> bool {
        self.standalone && self.editor.is_some()
    }
}

impl Studio {
    pub(super) fn open_settings(&mut self, section: SettingsSection) {
        if self.shell.enabled {
            self.sync_text();
            self.bridge.menu = false;
            self.gen_ui.standalone = false;
            self.gen_ui.picking_template = false;
            if let Some(edit) = self.gen_ui.editor.as_mut() {
                edit.driver_menu = false;
                edit.overflow_menu = false;
                edit.deleting = false;
                edit.catalog_modal = None;
                edit.model_modal = None;
            }
            self.shell.settings_section = section;
            if let Some(kind) = section.provider_kind() {
                self.gen_ui.active_kind = kind;
                let mismatch = self
                    .gen_ui
                    .editor
                    .as_ref()
                    .is_none_or(|ed| ed.domain != kind);
                if mismatch {
                    self.seed_provider_editor_for(kind);
                }
            }
            self.shell.preferences = true;
        } else if let Some(kind) = section.provider_kind() {
            self.configure_kind(kind);
        }
    }

    pub(super) fn switch_settings_section(&mut self, section: SettingsSection, tx: &mut Tx) {
        if self.shell.settings_section == section && self.shell.preferences {
            tx.instant();
            return;
        }
        if let Some(ed) = self.gen_ui.editor.as_mut()
            && ed.renaming
        {
            let prev_err = ed.field_errors.get(&Field::Name).cloned();
            let committed = ed.commit_rename();
            if !committed
                && let Some(err) = ed.field_errors.get(&Field::Name).cloned()
                && Some(&err) != prev_err.as_ref()
            {
                self.gen_ui.toasts.push_now(ToastKind::Error, err, None);
            }
            if ed.renaming {
                tx.instant();
                return;
            }
        }
        let managed = self.session.services.managed || self.session.services.issue.is_some();
        let should_flush = !managed
            && self.shell.settings_section.is_providers()
            && self.gen_ui.editor.as_ref().is_some_and(|ed| {
                ed.is_dirty()
                    && !(ed.profile.driver == Driver::Plugin
                        && (ed.settings_state.staged_plugin.is_some()
                            || ed.staged_plugin_profile.is_some()))
                    && (ed.existing
                        || !ed.value(Field::Address).is_empty()
                        || !ed.value(Field::Name).is_empty())
            });
        if should_flush {
            if self.gen_ui.saving.is_some() {
                self.gen_ui.needs_resave = true;
                if section.is_providers() {
                    self.gen_ui.pending_after_save = Some(PendingAfterSave::SwitchSection(section));
                    tx.instant();
                    return;
                }
            } else {
                let _ = self.maybe_autosave(tx);
            }
        }
        self.open_settings(section);
        tx.instant();
    }

    pub(in crate::studio) fn leave_settings(&mut self, tx: &mut Tx) {
        if let Some(ed) = self.gen_ui.editor.as_mut()
            && ed.renaming
        {
            let _ = ed.commit_rename();
        }
        if self.shell.settings_section.is_providers() {
            let _ = self.maybe_autosave(tx);
        }
        self.close_settings_transient();
        self.shell.preferences = false;
        self.shell.reset_hover();
        tx.instant();
    }

    pub(super) fn gen_ui_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if self.gen_ui.generation.is_some() {
            return Some(self.generation_review_key(e, tx));
        }
        if self.gen_ui.visible() {
            if e.key == Key::Escape {
                if let Some(r) = self.gen_ui.review.as_mut()
                    && r.binding.editor
                {
                    r.binding.editor = false;
                    tx.focus("review-workflow-open", true);
                    tx.instant();
                    return Some(true);
                }
                if let Some(r) = self.gen_ui.review.as_mut()
                    && r.preview_open
                {
                    r.preview_open = false;
                    tx.focus("review-preview", true);
                    tx.instant();
                    return Some(true);
                }
                if self.gen_ui.settings() {
                    if !self.close_settings_transient() {
                        self.close_service_dialog();
                    }
                } else {
                    self.close_service_dialog();
                }
                tx.instant();
                return Some(true);
            }
            return Some(false);
        }
        if self.shell.preferences || self.tasks_menu {
            return None;
        }
        if self.gen_ui.page().is_some() {
            if self.gen_ui.creation.handle_key(e, tx) {
                return Some(true);
            }
            if e.is_command('0')
                || e.is_command('t')
                || e.is_command('w')
                || e.is_command(',')
                || (e.mods.ctrl && e.key == Key::Tab)
                || (1..=9u8).any(|n| e.is_command((b'0' + n) as char))
            {
                return None;
            }
            if e.key == Key::Escape {
                let cs = &mut self.gen_ui.creation;
                if cs.wire_open {
                    cs.wire_open = false;
                    tx.focus("create-prompt-preview", true);
                    tx.instant();
                    return Some(true);
                }
                if cs.popover.is_some() {
                    cs.popover = None;
                    tx.instant();
                    return Some(true);
                }
                return Some(false);
            }
            return Some(false);
        }
        if self.reorder_node_source(e, tx) {
            return Some(true);
        }
        None
    }

    pub(super) fn gen_ui_poll(&mut self, _clock: f64, _reduce: bool, tx: &mut Tx) -> bool {
        let a = self.services_tick(tx);
        let b = self.creation_tick(tx);
        let review = self.generation_review_tick(tx);
        let media = self
            .gen_ui
            .review
            .as_mut()
            .is_some_and(|r| r.poll_probe(tx));
        let submitted = self.poll_direct_submissions(tx);
        a || b || review || media || submitted
    }

    pub(super) fn creation_page(&self, w: f32, h: f32) -> El {
        creation::render(self, w, h)
    }

    pub(in crate::studio::services) fn seed_provider_editor_for(&mut self, kind: ProviderKind) {
        self.gen_ui.active_kind = kind;
        self.gen_ui.top = 0;
        self.gen_ui.picking_template = false;
        if let Some(p) = self
            .session
            .services
            .profiles()
            .iter()
            .find(|p| p.effective_kind() == kind)
        {
            self.edit_service(p.id.clone());
        } else {
            self.gen_ui.editor = Some(Form::blank_for(kind));
        }
    }

    pub(super) fn configure(&mut self) {
        self.configure_kind(ProviderKind::Media);
    }

    pub(super) fn configure_kind(&mut self, kind: ProviderKind) {
        self.sync_text();
        self.bridge.menu = false;
        self.deck.stop();
        self.reconcile();
        if self.shell.enabled && self.gen_ui.review.is_none() {
            let section = match kind {
                ProviderKind::Text => SettingsSection::TextModels,
                ProviderKind::Media => SettingsSection::MediaModels,
            };
            self.open_settings(section);
        } else {
            self.gen_ui.standalone = true;
            self.seed_provider_editor_for(kind);
        }
    }

    pub(super) fn edit_service(&mut self, id: String) {
        self.gen_ui.picking_template = false;
        let reg = &self.session.services;
        if let Some(p) = reg.profiles().iter().find(|p| p.id == id) {
            let kind = p.effective_kind();
            self.gen_ui.active_kind = kind;
            let selected = p
                .capabilities
                .iter()
                .all(|c| reg.resolve(*c, None).is_ok_and(|p| p.id == id));
            self.gen_ui.editor = Some(Form::from_with_kind(p.clone(), kind, true, selected));
        }
    }

    pub(super) fn close_service_dialog(&mut self) {
        if let Some(mut dialog) = self.gen_ui.generation.take() {
            dialog.invalidate(&mut self.session);
            return;
        }
        if self.gen_ui.saving.is_some() {
            return;
        }
        self.gen_ui.picking_template = false;
        self.gen_ui.pending_after_save = None;
        self.gen_ui.needs_resave = false;
        self.gen_ui.needs_resave_message = None;
        if self.gen_ui.standalone && self.gen_ui.editor.take().is_some() {
            self.gen_ui.standalone = false;
        } else {
            self.gen_ui.review = None;
        }
    }

    pub(super) fn dispatch_settings_event(&mut self, event: SettingsEvent, tx: &mut Tx) {
        let managed = self.session.services.managed || self.session.services.issue.is_some();
        let busy = self.gen_ui.saving.is_some();
        let Some(editor) = self.gen_ui.editor.as_mut() else {
            return;
        };
        let (effects, _) =
            discovery::apply_settings_event(&mut editor.settings_state, managed, busy, event);
        for effect in effects {
            match effect {
                SettingsEffect::SaveProvider => self.apply_connection(SettingsAction::Save, tx),
                SettingsEffect::RemoveProvider => self.apply_connection(SettingsAction::Remove, tx),
                SettingsEffect::TestConnection => self.apply_connection(SettingsAction::Test, tx),
                SettingsEffect::FetchCatalog => self.apply_connection(SettingsAction::Catalog, tx),
                SettingsEffect::DiscoverChatModels(_) => {
                    // Per-protocol chat discovery was replaced by unified catalog pull (ADR 0008).
                }
                SettingsEffect::RefreshPluginModels => {
                    self.apply_connection(SettingsAction::RefreshPlugin, tx);
                }
                SettingsEffect::PickPluginFile { reimport } => {
                    self.import_plugin_script(reimport, tx);
                }
                SettingsEffect::ApplyPluginPreview => {
                    let applied = self.gen_ui.editor.as_mut().and_then(|edit| {
                        edit.apply_staged_plugin_update()
                            .then(|| (edit.status.clone(), !edit.value(Field::Address).is_empty()))
                    });
                    if let Some((msg, should_save)) = applied {
                        if should_save {
                            self.maybe_autosave_with_message(tx, Some(msg));
                        } else {
                            self.gen_ui.toasts.push_now(ToastKind::Success, msg, None);
                        }
                    }
                }
                SettingsEffect::ClearPluginPreview => {
                    if let Some(edit) = self.gen_ui.editor.as_mut() {
                        let msg = "已取消插件更新预览，原配置未改动";
                        edit.staged_plugin_profile = None;
                        edit.status = msg.into();
                        self.gen_ui.toasts.push_now(ToastKind::Success, msg, None);
                    }
                }
                SettingsEffect::RejectReadOnly(msg) => {
                    if let Some(edit) = self.gen_ui.editor.as_mut() {
                        edit.status = msg.into();
                    }
                    self.gen_ui.toasts.push_now(ToastKind::Error, msg, None);
                }
            }
        }
    }

    pub(super) fn import_plugin_script(&mut self, reimport: bool, tx: &mut Tx) {
        if self.session.services.managed || self.session.services.issue.is_some() {
            let msg = "服务由部署配置管理，无法导入或更新插件";
            if let Some(edit) = self.gen_ui.editor.as_mut() {
                edit.status = msg.into();
            }
            self.gen_ui.toasts.push_now(ToastKind::Error, msg, None);
            return;
        }
        let target_id = if reimport {
            self.gen_ui
                .editor
                .as_ref()
                .map(|e| e.profile.id.clone())
                .unwrap_or_else(|| format!("plugin-{}", paida_core::project::uid()))
        } else {
            format!("plugin-{}", paida_core::project::uid())
        };
        let previous_sha = if reimport {
            self.gen_ui
                .editor
                .as_ref()
                .and_then(|e| e.profile.plugin.as_ref().map(|p| p.sha256.clone()))
        } else {
            None
        };
        tx.open_files(
            rune::FileDialogOptions {
                title: if reimport {
                    "选择更新的 JS 供应商插件".into()
                } else {
                    "导入受限 JS 供应商插件".into()
                },
                ..Default::default()
            },
            move |s: &mut Studio, reply, tx| {
                let path = match reply {
                    Ok(Some(files)) if !files.is_empty() => files[0].clone(),
                    Err(_) => {
                        let msg = "无法读取所选文件";
                        if let Some(edit) = s.gen_ui.editor.as_mut() {
                            edit.status = msg.into();
                        }
                        s.gen_ui.toasts.push_now(ToastKind::Error, msg, None);
                        tx.instant();
                        return;
                    }
                    _ => return,
                };
                let parsed: Result<(Profile, PluginPreview), String> =
                    discovery::import_plugin_file(
                        &path,
                        target_id.clone(),
                        previous_sha.clone(),
                        reimport,
                    );
                match parsed {
                    Ok((imported, preview)) => {
                        if reimport
                            && let Some(edit) = s.gen_ui.editor.as_mut()
                            && edit.profile.id == target_id
                        {
                            edit.stage_plugin_update(imported, preview);
                        } else {
                            let msg = "已解析插件预览（未联网、未执行任意系统代码）。填写 Base URL 与鉴权后将自动保存。";
                            let mut form = Form::from_imported_plugin(imported, preview);
                            form.status = msg.into();
                            s.gen_ui.editor = Some(form);
                            s.gen_ui.toasts.push_now(ToastKind::Success, msg, None);
                        }
                    }
                    Err(err) => {
                        let msg = format!("插件校验失败：{err}");
                        if let Some(edit) = s.gen_ui.editor.as_mut() {
                            edit.status = msg.clone();
                        }
                        s.gen_ui.toasts.push_now(ToastKind::Error, msg, None);
                    }
                }
                tx.instant();
            },
        );
    }

    fn import_binding(&mut self, tx: &mut Tx) {
        if self.session.services.managed || self.session.services.issue.is_some() {
            return;
        }
        let Some(edit) = &self.gen_ui.editor else {
            return;
        };
        let id = edit.profile.id.clone();
        tx.open_files(
            rune::FileDialogOptions {
                title: "导入工作流或请求映射".into(),
                ..Default::default()
            },
            move |s: &mut Studio, reply, tx| {
                if !s.session.services.managed
                    && s.session.services.issue.is_none()
                    && let Some(editor) = s.gen_ui.editor.as_mut()
                    && editor.profile.id == id
                {
                    let (ok, msg) = match reply {
                        Ok(Some(files)) if !files.is_empty() => match editor.import(&files[0]) {
                            Ok(()) => (true, "已导入，请检查输入与输出映射".to_owned()),
                            Err(err) => (false, err),
                        },
                        Err(_) => (false, "无法读取文件".to_owned()),
                        _ => return,
                    };
                    editor.status = msg.clone();
                    s.gen_ui.toasts.push_now(
                        if ok {
                            ToastKind::Success
                        } else {
                            ToastKind::Error
                        },
                        msg,
                        None,
                    );
                    tx.instant();
                }
            },
        );
    }

    pub(super) fn apply_connection(&mut self, job: SettingsAction, tx: &mut Tx) {
        if let SettingsAction::TestModel(model_id) = job {
            self.test_model(&model_id, tx);
            return;
        }
        if self.gen_ui.saving.is_some() {
            return;
        }
        let managed = self.session.services.managed || self.session.services.issue.is_some();
        if managed && !matches!(job, SettingsAction::Test) {
            if let Some(editor) = self.gen_ui.editor.as_mut() {
                editor.status = "服务由部署配置管理，无法在桌面修改".into();
            }
            return;
        }
        let Some(editor) = self.gen_ui.editor.as_mut() else {
            return;
        };
        let mut next = self.session.services.clone();
        let wake = self.waker.clone();
        let (send, rx) = mpsc::channel();
        let id = editor.profile.id.clone();
        let status = match &job {
            SettingsAction::Test => "正在检查连接，不发起生成",
            SettingsAction::Catalog => "正在拉取模型目录，不发起生成",
            SettingsAction::RefreshPlugin => "正在刷新插件模型列表",
            _ => "正在更新设备设置",
        };
        if job == SettingsAction::Remove {
            if !editor.deleting {
                editor.status = "仅移除连接设置，不删除项目素材。再次点击确认。".into();
                editor.deleting = true;
                return;
            }
            self.gen_ui.saving_meta = Some(SavingMeta {
                is_save: true,
                ..SavingMeta::non_save(id.clone())
            });
            std::thread::spawn(move || {
                let result = next.remove(&id);
                let _ = send.send(Finish::Change(next, result, None));
                if let Some(w) = wake {
                    w();
                }
            });
        } else {
            editor.deleting = false;
            let profile = if matches!(job, SettingsAction::Catalog | SettingsAction::RefreshPlugin)
            {
                let draft = editor.draft_profile();
                if let Err(e) = draft.url() {
                    editor.status = e.clone();
                    editor.catalog_message = e.clone();
                    self.gen_ui.toasts.clear_pending();
                    self.gen_ui.toasts.push(
                        ToastKind::Error,
                        e,
                        Some(ToastRetry::Catalog),
                        Instant::now(),
                    );
                    tx.wake_after(Duration::from_millis(200));
                    return;
                }
                draft
            } else {
                match editor.build() {
                    Ok(p) => p,
                    Err(e) => {
                        editor.status = e.clone();
                        self.gen_ui.toasts.clear_pending();
                        self.gen_ui.toasts.push(
                            ToastKind::Error,
                            e,
                            (job == SettingsAction::Save).then_some(ToastRetry::Save),
                            Instant::now(),
                        );
                        tx.wake_after(Duration::from_millis(200));
                        return;
                    }
                }
            };
            let default_for = editor.changed_default.then_some(editor.default_for);
            let password = editor.resolve_save_password();
            let password_snapshot = (job == SettingsAction::Save)
                .then(|| editor.resolve_save_password())
                .flatten();
            if job == SettingsAction::Save && password.is_some() {
                editor.api_key_cleared = false;
            }
            let saved_cleared_key = editor.api_key_cleared && password.is_none();
            if matches!(
                job,
                SettingsAction::Test | SettingsAction::Catalog | SettingsAction::RefreshPlugin
            ) && editor.existing
                && profile.credential.is_some()
                && password.is_none()
                && !editor.api_key_cleared
                && next.profiles().iter().any(|p| {
                    p.id == id
                        && p.base_url != profile.base_url
                        && p.credential == profile.credential
                })
            {
                let msg = "更改服务地址后请重新填写或清除 API Key".to_owned();
                editor.status = msg.clone();
                self.gen_ui.toasts.clear_pending();
                self.gen_ui
                    .toasts
                    .push(ToastKind::Error, msg, None, Instant::now());
                tx.wake_after(Duration::from_millis(200));
                return;
            }
            if job == SettingsAction::Save {
                let fp = editor.current_fingerprint();
                self.gen_ui.saving_meta = Some(SavingMeta {
                    profile_id: id.clone(),
                    is_save: true,
                    fingerprint: fp,
                    saved_new_password: password.is_some(),
                    saved_password_snapshot: password_snapshot,
                    saved_cleared_key,
                    success_message: None,
                });
            } else {
                self.gen_ui.saving_meta = Some(SavingMeta::non_save(id.clone()));
            }
            std::thread::spawn(move || {
                let execute = |key: Option<&str>| match job {
                    SettingsAction::Test => Finish::Probe(paida_generation::probe(&profile, key)),
                    SettingsAction::Catalog => {
                        if profile.driver == Driver::Plugin {
                            Finish::PluginModels(discovery::refresh_plugin_models(&profile, key))
                        } else if profile.effective_kind() == ProviderKind::Text {
                            let stop = std::sync::atomic::AtomicBool::new(false);
                            Finish::ChatCatalog(paida_generation::chat::discover_models(
                                &profile,
                                profile.effective_chat_protocol(),
                                key,
                                &stop,
                            ))
                        } else {
                            Finish::Catalog(paida_generation::probe_catalog(&profile, key))
                        }
                    }
                    SettingsAction::RefreshPlugin => {
                        Finish::PluginModels(discovery::refresh_plugin_models(&profile, key))
                    }
                    SettingsAction::Save => {
                        let result = next.save(profile, key, default_for);
                        Finish::Change(next, result, Some(id))
                    }
                    SettingsAction::Remove | SettingsAction::TestModel(_) => unreachable!(),
                };
                let done = if let Some(secret) = password {
                    secret.expose_secret(|v| execute(Some(v)))
                } else {
                    execute(None)
                };
                let _ = send.send(done);
                if let Some(w) = wake {
                    w();
                }
            });
        }
        self.gen_ui.saving = Some(rx);
        editor.status = status.into();
        self.gen_ui.toasts.clear_pending();
        self.gen_ui
            .toasts
            .push(ToastKind::Pending, status, None, Instant::now());
        tx.wake_after(Duration::from_millis(120));
        tx.instant();
    }

    pub(super) fn services_tick(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        let now = Instant::now();
        let before_toasts = self.gen_ui.toasts.items().len();
        let _ = self.gen_ui.toasts.prune_expired(now);
        if self.gen_ui.toasts.items().len() != before_toasts {
            changed = true;
        }
        if let Some(rx) = &self.gen_ui.saving {
            let reply = match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    tx.wake_after(Duration::from_millis(100));
                    return changed;
                }
                Err(TryRecvError::Disconnected) => Finish::Probe(Err("设置任务中断".into())),
                Ok(v) => v,
            };
            let committed = matches!(&reply, Finish::Change(_, Ok(()), _));
            self.gen_ui.saving = None;
            self.handle_settings_finish(reply, tx);
            self.finish_settings_exit(committed, tx);
            changed = true;
        } else if !self.gen_ui.picking_template
            && let Some(editor) = self.gen_ui.editor.as_mut()
        {
            if let Some(modal) = editor.model_modal.as_mut() {
                changed |= modal.poll_language();
                changed |= modal.poll_workflow(tx);
            }
            let prev_err = editor.field_errors.get(&Field::Name).cloned();
            if editor.poll_blur() {
                self.maybe_autosave(tx);
                changed = true;
            } else if let Some(err) = editor.field_errors.get(&Field::Name).cloned()
                && Some(&err) != prev_err.as_ref()
            {
                self.gen_ui.toasts.push_now(ToastKind::Error, err, None);
                changed = true;
            }
        }
        if let Some(wait) = self.gen_ui.toasts.prune_expired(Instant::now()) {
            tx.wake_after(wait.max(Duration::from_millis(16)));
        }
        changed
    }
}

#[derive(PartialEq, Eq, Clone)]
pub(super) enum SettingsAction {
    Save,
    Test,
    TestModel(String),
    Catalog,
    RefreshPlugin,
    Remove,
}

fn chip(key: &str, name: &str, w: f32, active: bool, act: impl Fn(&mut Studio) + 'static) -> El {
    widgets::chip(key, name, w, active, act)
}

fn primary(
    key: &str,
    name: &str,
    ic: &str,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    widgets::primary(key, name, ic, w, act)
}
