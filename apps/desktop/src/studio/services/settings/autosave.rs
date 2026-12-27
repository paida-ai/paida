//! Autosave orchestration, template selection, model-level connectivity probes,
//! and background `Finish` result handling for Model Settings.
use super::super::{Auth, Field, Finish, Form, SettingsSection, Studio, discovery};
use super::state::{CatalogModalState, TemplateChoice, map_validation_error};
use super::toast::{ToastKind, ToastRetry};
use paida_generation::{Credential, CredentialStatus, Driver, ModelModality};
use rune::{SecretString, Tx};
use std::{
    sync::{atomic::AtomicBool, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::studio::services) enum PendingAfterSave {
    SwitchTo(String),
    SwitchSection(SettingsSection),
    TestModel(String),
    SelectTemplate(TemplateChoice),
}

pub(in crate::studio::services) struct SavingMeta {
    pub profile_id: String,
    pub is_save: bool,
    pub fingerprint: u64,
    pub saved_new_password: bool,
    pub saved_password_snapshot: Option<SecretString>,
    pub saved_cleared_key: bool,
    pub success_message: Option<String>,
}

impl SavingMeta {
    pub fn non_save(profile_id: String) -> Self {
        Self {
            profile_id,
            is_save: false,
            fingerprint: 0,
            saved_new_password: false,
            saved_password_snapshot: None,
            saved_cleared_key: false,
            success_message: None,
        }
    }
}

impl Studio {
    pub(in crate::studio::services) fn select_template(
        &mut self,
        kind: TemplateChoice,
        tx: &mut Tx,
    ) {
        self.gen_ui.picking_template = false;
        let managed = self.session.services.managed || self.session.services.issue.is_some();
        let should_flush = !managed
            && self.gen_ui.editor.as_ref().is_some_and(|ed| {
                ed.is_dirty()
                    && !(ed.profile.driver == Driver::Plugin
                        && ed.settings_state.staged_plugin.is_some())
                    && (ed.existing
                        || !ed.value(Field::Address).is_empty()
                        || !ed.value(Field::Name).is_empty())
            });
        if self.gen_ui.saving.is_some() {
            if should_flush {
                self.gen_ui.needs_resave = true;
            }
            self.gen_ui.pending_after_save = Some(PendingAfterSave::SelectTemplate(kind));
            tx.instant();
            return;
        }
        if should_flush {
            self.gen_ui.pending_after_save = Some(PendingAfterSave::SelectTemplate(kind));
            if self.maybe_autosave(tx) && self.gen_ui.saving.is_some() {
                return;
            }
            self.gen_ui.pending_after_save = None;
            if self
                .gen_ui
                .editor
                .as_ref()
                .is_some_and(|ed| !ed.field_errors.is_empty())
            {
                tx.instant();
                return;
            }
        }
        self.gen_ui.needs_resave = false;
        self.gen_ui.needs_resave_message = None;
        let (mut form, is_complete_preset) = match kind {
            TemplateChoice::ChatPreset(id) => (
                Form::from_chat_preset(id),
                id != "custom-chat" && id != "new-api",
            ),
            TemplateChoice::MediaPreset(id) => (
                Form::from_preset(id),
                id != "new-api" && id != "custom-chat",
            ),
            TemplateChoice::Blank(domain) => (Form::blank_for(domain), false),
        };
        self.gen_ui.active_kind = form.domain;
        let can_persist =
            is_complete_preset && paida_generation::validate_profile(&form.draft_profile()).is_ok();
        if can_persist {
            form.saved_fingerprint = form.current_fingerprint().wrapping_add(1);
            self.gen_ui.editor = Some(form);
            self.maybe_autosave(tx);
        } else {
            self.gen_ui.editor = Some(form);
            tx.instant();
        }
    }

    pub(in crate::studio::services) fn commit_models_feedback(&mut self, msg: String, tx: &mut Tx) {
        let is_blank_draft = self.gen_ui.editor.as_ref().is_some_and(|e| {
            !e.existing && e.value(Field::Address).is_empty() && e.value(Field::Name).is_empty()
        });
        if is_blank_draft {
            self.gen_ui.toasts.push_now(
                ToastKind::Success,
                format!("{msg}（填写名称和地址后将自动保存）"),
                None,
            );
        } else {
            self.maybe_autosave_with_message(tx, Some(msg));
        }
    }

    pub(in crate::studio::services) fn maybe_autosave(&mut self, tx: &mut Tx) -> bool {
        self.maybe_autosave_with_message(tx, None)
    }

    pub(in crate::studio::services) fn maybe_autosave_with_message(
        &mut self,
        tx: &mut Tx,
        success_message: Option<String>,
    ) -> bool {
        if self.session.services.managed || self.session.services.issue.is_some() {
            return false;
        }
        let Some(editor) = self.gen_ui.editor.as_mut() else {
            return false;
        };
        if !editor.is_dirty() {
            return true;
        }
        // Never autosave an unconfirmed JS plugin preview.
        if editor.profile.driver == Driver::Plugin
            && (editor.settings_state.staged_plugin.is_some()
                || editor.staged_plugin_profile.is_some())
        {
            return false;
        }
        // Blank draft stays quietly unsaved without an error toast.
        if !editor.existing
            && editor.value(Field::Address).is_empty()
            && editor.value(Field::Name).is_empty()
        {
            return false;
        }
        if self.gen_ui.saving.is_some() {
            self.gen_ui.needs_resave = true;
            if success_message.is_some() {
                self.gen_ui.needs_resave_message = success_message;
            }
            return false;
        }
        let id = editor.profile.id.clone();
        let draft_url = editor
            .value(Field::Address)
            .trim_end_matches('/')
            .to_owned();
        let draft_cred = editor.draft_profile().credential;
        let has_new_password = !editor.password.is_empty();
        if has_new_password {
            editor.api_key_cleared = false;
        }
        if editor.existing
            && !has_new_password
            && !editor.api_key_cleared
            && let Some(persisted) = self.session.services.profiles().iter().find(|p| p.id == id)
            && persisted.base_url != draft_url
            && persisted.credential.is_some()
            && persisted.credential == draft_cred
        {
            let msg = "更改服务地址后请重新填写或清除 API Key".to_owned();
            editor.field_errors.insert(Field::Address, msg.clone());
            editor.status = msg.clone();
            self.gen_ui.toasts.clear_pending();
            self.gen_ui
                .toasts
                .push(ToastKind::Error, msg, None, Instant::now());
            self.gen_ui.pending_after_save = None;
            tx.wake_after(Duration::from_millis(200));
            tx.instant();
            return false;
        }
        let profile = match editor.build() {
            Ok(p) => p,
            Err(err) => {
                if let Some(field) = map_validation_error(&err) {
                    editor.field_errors.insert(field, err.clone());
                }
                editor.status = err.clone();
                self.gen_ui.toasts.clear_pending();
                self.gen_ui.toasts.push(
                    ToastKind::Error,
                    err,
                    Some(ToastRetry::Save),
                    Instant::now(),
                );
                self.gen_ui.pending_after_save = None;
                tx.wake_after(Duration::from_millis(200));
                tx.instant();
                return false;
            }
        };
        editor.field_errors.clear();
        let fp = editor.current_fingerprint();
        let default_for = editor.changed_default.then_some(editor.default_for);
        let password = editor.resolve_save_password();
        let password_snapshot = editor.resolve_save_password();
        let saved_new_password = password.is_some();
        let saved_cleared_key = editor.api_key_cleared && !saved_new_password;
        let mut next = self.session.services.clone();
        let wake = self.waker.clone();
        let (send, rx) = mpsc::channel();
        let save_id = id.clone();
        std::thread::spawn(move || {
            let result = if let Some(secret) = password {
                secret.expose_secret(|v| next.save(profile, Some(v), default_for))
            } else {
                next.save(profile, None, default_for)
            };
            let _ = send.send(Finish::Change(next, result, Some(save_id)));
            if let Some(w) = wake {
                w();
            }
        });
        self.gen_ui.saving = Some(rx);
        self.gen_ui.saving_meta = Some(SavingMeta {
            profile_id: id,
            is_save: true,
            fingerprint: fp,
            saved_new_password,
            saved_password_snapshot: password_snapshot,
            saved_cleared_key,
            success_message,
        });
        self.gen_ui.toasts.clear_pending();
        self.gen_ui
            .toasts
            .push(ToastKind::Pending, "正在保存配置…", None, Instant::now());
        editor.status = "正在保存配置…".into();
        tx.wake_after(Duration::from_millis(120));
        tx.instant();
        true
    }

    pub(in crate::studio::services) fn switch_provider(&mut self, target_id: String, tx: &mut Tx) {
        if let Some(ed) = self.gen_ui.editor.as_mut()
            && ed.profile.id != target_id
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
        let save_in_flight = self.gen_ui.saving.is_some()
            && self.gen_ui.saving_meta.as_ref().is_some_and(|m| m.is_save);
        if save_in_flight {
            self.gen_ui.pending_after_save = Some(PendingAfterSave::SwitchTo(target_id));
            return;
        }
        let should_flush = self.gen_ui.editor.as_ref().is_some_and(|ed| {
            ed.profile.id != target_id
                && ed.is_dirty()
                && !(ed.profile.driver == Driver::Plugin
                    && (ed.settings_state.staged_plugin.is_some()
                        || ed.staged_plugin_profile.is_some()))
                && (ed.existing
                    || !ed.value(Field::Address).is_empty()
                    || !ed.value(Field::Name).is_empty())
        });
        if should_flush {
            if self.gen_ui.saving.is_some() {
                self.gen_ui.pending_after_save = Some(PendingAfterSave::SwitchTo(target_id));
                self.gen_ui.needs_resave = true;
                return;
            }
            self.gen_ui.pending_after_save = Some(PendingAfterSave::SwitchTo(target_id.clone()));
            if !self.maybe_autosave(tx) {
                self.gen_ui.pending_after_save = None;
                self.edit_service(target_id);
            }
        } else {
            self.edit_service(target_id);
            tx.instant();
        }
    }

    pub(in crate::studio::services) fn test_model(&mut self, model_id: &str, tx: &mut Tx) {
        if self.gen_ui.saving.is_some() {
            return;
        }
        if self.session.services.issue.is_some() {
            self.gen_ui.toasts.clear_pending();
            self.gen_ui.toasts.push(
                ToastKind::Error,
                "服务配置文件无效，请修复后再测试连接",
                None,
                Instant::now(),
            );
            tx.wake_after(Duration::from_millis(200));
            tx.instant();
            return;
        }
        let Some(editor) = self.gen_ui.editor.as_ref() else {
            return;
        };
        if editor.is_dirty() {
            self.gen_ui.pending_after_save = Some(PendingAfterSave::TestModel(model_id.to_owned()));
            if !self.maybe_autosave(tx) {
                self.gen_ui.pending_after_save = None;
            }
            return;
        }
        let profile = editor.profile.clone();
        if !profile.enabled {
            self.gen_ui.toasts.clear_pending();
            self.gen_ui.toasts.push(
                ToastKind::Error,
                "供应商已停用，无法测试连接",
                None,
                Instant::now(),
            );
            tx.wake_after(Duration::from_millis(200));
            tx.instant();
            return;
        }
        let Some(model) = profile.models.iter().find(|m| m.id == model_id).cloned() else {
            self.gen_ui.toasts.clear_pending();
            self.gen_ui
                .toasts
                .push(ToastKind::Error, "模型已移除", None, Instant::now());
            tx.wake_after(Duration::from_millis(200));
            tx.instant();
            return;
        };
        let display = model.display_name().to_owned();
        let profile_id = profile.id.clone();
        let password = editor.resolve_save_password();
        let wake = self.waker.clone();
        let (send, rx) = mpsc::channel();
        let model_display = display.clone();
        std::thread::spawn(move || {
            let run = |key: Option<&str>| {
                if model.modality == ModelModality::Text && profile.driver != Driver::Plugin {
                    let proto = profile.effective_chat_protocol();
                    let max_out = model.text_model.as_ref().and_then(|t| t.max_output_tokens);
                    let stop = AtomicBool::new(false);
                    paida_generation::chat::probe_model(
                        &profile, proto, &model.id, max_out, key, &stop,
                    )
                } else {
                    match paida_generation::probe_catalog(&profile, key) {
                        Ok(cat) => {
                            if cat.models.is_empty() || cat.models.iter().any(|c| c.id == model.id)
                            {
                                Ok(())
                            } else {
                                Err(format!("服务可连接，但模型目录中未找到 {}", model.id))
                            }
                        }
                        Err(err) => Err(err.message),
                    }
                }
            };
            let res = if let Some(secret) = password {
                secret.expose_secret(|v| run(Some(v)))
            } else {
                run(None)
            };
            let _ = send.send(Finish::ModelProbe(model.id.clone(), model_display, res));
            if let Some(w) = wake {
                w();
            }
        });
        self.gen_ui.saving = Some(rx);
        self.gen_ui.saving_meta = Some(SavingMeta::non_save(profile_id));
        self.gen_ui.toasts.clear_pending();
        self.gen_ui.toasts.push(
            ToastKind::Pending,
            format!("正在测试模型 {display}…"),
            None,
            Instant::now(),
        );
        tx.wake_after(Duration::from_millis(120));
        tx.instant();
    }

    pub(in crate::studio::services) fn handle_settings_finish(
        &mut self,
        reply: Finish,
        tx: &mut Tx,
    ) {
        if let Finish::Change(updated, result, selected) = reply {
            let meta = self.gen_ui.saving_meta.take();
            self.finish_change(meta, updated, result, selected, tx);
            return;
        }
        let meta = self.gen_ui.saving_meta.take();
        let mut needs_resave = std::mem::take(&mut self.gen_ui.needs_resave);
        // Preserve queued template selection, and preserve SwitchTo/SwitchSection when flushing a pending resave.
        let queued = match self.gen_ui.pending_after_save.take() {
            Some(PendingAfterSave::SelectTemplate(choice)) => {
                Some(PendingAfterSave::SelectTemplate(choice))
            }
            Some(PendingAfterSave::SwitchTo(target_id)) if needs_resave => {
                Some(PendingAfterSave::SwitchTo(target_id))
            }
            Some(PendingAfterSave::SwitchSection(sec)) => {
                Some(PendingAfterSave::SwitchSection(sec))
            }
            _ => None,
        };
        let matches_editor = meta.as_ref().is_some_and(|m| {
            self.gen_ui
                .editor
                .as_ref()
                .is_some_and(|ed| ed.profile.id == m.profile_id)
        });
        let now = Instant::now();
        self.gen_ui.toasts.clear_pending();
        let message = match reply {
            Finish::Probe(res) => match res {
                Ok(msg) => {
                    self.gen_ui
                        .toasts
                        .push(ToastKind::ConnectivitySuccess, msg.clone(), None, now);
                    msg
                }
                Err(err) => {
                    self.gen_ui.toasts.push(
                        ToastKind::Error,
                        err.clone(),
                        matches_editor.then_some(ToastRetry::TestProvider),
                        now,
                    );
                    err
                }
            },
            Finish::ModelProbe(model_id, display, res) => match res {
                Ok(()) => {
                    let msg = format!("模型 {display} 连接测试通过");
                    self.gen_ui
                        .toasts
                        .push(ToastKind::ConnectivitySuccess, msg.clone(), None, now);
                    msg
                }
                Err(err) => {
                    self.gen_ui.toasts.push(
                        ToastKind::Error,
                        err.clone(),
                        matches_editor.then_some(ToastRetry::TestModel(model_id)),
                        now,
                    );
                    err
                }
            },
            Finish::Catalog(res) => match res {
                Ok(cat) => {
                    if !cat.models.is_empty() {
                        let count = cat.models.len();
                        let blocked = matches_editor
                            && self.gen_ui.editor.as_ref().is_some_and(|form| {
                                self.gen_ui.picking_template || form.model_modal.is_some()
                            });
                        if matches_editor && let Some(form) = self.gen_ui.editor.as_mut() {
                            form.catalog_models = cat.models.clone();
                            form.catalog_message = cat.message.clone();
                            form.status_hint = cat.hint;
                            form.reconcile_unlisted();
                            if !self.session.services.managed
                                && form.refresh_catalog_entries(&cat.models)
                            {
                                needs_resave = true;
                            }
                            if !blocked {
                                form.clear_blur_tracking();
                                form.catalog_modal = Some(CatalogModalState::from_catalog(
                                    &form.profile.models,
                                    cat.models,
                                ));
                            }
                        }
                        if blocked {
                            self.gen_ui.toasts.push(
                                ToastKind::Success,
                                format!("目录已拉取（{count} 个模型）"),
                                None,
                                now,
                            );
                        }
                    } else {
                        if matches_editor && let Some(form) = self.gen_ui.editor.as_mut() {
                            form.catalog_models = Vec::new();
                            form.catalog_message = cat.message.clone();
                            form.status_hint = cat.hint;
                        }
                        self.gen_ui
                            .toasts
                            .push(ToastKind::Success, cat.message.clone(), None, now);
                    }
                    cat.message
                }
                Err(err) => {
                    if matches_editor && let Some(form) = self.gen_ui.editor.as_mut() {
                        form.catalog_message = err.message.clone();
                        form.status_hint = err
                            .status
                            .map(|st| paida_generation::probe_hint(st).to_owned());
                    }
                    self.gen_ui.toasts.push(
                        ToastKind::Error,
                        err.message.clone(),
                        matches_editor.then_some(ToastRetry::Catalog),
                        now,
                    );
                    err.message
                }
            },
            Finish::ChatCatalog(res) => match res {
                Ok(models) => {
                    if !models.is_empty() {
                        let count = models.len();
                        let msg = format!("已连接，返回 {count} 个模型");
                        let blocked = matches_editor
                            && self.gen_ui.editor.as_ref().is_some_and(|form| {
                                self.gen_ui.picking_template || form.model_modal.is_some()
                            });
                        if matches_editor && let Some(form) = self.gen_ui.editor.as_mut() {
                            form.catalog_models = models
                                .iter()
                                .map(|m| paida_generation::CatalogModel {
                                    id: m.id.clone(),
                                    display_name: (!m.label.trim().is_empty())
                                        .then(|| m.label.clone()),
                                    owned_by: m.owned_by.clone(),
                                    discovered: None,
                                })
                                .collect();
                            form.catalog_message = msg.clone();
                            form.status_hint = None;
                            form.reconcile_unlisted();
                            if !blocked {
                                let proto = form.profile.effective_chat_protocol();
                                if !self.session.services.managed
                                    && form.refresh_text_directory(&models)
                                {
                                    needs_resave = true;
                                }
                                form.clear_blur_tracking();
                                form.catalog_modal = Some(CatalogModalState::from_chat_models(
                                    &form.profile,
                                    proto,
                                    models,
                                ));
                            }
                        }
                        if blocked {
                            self.gen_ui.toasts.push(
                                ToastKind::Success,
                                format!("目录已拉取（{count} 个模型）"),
                                None,
                                now,
                            );
                        }
                        msg
                    } else {
                        let msg = "已连接，未返回对话模型".to_owned();
                        if matches_editor && let Some(form) = self.gen_ui.editor.as_mut() {
                            form.catalog_models = Vec::new();
                            form.catalog_message = msg.clone();
                            form.status_hint = None;
                        }
                        self.gen_ui
                            .toasts
                            .push(ToastKind::Success, msg.clone(), None, now);
                        msg
                    }
                }
                Err(err) => {
                    if matches_editor && let Some(form) = self.gen_ui.editor.as_mut() {
                        form.catalog_message = err.clone();
                        form.status_hint = None;
                    }
                    self.gen_ui.toasts.push(
                        ToastKind::Error,
                        err.clone(),
                        matches_editor.then_some(ToastRetry::Catalog),
                        now,
                    );
                    err
                }
            },
            Finish::PluginModels(res) => match res {
                Ok(models) => {
                    let count = models.len();
                    let is_empty = models.is_empty();
                    let msg = if is_empty {
                        "插件目录未返回模型".into()
                    } else {
                        format!("插件目录返回 {count} 个模型，勾选后显式合并")
                    };
                    let blocked = !is_empty
                        && matches_editor
                        && self.gen_ui.editor.as_ref().is_some_and(|form| {
                            self.gen_ui.picking_template || form.model_modal.is_some()
                        });
                    if matches_editor && let Some(form) = self.gen_ui.editor.as_mut() {
                        let rows =
                            discovery::project_plugin_discovery(&form.profile.models, &models);
                        form.set_discovery_results(
                            paida_feature_connect::DiscoverySource::PluginModels,
                            rows,
                            models.clone(),
                            msg.clone(),
                            None,
                        );
                        if !is_empty && !blocked {
                            form.clear_blur_tracking();
                            form.catalog_modal = Some(CatalogModalState::from_plugin_models(
                                &form.profile.models,
                                models,
                            ));
                        }
                    }
                    if is_empty || !matches_editor {
                        self.gen_ui
                            .toasts
                            .push(ToastKind::Success, msg.clone(), None, now);
                    } else if blocked {
                        self.gen_ui.toasts.push(
                            ToastKind::Success,
                            format!("目录已拉取（{count} 个模型）"),
                            None,
                            now,
                        );
                    }
                    msg
                }
                Err(err) => {
                    if matches_editor && let Some(form) = self.gen_ui.editor.as_mut() {
                        form.connect_state.directory.set_error(
                            paida_feature_connect::DiscoverySource::PluginModels,
                            err.clone(),
                            None,
                        );
                        form.catalog_message = err.clone();
                    }
                    self.gen_ui.toasts.push(
                        ToastKind::Error,
                        err.clone(),
                        matches_editor.then_some(ToastRetry::Catalog),
                        now,
                    );
                    err
                }
            },
            Finish::Change(..) => unreachable!(),
        };
        if matches_editor && let Some(form) = self.gen_ui.editor.as_mut() {
            form.status = if message.is_empty() {
                "请检查配置".into()
            } else {
                message
            };
        }
        match queued {
            Some(PendingAfterSave::SelectTemplate(choice)) => {
                self.select_template(choice, tx);
            }
            Some(PendingAfterSave::SwitchTo(target_id)) => {
                if needs_resave && self.gen_ui.saving.is_none() {
                    self.gen_ui.pending_after_save =
                        Some(PendingAfterSave::SwitchTo(target_id.clone()));
                    let msg = self.gen_ui.needs_resave_message.take();
                    if !self.maybe_autosave_with_message(tx, msg) || self.gen_ui.saving.is_none() {
                        self.gen_ui.pending_after_save = None;
                        self.edit_service(target_id);
                    }
                } else {
                    self.edit_service(target_id);
                }
            }
            Some(PendingAfterSave::SwitchSection(sec)) => {
                if needs_resave && self.gen_ui.saving.is_none() {
                    self.gen_ui.pending_after_save = Some(PendingAfterSave::SwitchSection(sec));
                    let msg = self.gen_ui.needs_resave_message.take();
                    if !self.maybe_autosave_with_message(tx, msg) || self.gen_ui.saving.is_none() {
                        self.gen_ui.pending_after_save = None;
                        self.open_settings(sec);
                    }
                } else {
                    self.open_settings(sec);
                }
            }
            _ if needs_resave && self.gen_ui.saving.is_none() => {
                let msg = self.gen_ui.needs_resave_message.take();
                self.maybe_autosave_with_message(tx, msg);
            }
            _ => {}
        }
    }

    pub(in crate::studio::services) fn finish_change(
        &mut self,
        meta: Option<SavingMeta>,
        updated: paida_generation::Catalogue,
        result: Result<(), String>,
        selected: Option<String>,
        tx: &mut Tx,
    ) {
        self.session.services = updated;
        self.gen_ui.toasts.clear_pending();
        let now = Instant::now();
        let is_remove = selected.is_none();
        if result.is_ok() {
            self.refresh_capabilities();
            let ok_msg = meta
                .as_ref()
                .and_then(|m| m.success_message.clone())
                .unwrap_or_else(|| {
                    if is_remove {
                        "已移除供应商".into()
                    } else {
                        "配置已保存".into()
                    }
                });
            let mut still_dirty_same_editor = false;
            if let Some(id) = selected {
                let persisted = self
                    .session
                    .services
                    .profiles()
                    .iter()
                    .find(|p| p.id == id)
                    .cloned();
                let selected_default = persisted.as_ref().is_some_and(|p| {
                    p.capabilities.iter().all(|c| {
                        self.session
                            .services
                            .resolve(*c, None)
                            .is_ok_and(|x| x.id == id)
                    })
                });
                if let Some(p) = persisted
                    && let Some(edit) = self.gen_ui.editor.as_mut()
                    && edit.profile.id == id
                {
                    let pw_matches = meta.as_ref().is_some_and(|m| {
                        if m.saved_new_password {
                            m.saved_password_snapshot
                                .as_ref()
                                .is_some_and(|snap| edit.password.ct_eq_secret(snap))
                        } else {
                            edit.password.is_empty()
                        }
                    });
                    let untouched = meta.as_ref().is_some_and(|m| {
                        m.profile_id == id
                            && edit.current_fingerprint() == m.fingerprint
                            && pw_matches
                            && !edit.renaming
                    });
                    if untouched {
                        let clear_pw = meta.as_ref().is_some_and(|m| m.saved_new_password);
                        edit.default_for = selected_default;
                        edit.mark_saved(p, clear_pw);
                    } else {
                        edit.existing = true;
                        let saved_new_pw = meta.as_ref().is_some_and(|m| m.saved_new_password);
                        let saved_cleared = meta.as_ref().is_some_and(|m| m.saved_cleared_key);
                        if saved_new_pw
                            && !pw_matches
                            && edit.api_key_cleared
                            && edit.password.is_empty()
                        {
                            // User explicitly cleared the API key while the password save was in flight.
                            edit.profile.credential = None;
                            edit.cred_status = CredentialStatus::None;
                            edit.api_key_cleared = true;
                            edit.auth = Auth::None;
                        } else {
                            edit.profile.credential = p.credential.clone();
                            edit.cred_status = edit
                                .profile
                                .credential
                                .as_ref()
                                .map_or(CredentialStatus::None, Credential::status);
                            if saved_new_pw {
                                if pw_matches {
                                    edit.password.clear_and_hide();
                                }
                                edit.api_key_cleared = false;
                                edit.auth = Auth::Password;
                            } else if saved_cleared && edit.password.is_empty() {
                                edit.api_key_cleared = false;
                                edit.auth = Auth::None;
                            }
                        }
                        if edit.default_for == selected_default {
                            edit.changed_default = false;
                        }
                        if let Some(m) = meta.as_ref() {
                            edit.saved_fingerprint = m.fingerprint;
                        }
                        still_dirty_same_editor = edit.is_dirty();
                    }
                    edit.status = ok_msg.clone();
                } else if self.gen_ui.editor.is_none() {
                    self.edit_service(id);
                }
            } else {
                self.seed_provider_editor_for(self.gen_ui.active_kind);
            }
            let refresh_review = if let Some(review) = &mut self.gen_ui.review {
                review.on_services_changed(&self.session.services);
                // A mask or projection was approved against a specific
                // connection, model and original. Require a new user preview.
                review.operation.is_none()
            } else {
                false
            };
            if refresh_review {
                self.refresh_review_plan();
            }
            self.gen_ui
                .toasts
                .push(ToastKind::Success, ok_msg, None, now);
            if still_dirty_same_editor && self.gen_ui.pending_after_save.is_some() {
                let msg = self.gen_ui.needs_resave_message.take();
                if !self.maybe_autosave_with_message(tx, msg)
                    && let Some(next_op) = self.gen_ui.pending_after_save.take()
                {
                    match next_op {
                        PendingAfterSave::SwitchTo(target_id) => self.edit_service(target_id),
                        PendingAfterSave::SwitchSection(sec) => self.open_settings(sec),
                        PendingAfterSave::SelectTemplate(choice) => {
                            self.select_template(choice, tx)
                        }
                        PendingAfterSave::TestModel(_) => {}
                    }
                }
            } else if let Some(next_op) = self.gen_ui.pending_after_save.take() {
                match next_op {
                    PendingAfterSave::SwitchTo(target_id) => self.edit_service(target_id),
                    PendingAfterSave::SwitchSection(sec) => self.open_settings(sec),
                    PendingAfterSave::TestModel(model_id) => self.test_model(&model_id, tx),
                    PendingAfterSave::SelectTemplate(choice) => self.select_template(choice, tx),
                }
            }
            if std::mem::take(&mut self.gen_ui.needs_resave) && self.gen_ui.saving.is_none() {
                let msg = self.gen_ui.needs_resave_message.take();
                self.maybe_autosave_with_message(tx, msg);
            }
        } else {
            self.gen_ui.pending_after_save = None;
            self.gen_ui.needs_resave = false;
            self.gen_ui.needs_resave_message = None;
            let err_msg = result.err().unwrap_or_else(|| "保存失败".into());
            if let Some(edit) = self.gen_ui.editor.as_mut()
                && meta
                    .as_ref()
                    .is_some_and(|m| m.profile_id == edit.profile.id)
            {
                edit.status = err_msg.clone();
            }
            self.gen_ui.toasts.push(
                ToastKind::Error,
                err_msg,
                (!is_remove).then_some(ToastRetry::Save),
                now,
            );
        }
    }
}
