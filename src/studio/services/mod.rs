//! Local-only settings and explicit consent. Neither the configuration store
//! nor editable credentials are reachable from dispatch::Operation.
use super::controls::{glyph, icon};
use super::*;
use paida_generation::{Capability, Catalogue};
use rune::{SecretString, TextEdit, row, text_input};
use std::sync::mpsc::{self, Receiver, TryRecvError};
mod form;
mod settings;
mod submit;
use form::{Auth, Form};
pub(super) use settings::settings_view;
use submit::Review;
pub(super) use submit::{confirmation_view, generate_control};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(in crate::studio) enum CreateMode {
    Image,
    Video,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[allow(dead_code)]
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
    Change(Catalogue, Result<(), String>, Option<String>),
}
#[derive(Default)]
pub(super) struct Services {
    page: Option<CreateMode>,
    editor: Option<Form>,
    pub review: Option<Review>,
    saving: Option<Receiver<Finish>>,
    top: usize,
    pub(super) last_result: Option<crate::canvas::Id>,
}
impl Services {
    pub fn page(&self) -> Option<CreateMode> {
        self.page
    }
    #[allow(dead_code)]
    pub fn open_page(&mut self, mode: CreateMode) {
        self.page = Some(mode);
    }
    pub fn close_page(&mut self) {
        self.page = None;
    }
    pub fn handoff_on_switch(&mut self, next: &mut Self) {
        next.page = None;
        next.review = None;
        next.last_result = self.last_result;
    }
    pub fn visible(&self) -> bool {
        self.editor.is_some() || self.review.is_some()
    }
    pub fn settings(&self) -> bool {
        self.editor.is_some()
    }
}
impl Studio {
    #[allow(dead_code)]
    pub(super) fn open_settings(&mut self, section: SettingsSection) {
        if self.shell.enabled {
            self.sync_text();
            self.bridge.menu = false;
            self.shell.settings_section = section;
            self.shell.preferences = true;
        } else if section == SettingsSection::Providers {
            self.configure();
        }
    }
    pub(super) fn gen_ui_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if self.gen_ui.visible() {
            if e.key == Key::Escape {
                self.close_service_dialog();
                tx.instant();
                return Some(true);
            }
            return Some(false);
        }
        None
    }
    pub(super) fn gen_ui_poll(&mut self, _clock: f64, _reduce: bool, tx: &mut Tx) -> bool {
        self.services_tick(tx)
    }
    pub(super) fn creation_page(&self, w: f32, h: f32) -> El {
        el().size(w, h).fill(c(tone::CANVAS))
    }
    pub(super) fn configure(&mut self) {
        self.sync_text();
        self.bridge.menu = false;
        self.deck.stop();
        self.reconcile();
        self.gen_ui.top = 0;
        if let Some(p) = self.session.services.profiles().first() {
            self.edit_service(p.id.clone());
        } else {
            self.gen_ui.editor = Some(Form::blank());
        }
    }
    fn edit_service(&mut self, id: String) {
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
        if self.gen_ui.editor.take().is_none() {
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
    fn apply_connection(&mut self, job: SettingsAction, tx: &mut Tx) {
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
            let profile = match editor.build() {
                Ok(p) => p,
                Err(e) => {
                    editor.status = e;
                    return;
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
            if job == SettingsAction::Test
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
                let execute = |key: Option<&str>| {
                    if job == SettingsAction::Test {
                        Finish::Probe(paida_generation::probe(&profile, key))
                    } else {
                        let result = next.save(profile, key, default_for);
                        Finish::Change(next, result, Some(id))
                    }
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
        editor.status = if job == SettingsAction::Test {
            "正在检查连接，不发起生成"
        } else {
            "正在更新设备设置"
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
            Finish::Change(updated, result, selected) => {
                self.session.services = updated;
                if result.is_ok() {
                    self.refresh_capabilities();
                    if let Some(id) = selected {
                        self.edit_service(id)
                    } else {
                        self.configure();
                    }
                    if let Some(review) = &mut self.gen_ui.review {
                        review.selected = None;
                    }
                }
                result.err().unwrap_or_else(|| "已更新本机连接".into())
            }
        };
        if message.is_empty() {
            message = "请检查配置".into()
        }
        if let Some(form) = self.gen_ui.editor.as_mut() {
            form.status = message
        }
        true
    }
}
#[derive(PartialEq, Eq, Clone, Copy)]
enum SettingsAction {
    Save,
    Test,
    Remove,
}

fn chip(key: &str, name: &str, w: f32, active: bool, act: impl Fn(&mut Studio) + 'static) -> El {
    row()
        .key(key.to_owned())
        .label(name.to_owned())
        .button_role()
        .center()
        .size(w, 33.)
        .radius(9.)
        .fill(c(if active {
            tone::ACCENT_SOFT
        } else {
            tone::PAPER
        }))
        .hover(c(tone::ACCENT_ACTIVE))
        .cursor(Cursor::Pointer)
        .child(label(name, 13., if active { tone::BLUE } else { tone::SECONDARY }).truncate())
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s);
            tx.instant();
        })
}

fn primary(
    key: &str,
    name: &str,
    icon: &str,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .key(key.to_owned())
        .label(name.to_owned())
        .button_role()
        .gap(7.)
        .center()
        .size(w, 37.)
        .radius(11.)
        .fill(c(tone::BLUE))
        .hover(c(tone::LINK))
        .cursor(Cursor::Pointer)
        .child(glyph(icon, 17., tone::ON_PRIMARY))
        .child(label(name, 14., tone::ON_PRIMARY))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s, tx);
            tx.instant();
        })
}
