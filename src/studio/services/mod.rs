//! Local-only settings, standalone Creation workspace, and explicit consent.
//! Neither the configuration store nor editable credentials are reachable from dispatch::Operation.
use super::controls::{glyph, icon};
use super::*;
use paida_generation::{Capability, CatalogProbe, Catalogue, GenError, ModelSource};
use rune::{SecretString, TextEdit, row, text_input};
use std::sync::mpsc::{self, Receiver, TryRecvError};

mod creation;
mod form;
mod settings;
mod submit;
mod widgets;

pub(in crate::studio) use creation::HistoryStatus;
use form::{Auth, Field, Form};
pub(super) use settings::{providers_pane, settings_view};
use submit::Review;
pub(super) use submit::{confirmation_view, generate_control};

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
    pub provider_filter: usize,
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
            provider_filter: 0,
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
        // Keep standalone generation tasks and temporary results alive across tab switches.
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
            // Let project tab shortcuts fall through to `shell_key`.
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
        )
    }

    pub(super) fn apply_connection(&mut self, job: SettingsAction, tx: &mut Tx) {
        if self.gen_ui.saving.is_some() {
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
            let profile = if job == SettingsAction::Catalog {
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
            if matches!(job, SettingsAction::Test | SettingsAction::Catalog)
                && editor.existing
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
                        Finish::Catalog(paida_generation::probe_catalog(&profile, key))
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
            Finish::Change(updated, result, selected) => {
                self.session.services = updated;
                if result.is_ok() {
                    self.refresh_capabilities();
                    if let Some(id) = selected {
                        self.edit_service(id)
                    } else {
                        self.seed_provider_editor();
                    }
                    if let Some(review) = &mut self.gen_ui.review {
                        review.selected = None;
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
