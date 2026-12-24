//! Local-only settings, standalone Creation workspace, and explicit consent.
//! Neither the configuration store nor editable credentials are reachable from dispatch::Operation.
use super::controls::{glyph, icon};
use super::*;
use paida_feature_settings::{PluginPreview, SettingsEffect, SettingsEvent};
use paida_generation::{
    Capability, CatalogProbe, Catalogue, Driver, GenError, ModelEntry, ModelSource, Profile,
    chat::ChatProtocol,
};
use paida_kit::chat::DiscoveredModel;
use rune::{SecretString, TextEdit, row, text_input};
use std::sync::mpsc::{self, Receiver, TryRecvError};

mod creation;
mod discovery;
mod form;
mod media_limits;
mod media_options;
#[cfg(test)]
mod media_tests;
mod settings;
mod submit;
mod submit_view;
mod widgets;

pub(in crate::studio) use creation::HistoryStatus;
use form::{Auth, Field, Form};
pub(super) use settings::{providers_pane, settings_view};
use submit::Review;
pub(super) use submit_view::{confirmation_view, generate_control};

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
    Providers,
    Mcp,
    About,
}

enum Finish {
    Probe(Result<String, String>),
    Catalog(std::result::Result<CatalogProbe, GenError>),
    ChatModels(ChatProtocol, Result<Vec<DiscoveredModel>, String>),
    PluginModels(Result<Vec<ModelEntry>, String>),
    Change(Catalogue, Result<(), String>, Option<String>),
}

pub(super) struct Services {
    page: Option<CreateMode>,
    open_tabs: Vec<CreateMode>,
    standalone: bool,
    editor: Option<Form>,
    pub review: Option<Review>,
    saving: Option<Receiver<Finish>>,
    pub top: usize,
    pub(super) last_result: Option<crate::canvas::Id>,
    pub provider_search: TextEdit,
    pub preset_menu: bool,
    pub(in crate::studio) settings_search: TextEdit,
    pub(in crate::studio) creation: creation::CreationState,
}

impl Default for Services {
    fn default() -> Self {
        Self {
            page: None,
            open_tabs: Vec::new(),
            standalone: false,
            editor: None,
            review: None,
            saving: None,
            top: 0,
            last_result: None,
            provider_search: TextEdit::new(""),
            preset_menu: false,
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
        self.page = Some(mode);
        if !self.open_tabs.contains(&mode) {
            self.open_tabs.push(mode);
        }
    }
    pub fn close_tab(&mut self, mode: CreateMode) {
        self.open_tabs.retain(|m| *m != mode);
        if self.page == Some(mode) {
            self.page = self.open_tabs.last().copied();
        }
    }
    pub fn close_page(&mut self) {
        self.page = None;
    }
    pub fn handoff_on_switch(&mut self, next: &mut Self) {
        std::mem::swap(&mut self.creation, &mut next.creation);
        std::mem::swap(&mut self.open_tabs, &mut next.open_tabs);
        next.page = None;
        next.review = None;
        next.standalone = false;
        next.last_result = self.last_result;
    }
    pub fn visible(&self) -> bool {
        (self.standalone && self.editor.is_some()) || self.review.is_some()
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
            self.shell.settings_section = section;
            if section == SettingsSection::Providers && self.gen_ui.editor.is_none() {
                self.seed_provider_editor();
            }
            self.shell.preferences = true;
        } else if section == SettingsSection::Providers {
            self.configure();
        }
    }

    pub(super) fn gen_ui_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if self.gen_ui.visible() {
            if e.key == Key::Escape {
                if self.gen_ui.preset_menu {
                    self.gen_ui.preset_menu = false;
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
                if cs.confirm_open {
                    cs.confirm_open = false;
                    tx.instant();
                    return Some(true);
                } else if cs.popover.is_some() {
                    cs.popover = None;
                    tx.instant();
                    return Some(true);
                }
                return Some(false);
            }
            return Some(false);
        }
        None
    }

    pub(super) fn gen_ui_poll(&mut self, _clock: f64, _reduce: bool, tx: &mut Tx) -> bool {
        let a = self.services_tick(tx);
        let b = self.creation_tick(tx);
        a || b
    }

    pub(super) fn creation_page(&self, w: f32, h: f32) -> El {
        creation::render(self, w, h)
    }

    fn seed_provider_editor(&mut self) {
        self.gen_ui.top = 0;
        self.gen_ui.preset_menu = false;
        if let Some(p) = self.session.services.profiles().first() {
            self.edit_service(p.id.clone());
        } else {
            self.gen_ui.editor = Some(Form::blank());
        }
    }

    pub(super) fn configure(&mut self) {
        self.sync_text();
        self.bridge.menu = false;
        self.deck.stop();
        self.reconcile();
        if self.shell.enabled && self.gen_ui.review.is_none() {
            self.open_settings(SettingsSection::Providers);
        } else {
            self.gen_ui.standalone = true;
            self.seed_provider_editor();
        }
    }

    pub(super) fn edit_service(&mut self, id: String) {
        let reg = &self.session.services;
        if let Some(p) = reg.profiles().iter().find(|p| p.id == id) {
            let selected = p
                .capabilities
                .iter()
                .all(|c| reg.resolve(*c, None).is_ok_and(|p| p.id == id));
            self.gen_ui.editor = Some(Form::from(p.clone(), true, selected));
        }
    }

    pub(super) fn close_service_dialog(&mut self) {
        if self.gen_ui.saving.is_some() {
            return;
        }
        self.gen_ui.preset_menu = false;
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
                SettingsEffect::DiscoverChatModels(proto) => {
                    self.apply_connection(SettingsAction::DiscoverChat(proto), tx);
                }
                SettingsEffect::RefreshPluginModels => {
                    self.apply_connection(SettingsAction::RefreshPlugin, tx);
                }
                SettingsEffect::PickPluginFile { reimport } => {
                    self.import_plugin_script(reimport, tx);
                }
                SettingsEffect::ApplyPluginPreview => {
                    if let Some(edit) = self.gen_ui.editor.as_mut() {
                        edit.apply_staged_plugin_update();
                    }
                }
                SettingsEffect::ClearPluginPreview => {
                    if let Some(edit) = self.gen_ui.editor.as_mut() {
                        edit.staged_plugin_profile = None;
                        edit.status = "已取消插件更新预览，原配置未改动".into();
                    }
                }
                SettingsEffect::RejectReadOnly(msg) => {
                    if let Some(edit) = self.gen_ui.editor.as_mut() {
                        edit.status = msg.into();
                    }
                }
            }
        }
    }

    pub(super) fn import_plugin_script(&mut self, reimport: bool, tx: &mut Tx) {
        if self.session.services.managed || self.session.services.issue.is_some() {
            if let Some(edit) = self.gen_ui.editor.as_mut() {
                edit.status = "服务由部署配置管理，无法导入或更新插件".into();
            }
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
                        if let Some(edit) = s.gen_ui.editor.as_mut() {
                            edit.status = "无法读取所选文件".into();
                        }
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
                        s.gen_ui.preset_menu = false;
                        if reimport
                            && let Some(edit) = s.gen_ui.editor.as_mut()
                            && edit.profile.id == target_id
                        {
                            edit.stage_plugin_update(imported, preview);
                        } else {
                            let mut form = Form::from_imported_plugin(imported, preview);
                            form.status =
                                "已解析插件预览（未联网、未执行任意系统代码）。填写 Base URL 与鉴权后保存。"
                                    .into();
                            s.gen_ui.editor = Some(form);
                        }
                    }
                    Err(err) => {
                        if let Some(edit) = s.gen_ui.editor.as_mut() {
                            edit.status = format!("插件校验失败：{err}");
                        }
                    }
                }
                tx.instant();
            },
        );
    }

    fn import_binding(&mut self, tx: &mut Tx) {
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
                if let Some(editor) = s.gen_ui.editor.as_mut()
                    && editor.profile.id == id
                {
                    editor.status = match reply {
                        Ok(Some(files)) if !files.is_empty() => editor
                            .import(&files[0])
                            .err()
                            .unwrap_or_else(|| "已导入，请检查输入与输出映射".into()),
                        Err(_) => "无法读取文件".into(),
                        _ => return,
                    };
                    tx.instant();
                }
            },
        );
    }

    pub(super) fn apply_connection(&mut self, job: SettingsAction, tx: &mut Tx) {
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
        if job == SettingsAction::Remove {
            if !editor.deleting {
                editor.status = "仅移除连接设置，不删除项目素材。再次点击确认。".into();
                editor.deleting = true;
                return;
            }
            std::thread::spawn(move || {
                let result = next.remove(&id);
                let _ = send.send(Finish::Change(next, result, None));
                if let Some(w) = wake {
                    w();
                }
            });
        } else {
            editor.deleting = false;
            let profile = if matches!(
                job,
                SettingsAction::Catalog
                    | SettingsAction::DiscoverChat(_)
                    | SettingsAction::RefreshPlugin
            ) {
                let draft = editor.draft_profile();
                if let Err(e) = draft.url() {
                    editor.status = e;
                    editor.catalog_message = editor.status.clone();
                    return;
                }
                draft
            } else {
                match editor.build() {
                    Ok(p) => p,
                    Err(e) => {
                        editor.status = e;
                        return;
                    }
                }
            };
            if editor.auth == Auth::Password
                && profile.credential.is_none()
                && editor.password.is_empty()
            {
                editor.status = "请填写密钥。服务无需鉴权时，选择「无」。".into();
                return;
            }
            let default_for = editor.changed_default.then_some(editor.default_for);
            let password = if editor.auth == Auth::Password && !editor.password.is_empty() {
                Some(
                    editor
                        .password
                        .expose_secret(|v| SecretString::new(v.to_owned())),
                )
            } else {
                None
            };
            if matches!(
                job,
                SettingsAction::Test
                    | SettingsAction::Catalog
                    | SettingsAction::DiscoverChat(_)
                    | SettingsAction::RefreshPlugin
            ) && editor.existing
                && profile.credential.is_some()
                && password.is_none()
                && next.profiles().iter().any(|p| {
                    p.id == id
                        && p.base_url != profile.base_url
                        && p.credential == profile.credential
                })
            {
                editor.status = "服务地址有变化，请重新指定凭据".into();
                return;
            }
            std::thread::spawn(move || {
                let execute = |key: Option<&str>| match job {
                    SettingsAction::Test => Finish::Probe(paida_generation::probe(&profile, key)),
                    SettingsAction::Catalog => {
                        if profile.driver == Driver::Plugin {
                            Finish::PluginModels(discovery::refresh_plugin_models(&profile, key))
                        } else {
                            Finish::Catalog(paida_generation::probe_catalog(&profile, key))
                        }
                    }
                    SettingsAction::DiscoverChat(proto) => Finish::ChatModels(
                        proto,
                        discovery::discover_chat_models(&profile, proto, key),
                    ),
                    SettingsAction::RefreshPlugin => {
                        Finish::PluginModels(discovery::refresh_plugin_models(&profile, key))
                    }
                    SettingsAction::Save => {
                        let result = next.save(profile, key, default_for);
                        Finish::Change(next, result, Some(id))
                    }
                    SettingsAction::Remove => unreachable!(),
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
        editor.status = match job {
            SettingsAction::Test => "正在检查连接，不发起生成",
            SettingsAction::Catalog => "正在拉取模型目录，不发起生成",
            SettingsAction::DiscoverChat(_) => "正在发现对话模型目录（仅元数据）",
            SettingsAction::RefreshPlugin => "正在刷新插件模型列表",
            _ => "正在更新设备设置",
        }
        .into();
        tx.wake_after(Duration::from_millis(120));
        tx.instant();
    }

    pub(super) fn services_tick(&mut self, tx: &mut Tx) -> bool {
        let Some(rx) = &self.gen_ui.saving else {
            return false;
        };
        let reply = match rx.try_recv() {
            Err(TryRecvError::Empty) => {
                tx.wake_after(Duration::from_millis(100));
                return false;
            }
            Err(TryRecvError::Disconnected) => Finish::Probe(Err("设置任务中断".into())),
            Ok(v) => v,
        };
        self.gen_ui.saving = None;
        let mut message = match reply {
            Finish::Probe(v) => v.unwrap_or_else(|e| e),
            Finish::Catalog(res) => match res {
                Ok(cat) => {
                    if let Some(form) = self.gen_ui.editor.as_mut() {
                        form.catalog_models = cat.models;
                        form.catalog_message = cat.message.clone();
                        form.status_hint = cat.hint;
                        form.reconcile_unlisted();
                        if form.profile.models.is_empty() && !form.catalog_models.is_empty() {
                            let first_id = form.catalog_models[0].id.clone();
                            form.add_model(first_id, ModelSource::Catalog);
                        }
                    }
                    cat.message
                }
                Err(err) => {
                    if let Some(form) = self.gen_ui.editor.as_mut() {
                        form.catalog_message = err.message.clone();
                        form.status_hint = err
                            .status
                            .map(|st| paida_generation::probe_hint(st).to_owned());
                    }
                    err.message
                }
            },
            Finish::ChatModels(proto, res) => match res {
                Ok(models) => {
                    let count = models.len();
                    let msg = format!("已发现 {count} 个对话模型（不会自动启用画面或音频能力）");
                    if let Some(form) = self.gen_ui.editor.as_mut() {
                        let (rows, candidates) =
                            discovery::project_chat_discovery(&form.profile.models, models, proto);
                        form.set_discovery_results(
                            discovery::discovery_source_for_chat(proto),
                            rows,
                            candidates,
                            msg.clone(),
                            None,
                        );
                    }
                    msg
                }
                Err(err) => {
                    if let Some(form) = self.gen_ui.editor.as_mut() {
                        form.connect_state.directory.set_error(
                            discovery::discovery_source_for_chat(proto),
                            err.clone(),
                            None,
                        );
                        form.catalog_message = err.clone();
                    }
                    err
                }
            },
            Finish::PluginModels(res) => match res {
                Ok(models) => {
                    let count = models.len();
                    let msg = format!("插件目录返回 {count} 个模型，勾选后显式合并");
                    if let Some(form) = self.gen_ui.editor.as_mut() {
                        let rows =
                            discovery::project_plugin_discovery(&form.profile.models, &models);
                        form.set_discovery_results(
                            paida_feature_connect::DiscoverySource::PluginModels,
                            rows,
                            models,
                            msg.clone(),
                            None,
                        );
                    }
                    msg
                }
                Err(err) => {
                    if let Some(form) = self.gen_ui.editor.as_mut() {
                        form.connect_state.directory.set_error(
                            paida_feature_connect::DiscoverySource::PluginModels,
                            err.clone(),
                            None,
                        );
                        form.catalog_message = err.clone();
                    }
                    err
                }
            },
            Finish::Change(updated, result, selected) => {
                self.session.services = updated;
                if result.is_ok() {
                    self.refresh_capabilities();
                    if let Some(id) = selected {
                        self.edit_service(id);
                    } else {
                        self.seed_provider_editor();
                    }
                    let had_review = if let Some(review) = &mut self.gen_ui.review {
                        review.on_services_changed(&self.session.services);
                        true
                    } else {
                        false
                    };
                    if had_review {
                        self.refresh_review_plan();
                    }
                }
                result.err().unwrap_or_else(|| "已更新本机连接".into())
            }
        };
        if message.is_empty() {
            message = "请检查配置".into();
        }
        if let Some(form) = self.gen_ui.editor.as_mut() {
            form.status = message;
        }
        true
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub(super) enum SettingsAction {
    Save,
    Test,
    Catalog,
    DiscoverChat(ChatProtocol),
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
