//! Regression tests for Task 3 concurrency, credential sync, plugin sandbox
//! routing, template queueing, default-model preservation, and standalone Escape.
use super::super::{Auth, Field, Finish, Form, SettingsSection, Studio};
use super::autosave::{PendingAfterSave, SavingMeta};
use super::state::{CatalogModalState, ModelModalState, TemplateChoice};
use super::toast::ToastKind;
use paida_generation::{
    AudioControl, Capability, CatalogModel, CatalogProbe, Catalogue, Credential, Driver,
    ModelEntry, ModelModality, ModelSource, Profile, ProviderKind, Settings, TextModel,
    chat::ChatProtocol, install_plugin,
};
use rune::{Env, Key, KeyEvent, Mods, Runtime, SecretString, TextEdit};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct ConfigEnvGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    prev: Option<std::ffi::OsString>,
    dir: PathBuf,
}

impl ConfigEnvGuard {
    fn new(tag: &str) -> Self {
        let lock = super::state_tests::env_lock();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("paida-s12-reg-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("generation.json");
        let prev = std::env::var_os("PAIDA_GENERATION_CONFIG");
        // Safety: serialized by shared `state_tests::env_lock()` for test isolation.
        unsafe {
            std::env::set_var("PAIDA_GENERATION_CONFIG", &path);
        }
        Self {
            _lock: lock,
            prev,
            dir,
        }
    }
}

impl Drop for ConfigEnvGuard {
    fn drop(&mut self) {
        // Safety: serialized by shared `state_tests::env_lock()` for test isolation.
        unsafe {
            match self.prev.take() {
                Some(v) => std::env::set_var("PAIDA_GENERATION_CONFIG", v),
                None => std::env::remove_var("PAIDA_GENERATION_CONFIG"),
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

type TestAction = Box<dyn FnOnce(&mut Studio, &mut rune::Tx)>;

thread_local! {
    static NEXT_REG_ACTION: std::cell::RefCell<Option<TestAction>> = const { std::cell::RefCell::new(None) };
}

fn reg_view(s: &Studio, cx: &mut rune::Cx<Studio>) -> rune::El {
    let base = crate::studio::view(s, cx);
    let [_, _, w, h] = cx.visible_viewport();
    rune::el()
        .size(w, h)
        .child(base)
        .child(
            rune::el()
                .key("reg-dispatch")
                .size(8., 8.)
                .absolute(0., 0.)
                .hit()
                .on_press(|s: &mut Studio, tx: &mut rune::Tx| {
                    if let Some(cb) = NEXT_REG_ACTION.with(|slot| slot.borrow_mut().take()) {
                        cb(s, tx);
                    }
                }),
        )
        .child(
            rune::el()
                .key("reg-tick")
                .size(8., 8.)
                .absolute(12., 0.)
                .hit()
                .on_press(|s: &mut Studio, tx: &mut rune::Tx| {
                    s.services_tick(tx);
                }),
        )
}

fn dispatch_tx(
    dir: PathBuf,
    catalogue: Catalogue,
    setup: impl FnOnce(&mut Studio),
    action: impl FnOnce(&mut Studio, &mut rune::Tx) + 'static,
) -> Runtime<Studio> {
    let mut studio = Studio::home(dir);
    let section = match catalogue.profiles().first().map(Profile::effective_kind) {
        Some(paida_generation::ProviderKind::Media) => super::super::SettingsSection::MediaModels,
        _ => super::super::SettingsSection::TextModels,
    };
    studio.session.services = catalogue;
    studio.open_settings(section);
    setup(&mut studio);
    NEXT_REG_ACTION.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(action));
    });
    let mut rt = Runtime::new(studio, reg_view, (1280., 800.), Env::new(true, 1.));
    rt.frame(0.02);
    rt.pointer_move(4., 4.);
    rt.pointer_down(4., 4.);
    rt.pointer_up(4., 4.);
    rt.frame(0.02);
    rt
}

fn wait_for_idle(rt: &mut Runtime<Studio>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        rt.pointer_move(16., 4.);
        rt.pointer_down(16., 4.);
        rt.pointer_up(16., 4.);
        rt.frame(0.02);
        if rt.state.gen_ui.saving.is_none() {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out waiting for background task");
}

fn chat_profile(id: &str, name: &str, url: &str) -> Profile {
    let mut p = Profile::new(Driver::Openai, id.into());
    p.name = name.into();
    p.base_url = url.into();
    p.capabilities = vec![Capability::Chat];
    p.model = "gpt-test".into();
    let mut m = ModelEntry::new("gpt-test".into(), ModelModality::Text);
    m.text_model = Some(TextModel {
        protocol: ChatProtocol::ChatCompletions,
        ..Default::default()
    });
    p.models = vec![m];
    p
}

#[test]
fn stale_non_save_reply_never_mutates_switched_editor_or_sets_retry() {
    let guard = ConfigEnvGuard::new("stale-non-save");
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![
            chat_profile("old-id", "旧服务", "https://old.example/v1"),
            chat_profile("new-id", "新服务", "https://new.example/v1"),
        ],
        defaults: Default::default(),
    })
    .unwrap();

    // Non-save Catalog in flight for old-id -> switching to new-id must NOT park pending_after_save.
    let rt = dispatch_tx(
        guard.dir.clone(),
        cat,
        |s| {
            let (_tx, rx) = mpsc::channel();
            s.gen_ui.saving = Some(rx);
            s.gen_ui.saving_meta = Some(SavingMeta::non_save("old-id".into()));
        },
        |s, tx| {
            s.switch_provider("new-id".into(), tx);
            assert!(s.gen_ui.pending_after_save.is_none());
            assert_eq!(s.gen_ui.editor.as_ref().unwrap().profile.id, "new-id");
            // Stale Ok catalog reply for old-id must not open modal on new-id.
            s.gen_ui.saving = None;
            s.gen_ui.saving_meta = Some(SavingMeta::non_save("old-id".into()));
            s.gen_ui.pending_after_save = Some(PendingAfterSave::TestModel("gpt-test".into()));
            s.handle_settings_finish(
                Finish::Catalog(Ok(CatalogProbe {
                    status: 200,
                    message: "old catalog".into(),
                    models: vec![CatalogModel {
                        id: "stale-model".into(),
                        display_name: None,
                        owned_by: None,
                        discovered: None,
                    }],
                    hint: None,
                })),
                tx,
            );
            assert!(s.gen_ui.pending_after_save.is_none());
            // Stale Err reply must omit Retry so clicking Retry won't hit new-id.
            s.gen_ui.saving_meta = Some(SavingMeta::non_save("old-id".into()));
            s.handle_settings_finish(
                Finish::Catalog(Err(paida_generation::GenError::unknown("err", "old fail"))),
                tx,
            );
        },
    );
    let ed = rt.state.gen_ui.editor.as_ref().unwrap();
    assert_eq!(ed.profile.id, "new-id");
    assert!(ed.catalog_modal.is_none());
    assert!(ed.catalog_message.is_empty());
    assert!(ed.status.is_empty());
    let err_toast = rt
        .state
        .gen_ui
        .toasts
        .items()
        .iter()
        .find(|t| matches!(t.kind, ToastKind::Error))
        .unwrap();
    assert!(err_toast.retry.is_none());
}

#[test]
fn finish_change_preserves_other_editor_and_flushes_newer_edits_before_switch() {
    let guard = ConfigEnvGuard::new("flush-newer");
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![
            chat_profile("sw-1", "一", "https://one.example/v1"),
            chat_profile("sw-2", "二", "https://two.example/v1"),
        ],
        defaults: Default::default(),
    })
    .unwrap();

    // Case A: save for sw-1 finishes while editor already shows sw-2 -> stay on sw-2.
    let rt_a = dispatch_tx(
        guard.dir.clone(),
        cat.clone(),
        |s| {
            s.edit_service("sw-2".into());
        },
        |s, tx| {
            let meta = SavingMeta {
                profile_id: "sw-1".into(),
                is_save: true,
                fingerprint: 1,
                saved_new_password: false,
                saved_password_snapshot: None,
                saved_cleared_key: false,
                success_message: None,
            };
            s.finish_change(Some(meta), s.session.services.clone(), Ok(()), Some("sw-1".into()), tx);
        },
    );
    assert_eq!(rt_a.state.gen_ui.editor.as_ref().unwrap().profile.id, "sw-2");

    // Case B: user edited sw-1 again while first save was in-flight with pending SwitchTo("sw-2").
    let mut rt_b = dispatch_tx(
        guard.dir.clone(),
        cat,
        |s| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            ed.fields[Field::Name as usize] = TextEdit::new("第一次保存");
        },
        |s, tx| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            let fp1 = ed.current_fingerprint();
            let mut first_saved = s.session.services.clone();
            let mut p1 = first_saved.profiles()[0].clone();
            p1.name = "第一次保存".into();
            first_saved.save(p1, None, None).unwrap();
            // Simulate newer in-flight edit before first save completes.
            ed.fields[Field::Name as usize] = TextEdit::new("第二次保存");
            s.gen_ui.pending_after_save = Some(PendingAfterSave::SwitchTo("sw-2".into()));
            let meta = SavingMeta {
                profile_id: "sw-1".into(),
                is_save: true,
                fingerprint: fp1,
                saved_new_password: false,
                saved_password_snapshot: None,
                saved_cleared_key: false,
                success_message: None,
            };
            s.finish_change(Some(meta), first_saved, Ok(()), Some("sw-1".into()), tx);
        },
    );
    wait_for_idle(&mut rt_b, Duration::from_secs(3));
    assert_eq!(rt_b.state.session.services.profiles()[0].name, "第二次保存");
    assert_eq!(rt_b.state.gen_ui.editor.as_ref().unwrap().profile.id, "sw-2");
}

#[test]
fn finish_change_when_untouched_false_syncs_credential_state_correctly() {
    let guard = ConfigEnvGuard::new("cred-sync");
    let mut prof = chat_profile("cred-1", "初始", "https://api.example.com/v1");
    prof.credential = Some(Credential::Env("OLD_ENV".into()));
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![prof],
        defaults: Default::default(),
    })
    .unwrap();

    // A: saved_new_password=true & password unchanged -> clears password, sets Auth::Password.
    let rt_a = dispatch_tx(
        guard.dir.clone(),
        cat.clone(),
        |s| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            ed.password.replace_str("sk-first");
            ed.api_key_cleared = true;
        },
        |s, tx| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            let fp = ed.current_fingerprint();
            ed.fields[Field::Name as usize] = TextEdit::new("保存中修改");
            let mut p = s.session.services.profiles()[0].clone();
            p.credential = Some(Credential::Keychain("synth-kc".into()));
            let next_cat = Catalogue::new(Settings {
                version: 1,
                services: vec![p],
                defaults: Default::default(),
            })
            .unwrap();
            let meta = SavingMeta {
                profile_id: "cred-1".into(),
                is_save: true,
                fingerprint: fp,
                saved_new_password: true,
                saved_password_snapshot: Some(SecretString::new("sk-first")),
                saved_cleared_key: false,
                success_message: None,
            };
            s.finish_change(Some(meta), next_cat, Ok(()), Some("cred-1".into()), tx);
        },
    );
    let ed_a = rt_a.state.gen_ui.editor.as_ref().unwrap();
    assert!(ed_a.password.is_empty());
    assert!(!ed_a.api_key_cleared);
    assert_eq!(ed_a.auth, Auth::Password);
    assert!(matches!(
        ed_a.profile.credential,
        Some(Credential::Keychain(_))
    ));
    assert!(ed_a.is_dirty());

    // B: saved_new_password=true & password modified again in-flight -> retains new password.
    let rt_b = dispatch_tx(
        guard.dir.clone(),
        cat.clone(),
        |s| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            ed.password.replace_str("sk-first");
        },
        |s, tx| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            let fp = ed.current_fingerprint();
            ed.password.replace_str("sk-second");
            let mut p = s.session.services.profiles()[0].clone();
            p.credential = Some(Credential::Keychain("synth-kc".into()));
            let next_cat = Catalogue::new(Settings {
                version: 1,
                services: vec![p],
                defaults: Default::default(),
            })
            .unwrap();
            let meta = SavingMeta {
                profile_id: "cred-1".into(),
                is_save: true,
                fingerprint: fp,
                saved_new_password: true,
                saved_password_snapshot: Some(SecretString::new("sk-first")),
                saved_cleared_key: false,
                success_message: None,
            };
            s.finish_change(Some(meta), next_cat, Ok(()), Some("cred-1".into()), tx);
        },
    );
    let ed_b = rt_b.state.gen_ui.editor.as_ref().unwrap();
    assert!(!ed_b.password.is_empty());
    assert!(!ed_b.api_key_cleared);
    assert_eq!(ed_b.auth, Auth::Password);

    // C: saved_cleared_key=true & password empty & name modified -> clears flag, sets Auth::None.
    let rt_c = dispatch_tx(
        guard.dir.clone(),
        cat.clone(),
        |s| {
            s.gen_ui.editor.as_mut().unwrap().clear_api_key();
        },
        |s, tx| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            let fp = ed.current_fingerprint();
            ed.fields[Field::Name as usize] = TextEdit::new("清除后修改");
            let mut p = s.session.services.profiles()[0].clone();
            p.credential = None;
            let next_cat = Catalogue::new(Settings {
                version: 1,
                services: vec![p],
                defaults: Default::default(),
            })
            .unwrap();
            let meta = SavingMeta {
                profile_id: "cred-1".into(),
                is_save: true,
                fingerprint: fp,
                saved_new_password: false,
                saved_password_snapshot: None,
                saved_cleared_key: true,
                success_message: None,
            };
            s.finish_change(Some(meta), next_cat, Ok(()), Some("cred-1".into()), tx);
        },
    );
    let ed_c = rt_c.state.gen_ui.editor.as_ref().unwrap();
    assert!(!ed_c.api_key_cleared);
    assert_eq!(ed_c.auth, Auth::None);
    assert!(ed_c.profile.credential.is_none());
    assert!(ed_c.is_dirty());

    // D: saved_new_password=true & user called clear_api_key() in-flight -> preserves cleared state.
    let rt_d = dispatch_tx(
        guard.dir.clone(),
        cat,
        |s| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            ed.password.replace_str("sk-first");
        },
        |s, tx| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            let fp = ed.current_fingerprint();
            ed.clear_api_key();
            let mut p = s.session.services.profiles()[0].clone();
            p.credential = Some(Credential::Keychain("synth-kc".into()));
            let next_cat = Catalogue::new(Settings {
                version: 1,
                services: vec![p],
                defaults: Default::default(),
            })
            .unwrap();
            let meta = SavingMeta {
                profile_id: "cred-1".into(),
                is_save: true,
                fingerprint: fp,
                saved_new_password: true,
                saved_password_snapshot: Some(SecretString::new("sk-first")),
                saved_cleared_key: false,
                success_message: None,
            };
            s.finish_change(Some(meta), next_cat, Ok(()), Some("cred-1".into()), tx);
        },
    );
    let ed_d = rt_d.state.gen_ui.editor.as_ref().unwrap();
    assert!(ed_d.api_key_cleared);
    assert_eq!(ed_d.auth, Auth::None);
    assert!(ed_d.profile.credential.is_none());
    assert!(ed_d.password.is_empty());
    assert!(ed_d.is_dirty());
}

#[test]
fn plugin_text_model_probe_uses_catalog_not_direct_chat_endpoint() {
    let guard = ConfigEnvGuard::new("plugin-probe");
    let chat_hits = Arc::new(AtomicUsize::new(0));
    let model_hits = Arc::new(AtomicUsize::new(0));
    let ch = chat_hits.clone();
    let mh = model_hits.clone();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 4096];
            let Ok(n) = s.read(&mut buf) else { continue };
            if n == 0 {
                continue;
            }
            let head = String::from_utf8_lossy(&buf[..n]);
            let (status, body) = if head.starts_with("POST /v1/chat/completions") {
                ch.fetch_add(1, Ordering::SeqCst);
                (500, r#"{"error":"should not be hit"}"#)
            } else if head.starts_with("GET /models") {
                mh.fetch_add(1, Ordering::SeqCst);
                (
                    200,
                    r#"{"models":[{"id":"plug-img-1","label":"插件生图","modality":"image","capabilities":["image"]}]}"#,
                )
            } else {
                (404, "{}")
            };
            let resp = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
        }
    });

    let plugin_src = r#"
globalThis.paida = {
  apiVersion: 1,
  id: "media-plugin-probe",
  name: "Media Plugin Probe",
  models: [
    { id: "plug-img-1", label: "插件生图", modality: "image", capabilities: ["image"] }
  ],
  modelsRequest() { return { method: "GET", path: "models" }; },
  parseModels(input) { return input.data.models || []; },
  parameters() { return {}; },
  estimate() { return null; },
  submit() { return { method: "POST", path: "gen", body: {} }; },
  poll(id) { return { method: "GET", path: "jobs/" + id }; },
  parse() { return { state: "pending" }; }
};
"#;
    let mut prof = install_plugin(plugin_src.into(), "plug-media-svc".into()).unwrap();
    prof.base_url = format!("http://{addr}");
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![prof],
        defaults: Default::default(),
    })
    .unwrap();

    let mut rt = dispatch_tx(guard.dir.clone(), cat, |_| {}, |s, tx| {
        s.test_model("plug-img-1", tx);
    });
    wait_for_idle(&mut rt, Duration::from_secs(5));
    assert_eq!(chat_hits.load(Ordering::SeqCst), 0);
    assert_eq!(model_hits.load(Ordering::SeqCst), 1);
    assert!(
        rt.state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| matches!(t.kind, ToastKind::ConnectivitySuccess)),
        "expected ConnectivitySuccess toast, got: {:?}",
        rt.state.gen_ui.toasts.items()
    );
}

#[test]
fn select_template_queues_behind_in_flight_save() {
    let guard = ConfigEnvGuard::new("template-queue");
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![chat_profile("old-1", "旧", "https://old.example/v1")],
        defaults: Default::default(),
    })
    .unwrap();

    let mut rt = dispatch_tx(
        guard.dir.clone(),
        cat.clone(),
        |s| {
            let (_tx, rx) = mpsc::channel();
            s.gen_ui.saving = Some(rx);
            s.gen_ui.saving_meta = Some(SavingMeta {
                profile_id: "old-1".into(),
                is_save: true,
                fingerprint: s.gen_ui.editor.as_ref().unwrap().current_fingerprint(),
                saved_new_password: false,
                saved_password_snapshot: None,
                saved_cleared_key: false,
                success_message: None,
            });
            s.gen_ui.picking_template = true;
        },
        |s, tx| {
            s.select_template(TemplateChoice::MediaPreset("tela"), tx);
            assert!(!s.gen_ui.picking_template);
            assert_eq!(s.gen_ui.editor.as_ref().unwrap().profile.id, "old-1");
            assert!(matches!(
                s.gen_ui.pending_after_save,
                Some(PendingAfterSave::SelectTemplate(TemplateChoice::MediaPreset("tela")))
            ));
            // Finish in-flight save -> queued Tela template is now created and persisted.
            s.gen_ui.saving = None;
            let meta = s.gen_ui.saving_meta.take();
            s.finish_change(meta, s.session.services.clone(), Ok(()), Some("old-1".into()), tx);
        },
    );
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(rt.state.gen_ui.editor.as_ref().unwrap().profile.driver, Driver::Tela);
    assert!(
        rt.state
            .session
            .services
            .profiles()
            .iter()
            .any(|p| p.driver == Driver::Tela)
    );

    // Also verify select_template queues behind a non-save task (e.g. Probe) and runs on finish.
    let mut rt_non_save = dispatch_tx(
        guard.dir.clone(),
        cat,
        |s| {
            let (_tx, rx) = mpsc::channel();
            s.gen_ui.saving = Some(rx);
            s.gen_ui.saving_meta = Some(SavingMeta::non_save("old-1".into()));
            s.gen_ui.picking_template = true;
        },
        |s, tx| {
            s.select_template(TemplateChoice::MediaPreset("openai"), tx);
            assert!(!s.gen_ui.picking_template);
            assert_eq!(s.gen_ui.editor.as_ref().unwrap().profile.id, "old-1");
            s.gen_ui.saving = None;
            s.handle_settings_finish(Finish::Probe(Ok("ok".into())), tx);
        },
    );
    wait_for_idle(&mut rt_non_save, Duration::from_secs(3));
    assert_eq!(
        rt_non_save
            .state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .profile
            .preset_id
            .as_deref(),
        Some("openai")
    );
}

#[test]
fn add_model_preserves_default_and_standalone_escape_unwinds_transients() {
    // 1. Adding a new model with make_default=false never clears an existing default.
    let mut form = Form::from(chat_profile("def-1", "默认", "https://api.example.com/v1"), true, false);
    assert_eq!(form.profile.model, "gpt-test");
    let mut mm = ModelModalState::for_new(
        form.domain,
        &form.profile,
        Some(ChatProtocol::ChatCompletions),
    );
    mm.id_edit = TextEdit::new("gpt-extra");
    mm.make_default = false;
    form.model_modal = Some(mm);
    form.commit_model_modal().unwrap();
    assert_eq!(form.profile.model, "gpt-test");

    // 2. Standalone settings Escape unwinds catalog_modal -> model_modal -> renaming -> dialog close.
    NEXT_REG_ACTION.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(|s, tx| {
            s.gen_ui.standalone = true;
            let mut f = Form::from(
                chat_profile("esc-1", "ESC", "https://api.example.com/v1"),
                true,
                false,
            );
            f.begin_rename();
            f.open_model_modal_new();
            f.catalog_modal = Some(CatalogModalState::from_catalog(&[], vec![]));
            s.gen_ui.editor = Some(f);
            let esc = KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            };
            assert_eq!(s.gen_ui_key(&esc, tx), Some(true));
            assert!(s.gen_ui.editor.as_ref().unwrap().catalog_modal.is_none());
            assert_eq!(s.gen_ui_key(&esc, tx), Some(true));
            assert!(s.gen_ui.editor.as_ref().unwrap().model_modal.is_none());
            assert_eq!(s.gen_ui_key(&esc, tx), Some(true));
            assert!(!s.gen_ui.editor.as_ref().unwrap().renaming);
            assert_eq!(s.gen_ui_key(&esc, tx), Some(true));
            assert!(!s.gen_ui.settings());
        }));
    });
    let mut rt = Runtime::new(Studio::demo(), reg_view, (1024., 680.), Env::new(true, 1.));
    rt.frame(0.02);
    rt.pointer_move(4., 4.);
    rt.pointer_down(4., 4.);
    rt.pointer_up(4., 4.);
    rt.frame(0.02);
}

#[test]
fn tela_catalog_import_renders_video_badge_and_refreshes_stale_catalog_entries() {
    let guard = ConfigEnvGuard::new("tela-catalog-video");

    let mut tela = Profile::new(Driver::Tela, "tela-live".into());
    tela.name = "Tela".into();
    tela.kind = Some(ProviderKind::Media);
    tela.base_url = "http://127.0.0.1:8765".into();
    tela.capabilities = vec![
        Capability::Image,
        Capability::Edit,
        Capability::Inpaint,
        Capability::Video,
        Capability::ImageToVideo,
    ];

    let mut disc_video = ModelEntry::new(
        "Minimax-h3_Singularity_ref2va_v3_pruned_int8.safetensors".into(),
        ModelModality::Video,
    );
    disc_video.source = ModelSource::Catalog;
    disc_video.capabilities = vec![
        Capability::Image,
        Capability::Video,
        Capability::ImageToVideo,
        Capability::FirstLastFrame,
        Capability::ReferenceToVideo,
    ];
    disc_video.audio_control = AudioControl::AlwaysOn;

    let mut disc_image = ModelEntry::new("ideogram_4.6.safetensors".into(), ModelModality::Image);
    disc_image.source = ModelSource::Catalog;

    let catalog_models = vec![
        CatalogModel {
            id: disc_video.id.clone(),
            display_name: None,
            owned_by: Some("tela".into()),
            discovered: Some(disc_video.clone()),
        },
        CatalogModel {
            id: disc_image.id.clone(),
            display_name: None,
            owned_by: Some("tela".into()),
            discovered: Some(disc_image.clone()),
        },
    ];

    // 1. Fresh import from mixed-capability Tela profile renders BOTH Image & Video pills and commits both capabilities.
    let mut form = Form::from(tela.clone(), true, false);
    let mut modal = CatalogModalState::from_catalog(&form.profile.models, catalog_models.clone());
    modal.toggle(&disc_video.id);
    form.catalog_modal = Some(modal);

    let mut ui_rt = Runtime::new(
        {
            let mut s = Studio::demo();
            s.gen_ui.editor = Some(form);
            s
        },
        |s: &Studio, _cx: &mut rune::Cx<Studio>| {
            let f = s.gen_ui.editor.as_ref().unwrap();
            super::catalog_dialog::render(f, 840., 560.)
        },
        (840., 560.),
        Env::new(true, 1.),
    );
    ui_rt.frame(0.02);
    let r0 = ui_rt.presented("cfg-catalog-row-0").unwrap().0;
    let m0_img = ui_rt.presented("cfg-catalog-modality-0").unwrap().0;
    let m0_vid = ui_rt.presented("cfg-catalog-modality-0-1").unwrap().0;
    let m1 = ui_rt.presented("cfg-catalog-modality-1").unwrap().0;
    assert!(m0_img[0] >= r0[0] - 0.5 && m0_img[0] + m0_img[2] <= m0_vid[0] + 0.5);
    assert!(m0_vid[0] + m0_vid[2] <= r0[0] + r0[2] + 0.5);
    assert!(ui_rt.presented("cfg-catalog-modality-1-1").is_none());
    assert!(m1[2] > 0.);

    let ed = ui_rt.state.gen_ui.editor.as_mut().unwrap();
    assert_eq!(ed.commit_catalog_modal(), 1);
    let imported = &ed.profile.models[0];
    assert_eq!(imported.id, disc_video.id);
    assert_eq!(imported.modality, ModelModality::Video);
    assert_eq!(imported.capabilities, disc_video.capabilities);
    assert_eq!(imported.media_modality_labels(), vec!["图片", "视频"]);
    assert_eq!(imported.audio_control, AudioControl::AlwaysOn);
    assert_eq!(ed.profile.capabilities, disc_video.capabilities);

    // Editing the unified model keeps both Image and Video toggled on, and toggling Image off switches to Video-only.
    ed.open_model_modal_edit(0);
    {
        let mm = ed.model_modal.as_mut().unwrap();
        assert!(mm.has_image_caps() && mm.has_video_caps());
        assert_eq!(mm.visible_caps().len(), 8);
        mm.toggle_media_modality(ModelModality::Image);
        assert!(!mm.has_image_caps() && mm.has_video_caps());
        mm.toggle_media_modality(ModelModality::Image);
        assert!(mm.has_image_caps() && mm.has_video_caps());
        mm.toggle_media_modality(ModelModality::Audio);
        assert_eq!(mm.modality, ModelModality::Audio);
        assert!(!mm.has_image_caps() && !mm.has_video_caps());
    }
    ed.cancel_model_modal();

    // Model list table renders both `model-badge-0` and `model-badge-0-1` for the unified model.
    let mut row_rt = Runtime::new(
        {
            let mut s = Studio::demo();
            s.gen_ui.editor = ui_rt.state.gen_ui.editor.take();
            s
        },
        |s: &Studio, _cx: &mut rune::Cx<Studio>| {
            let f = s.gen_ui.editor.as_ref().unwrap();
            super::editor_models::render(f, 640., false, false)
        },
        (840., 560.),
        Env::new(true, 1.),
    );
    row_rt.frame(0.02);
    let b0 = row_rt.presented("model-badge-0").unwrap().0;
    let b1 = row_rt.presented("model-badge-0-1").unwrap().0;
    assert!(b0[0] + b0[2] <= b1[0] + 0.5);

    // 2. Finish::Catalog upgrades stale Catalog-sourced Image entry to Video and autosaves,
    //    while keeping Manual entries untouched.
    let mut stale_cat = ModelEntry::new(disc_video.id.clone(), ModelModality::Image);
    stale_cat.source = ModelSource::Catalog;
    stale_cat.capabilities = vec![Capability::Image];

    let mut manual_keep = ModelEntry::new("ideogram_4.6.safetensors".into(), ModelModality::Image);
    manual_keep.source = ModelSource::Manual;
    manual_keep.label = "我的手动图片".into();
    manual_keep.capabilities = vec![Capability::Image, Capability::Edit];

    let mut seeded_tela = tela;
    seeded_tela.models = vec![stale_cat, manual_keep.clone()];
    seeded_tela.sync_capabilities_from_models();
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![seeded_tela],
        defaults: Default::default(),
    })
    .unwrap();

    let mut rt = dispatch_tx(
        guard.dir.clone(),
        cat,
        |s| {
            s.open_settings(SettingsSection::MediaModels);
            s.edit_service("tela-live".into());
        },
        move |s, tx| {
            s.gen_ui.saving_meta = Some(SavingMeta::non_save("tela-live".into()));
            s.handle_settings_finish(
                Finish::Catalog(Ok(CatalogProbe {
                    status: 200,
                    message: "已连接，返回 2 个模型".into(),
                    models: catalog_models.clone(),
                    hint: None,
                })),
                tx,
            );
        },
    );
    wait_for_idle(&mut rt, Duration::from_secs(3));
    let saved = rt
        .state
        .session
        .services
        .profiles()
        .iter()
        .find(|p| p.id == "tela-live")
        .unwrap();
    let refreshed = saved.models.iter().find(|m| m.id == disc_video.id).unwrap();
    assert_eq!(refreshed.modality, ModelModality::Video);
    assert_eq!(refreshed.capabilities, disc_video.capabilities);
    assert_eq!(refreshed.audio_control, AudioControl::AlwaysOn);

    let kept_manual = saved
        .models
        .iter()
        .find(|m| m.id == "ideogram_4.6.safetensors")
        .unwrap();
    assert_eq!(kept_manual.source, ModelSource::Manual);
    assert_eq!(kept_manual.label, "我的手动图片");
    assert_eq!(kept_manual.capabilities, vec![Capability::Image, Capability::Edit]);
}
