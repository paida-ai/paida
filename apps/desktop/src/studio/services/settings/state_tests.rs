//! Unit tests for Task 3: toast queue, single-input API Key semantics,
//! autosave orchestration, template selection, catalog & model modals,
//! Base URL credential guard, and model-level connectivity probes.
use super::super::{Auth, Field, Form, SettingsAction, SettingsSection, Studio};
use super::state::{CatalogModalState, ModelModalState, TemplateChoice};
use super::test_device::{TestDevice, bind_fixture};
use super::toast::{ToastKind, ToastQueue, ToastRetry};
use paida_feature_settings::PluginPreview;
use paida_generation::{
    AudioControl, Capability, CatalogModel, Catalogue, Credential, Driver, ModelEntry,
    ModelModality, ModelSource, PluginSource, Profile, Settings, TextModel, chat::ChatProtocol,
};
use rune::{Env, Runtime, TextEdit};
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn boot_runtime(dir: PathBuf, catalogue: Catalogue) -> Runtime<Studio> {
    let mut studio = Studio::home(dir.clone());
    let section = match catalogue.profiles().first().map(Profile::effective_kind) {
        Some(paida_generation::ProviderKind::Media) => SettingsSection::MediaModels,
        _ => SettingsSection::TextModels,
    };
    studio.session.services = bind_fixture(catalogue, &dir);
    studio.open_settings(section);
    let mut rt = Runtime::new(
        studio,
        crate::studio::view,
        (1280., 800.),
        Env::new(true, 1.),
    );
    for _ in 0..3 {
        rt.frame(0.02);
    }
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
    panic!("timed out waiting for background settings task");
}

type TestAction = Box<dyn FnOnce(&mut Studio, &mut rune::Tx)>;

thread_local! {
    static NEXT_TEST_ACTION: std::cell::RefCell<Option<TestAction>> = const { std::cell::RefCell::new(None) };
}

fn test_dispatch_view(s: &Studio, cx: &mut rune::Cx<Studio>) -> rune::El {
    let base = crate::studio::view(s, cx);
    let [_, _, w, h] = cx.visible_viewport();
    rune::el()
        .size(w, h)
        .child(base)
        .child(
            rune::el()
                .key("test-dispatch-btn")
                .size(8., 8.)
                .absolute(0., 0.)
                .hit()
                .on_press(|s: &mut Studio, tx: &mut rune::Tx| {
                    if let Some(cb) = NEXT_TEST_ACTION.with(|slot| slot.borrow_mut().take()) {
                        cb(s, tx);
                    }
                }),
        )
        .child(
            rune::el()
                .key("test-tick-btn")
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
    let mut studio = Studio::home(dir.clone());
    let section = match catalogue.profiles().first().map(Profile::effective_kind) {
        Some(paida_generation::ProviderKind::Media) => SettingsSection::MediaModels,
        _ => SettingsSection::TextModels,
    };
    studio.session.services = bind_fixture(catalogue, &dir);
    studio.open_settings(section);
    setup(&mut studio);
    NEXT_TEST_ACTION.with(|slot| {
        *slot.borrow_mut() = Some(Box::new(action));
    });
    let mut rt = Runtime::new(
        studio,
        test_dispatch_view,
        (1280., 800.),
        Env::new(true, 1.),
    );
    rt.frame(0.02);
    rt.pointer_move(4., 4.);
    rt.pointer_down(4., 4.);
    rt.pointer_up(4., 4.);
    rt.frame(0.02);
    rt
}

fn start_mock_server<F>(handler: F) -> String
where
    F: Fn(&str, &str) -> (u16, &'static str, Vec<u8>) + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match s.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                            let cl = head
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    k.eq_ignore_ascii_case("content-length")
                                        .then(|| v.trim().parse::<usize>().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            if buf.len() >= pos + 4 + cl {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            if buf.is_empty() {
                continue;
            }
            let text = String::from_utf8_lossy(&buf).to_string();
            let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
            let (status, ctype, resp_body) = handler(head, body);
            let reason = match status {
                200 => "OK",
                401 => "Unauthorized",
                _ => "Error",
            };
            let resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                resp_body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(&resp_body);
            let _ = s.flush();
        }
    });
    format!("http://{addr}")
}

fn openai_chat_profile(id: &str, url: &str) -> Profile {
    let mut p = Profile::new(Driver::Openai, id.into());
    p.name = "测试对话".into();
    p.base_url = url.into();
    p.capabilities = vec![Capability::Chat];
    p.model = "gpt-test".into();
    let mut m = ModelEntry::new("gpt-test".into(), ModelModality::Text);
    m.label = "GPT 测试".into();
    m.text_model = Some(TextModel {
        protocol: ChatProtocol::ChatCompletions,
        supports_vision: false,
        supports_tools: false,
        context_window: Some(64_000),
        max_output_tokens: Some(4096),
        advanced: None,
    });
    p.models = vec![m];
    p
}

#[test]
fn toast_queue_expiry_and_dismiss_rules() {
    let mut q = ToastQueue::default();
    let t0 = Instant::now();
    let id_pending = q.push(ToastKind::Pending, "正在保存…", None, t0);
    let id_ok = q.push(ToastKind::Success, "已保存", None, t0);
    let id_conn = q.push(ToastKind::ConnectivitySuccess, "测试通过", None, t0);
    let id_err = q.push(ToastKind::Error, "失败", Some(ToastRetry::Save), t0);

    assert!(
        q.items()
            .iter()
            .find(|t| t.id == id_pending)
            .unwrap()
            .expires_at
            .is_none()
    );
    let next = q.prune_expired(t0 + Duration::from_millis(1000)).unwrap();
    assert!(next <= Duration::from_millis(2500));
    assert_eq!(q.items().len(), 4);

    // At 3.5s, Success and ConnectivitySuccess expire; Pending and Error stay.
    let next2 = q.prune_expired(t0 + Duration::from_millis(3500)).unwrap();
    assert!(next2 <= Duration::from_millis(4500));
    assert!(q.items().iter().any(|t| t.id == id_pending));
    assert!(!q.items().iter().any(|t| t.id == id_ok));
    assert!(!q.items().iter().any(|t| t.id == id_conn));
    assert!(q.items().iter().any(|t| t.id == id_err));

    // At 8s, Error expires; Pending never expires and returns None wait.
    assert!(q.prune_expired(t0 + Duration::from_millis(8000)).is_none());
    assert_eq!(q.items().len(), 1);
    assert_eq!(q.items()[0].id, id_pending);

    assert!(q.dismiss(id_pending));
    assert!(q.is_empty());
}

#[test]
fn single_input_api_key_semantics_and_legacy_notes() {
    // 1. Empty password on new OpenAI profile means no credential (must NOT error).
    let mut form = Form::from_chat_preset("openai-chat");
    assert!(!form.has_saved_keychain());
    assert!(!form.has_any_saved_credential());
    assert!(form.legacy_credential_note().is_none());
    let built = form.build().expect("empty API key must be accepted");
    assert!(built.credential.is_none());
    assert!(form.resolve_save_password().is_none());

    // 2. Typing password produces Keychain save password even when auth was None.
    form.auth = Auth::None;
    form.password.replace_str("sk-synth-demo-123");
    assert!(form.is_dirty());
    assert!(form.resolve_save_password().is_some());

    // 3. Saved keychain indicator & clear.
    let mut kc_prof = openai_chat_profile("kc-svc", "https://api.example.com/v1");
    kc_prof.credential = Some(Credential::Keychain("synth-kc-id".into()));
    let mut kc_form = Form::from(kc_prof, true, false);
    assert!(kc_form.has_saved_keychain());
    assert!(kc_form.has_any_saved_credential());
    assert!(kc_form.legacy_credential_note().is_none());
    assert!(!kc_form.is_dirty());
    kc_form.clear_api_key();
    assert!(kc_form.api_key_cleared);
    assert!(!kc_form.has_saved_keychain());
    assert!(!kc_form.has_any_saved_credential());
    assert_eq!(kc_form.auth, Auth::None);
    assert!(kc_form.is_dirty());
    assert!(kc_form.build().unwrap().credential.is_none());

    // 4. Legacy Env & File read-only notes & replacement with new password.
    let mut env_prof = openai_chat_profile("env-svc", "https://api.example.com/v1");
    env_prof.credential = Some(Credential::Env("PAIDA_TEST_KEY".into()));
    let mut env_form = Form::from(env_prof, true, false);
    assert!(
        env_form
            .legacy_credential_note()
            .unwrap()
            .contains("PAIDA_TEST_KEY")
    );
    env_form.password.replace_str("sk-override");
    assert!(env_form.legacy_credential_note().is_none());
    assert!(env_form.resolve_save_password().is_some());

    let mut file_prof = openai_chat_profile("file-svc", "https://api.example.com/v1");
    file_prof.credential = Some(Credential::File("/tmp/synth.key".into()));
    let file_form = Form::from(file_prof, true, false);
    assert!(
        file_form
            .legacy_credential_note()
            .unwrap()
            .contains("/tmp/synth.key")
    );
}

#[test]
fn base_url_change_with_saved_credential_blocks_disk_write() {
    let guard = TestDevice::new("baseurl-guard");
    let mut prof = openai_chat_profile("guarded", "https://one.example/v1");
    prof.credential = Some(Credential::Env("PAIDA_GUARDED_ENV".into()));
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![prof],
        defaults: Default::default(),
    })
    .unwrap();

    let mut rt = dispatch_tx(
        guard.dir.clone(),
        cat,
        |s| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            ed.fields[Field::Address as usize] = TextEdit::new("https://two.example/v1");
        },
        |s, tx| {
            let saved = s.maybe_autosave(tx);
            assert!(!saved);
        },
    );
    wait_for_idle(&mut rt, Duration::from_secs(2));
    assert!(
        !guard.path.exists(),
        "must not write to disk on guard block"
    );
    let ed = rt.state.gen_ui.editor.as_ref().unwrap();
    assert!(
        ed.field_errors
            .get(&Field::Address)
            .is_some_and(|m| m.contains("API Key"))
    );
    assert!(
        rt.state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| matches!(t.kind, ToastKind::Error))
    );
}

#[test]
fn template_selection_persists_valid_presets_and_keeps_incomplete_as_draft() {
    let guard = TestDevice::new("templates");

    // Valid preset (`openai`) persists immediately.
    let mut rt = dispatch_tx(
        guard.dir.clone(),
        Catalogue::default(),
        |_| {},
        |s, tx| {
            s.select_template(TemplateChoice::MediaPreset("openai"), tx);
        },
    );
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(guard.path.exists());
    assert_eq!(rt.state.session.services.profiles().len(), 1);
    assert_eq!(
        rt.state.session.services.profiles()[0].preset_id.as_deref(),
        Some("openai")
    );
    assert!(rt.state.gen_ui.editor.as_ref().unwrap().existing);
    assert!(
        rt.state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| matches!(t.kind, ToastKind::Success))
    );

    // Valid `tela` preset persists immediately.
    let mut rt_tela = dispatch_tx(
        guard.dir.clone(),
        Catalogue::default(),
        |_| {},
        |s, tx| {
            s.select_template(TemplateChoice::MediaPreset("tela"), tx);
        },
    );
    wait_for_idle(&mut rt_tela, Duration::from_secs(3));
    assert_eq!(rt_tela.state.session.services.profiles().len(), 1);
    assert_eq!(
        rt_tela.state.session.services.profiles()[0].driver,
        Driver::Tela
    );

    // A ComfyUI connection can now be saved before its first model exists.
    // It grants no generation capability and never dispatches on creation.
    let mut rt_comfy = dispatch_tx(
        guard.dir.clone(),
        Catalogue::default(),
        |_| {},
        |s, tx| {
            s.select_template(TemplateChoice::MediaPreset("comfyui"), tx);
        },
    );
    wait_for_idle(&mut rt_comfy, Duration::from_secs(3));
    let profile = &rt_comfy.state.session.services.profiles()[0];
    assert_eq!(profile.driver, Driver::Comfyui);
    assert!(profile.models.is_empty() && profile.workflows.is_empty());
    assert!(!profile.supports(paida_generation::Capability::Image));
    assert!(
        !rt_comfy
            .state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| matches!(t.kind, ToastKind::Error))
    );

    // Incomplete templates stay unsaved draft with NO error toast.
    for choice in [
        TemplateChoice::Blank(paida_generation::ProviderKind::Text),
        TemplateChoice::Blank(paida_generation::ProviderKind::Media),
        TemplateChoice::MediaPreset("new-api"),
        TemplateChoice::ChatPreset("custom-chat"),
    ] {
        let mut rt_draft = dispatch_tx(
            guard.dir.clone(),
            Catalogue::default(),
            |_| {},
            move |s, tx| {
                s.select_template(choice, tx);
            },
        );
        wait_for_idle(&mut rt_draft, Duration::from_secs(1));
        assert!(rt_draft.state.session.services.profiles().is_empty());
        assert!(!rt_draft.state.gen_ui.editor.as_ref().unwrap().existing);
        assert!(
            !rt_draft
                .state
                .gen_ui
                .toasts
                .items()
                .iter()
                .any(|t| matches!(t.kind, ToastKind::Error))
        );
    }

    // Staged JS plugin MUST NEVER autosave until explicitly confirmed.
    let mut imported = Profile::new(Driver::Plugin, "plug-guard".into());
    imported.name = "Guard Plugin".into();
    imported.base_url = "https://plug.example/v1".into();
    imported.plugin = Some(PluginSource {
        source: "globalThis.paida={apiVersion:1};".into(),
        sha256: "a".repeat(64),
    });
    let preview = PluginPreview {
        profile_id: "plug-guard".into(),
        name: "Guard Plugin".into(),
        sha256: "a".repeat(64),
        model_count: 0,
        previous_sha256: None,
        is_reimport: false,
    };
    let mut rt_plug = dispatch_tx(
        guard.dir.clone(),
        Catalogue::default(),
        move |s| {
            let mut form = Form::from_imported_plugin(imported, preview);
            form.fields[Field::Address as usize] = TextEdit::new("https://plug.example/v1");
            form.fields[Field::Name as usize] = TextEdit::new("Guard Plugin");
            s.gen_ui.editor = Some(form);
        },
        |s, tx| {
            assert!(!s.maybe_autosave(tx));
        },
    );
    wait_for_idle(&mut rt_plug, Duration::from_secs(1));
    assert!(rt_plug.state.session.services.profiles().is_empty());
}

#[test]
fn autosave_triggers_on_blur_and_rename_and_persists_changes() {
    let guard = TestDevice::new("autosave-blur");
    let prof = openai_chat_profile("auto-1", "https://api.example.com/v1");
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![prof],
        defaults: Default::default(),
    })
    .unwrap();

    // 1. Inline rename commit + autosave.
    let mut rt = dispatch_tx(
        guard.dir.clone(),
        cat.clone(),
        |s| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            ed.begin_rename();
            ed.rename_edit = TextEdit::new("重命名后的供应商");
            assert!(ed.commit_rename());
            assert!(!ed.renaming);
            assert!(ed.is_dirty());
        },
        |s, tx| {
            assert!(s.maybe_autosave(tx));
        },
    );
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(
        rt.state.session.services.profiles()[0].name,
        "重命名后的供应商"
    );
    assert!(!rt.state.gen_ui.editor.as_ref().unwrap().is_dirty());

    // 2. Blur transition detected by `poll_blur()` triggers autosave via `services_tick`.
    let mut rt_blur = dispatch_tx(
        guard.dir.clone(),
        cat,
        |s| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            ed.fields[Field::Name as usize].focused = true;
            assert!(!ed.poll_blur());
            ed.fields[Field::Name as usize] = TextEdit::new("失焦自动保存");
            ed.fields[Field::Name as usize].focused = false;
        },
        |s, tx| {
            s.services_tick(tx);
        },
    );
    wait_for_idle(&mut rt_blur, Duration::from_secs(3));
    assert_eq!(
        rt_blur.state.session.services.profiles()[0].name,
        "失焦自动保存"
    );
}

#[test]
fn catalog_modal_filters_disables_existing_and_imports_with_inferred_modality() {
    let guard = TestDevice::new("catalog-modal");
    let mut chat_prof = openai_chat_profile("cat-chat", "https://api.example.com/v1");
    chat_prof.models[0].text_model.as_mut().unwrap().protocol = ChatProtocol::Responses;
    let mut form = Form::from(chat_prof, true, false);
    let modal = CatalogModalState::from_catalog(
        &form.profile.models,
        vec![
            CatalogModel {
                id: "gpt-test".into(),
                display_name: Some("已存在".into()),
                owned_by: None,
                discovered: None,
            },
            CatalogModel {
                id: "claude-sonnet-4".into(),
                display_name: Some("Claude Sonnet 4".into()),
                owned_by: None,
                discovered: None,
            },
            CatalogModel {
                id: "o3-mini".into(),
                display_name: None,
                owned_by: None,
                discovered: None,
            },
        ],
    );
    form.catalog_modal = Some(modal);
    {
        let m = form.catalog_modal.as_mut().unwrap();
        assert_eq!(m.filtered().len(), 3);
        m.query = TextEdit::new("sonnet");
        assert_eq!(m.filtered().len(), 1);
        m.query = TextEdit::new("");
        m.toggle("gpt-test"); // already_added -> ignored
        m.toggle("claude-sonnet-4");
        assert_eq!(m.selected_count(), 1);
    }
    let added = form.commit_catalog_modal();
    assert_eq!(added, 1);
    assert!(form.catalog_modal.is_none());
    assert_eq!(form.profile.models.len(), 2);
    let imported = &form.profile.models[1];
    assert_eq!(imported.id, "claude-sonnet-4");
    assert_eq!(imported.label, "Claude Sonnet 4");
    assert_eq!(imported.modality, ModelModality::Text);
    assert_eq!(
        imported.text_model.as_ref().unwrap().protocol,
        ChatProtocol::Responses
    );
    assert_eq!(imported.source, ModelSource::Catalog);

    // Pure video profile infers Video modality.
    let mut vid = Profile::new(Driver::Openai, "cat-vid".into());
    vid.name = "视频".into();
    vid.base_url = "https://vid.example/v1".into();
    vid.capabilities = vec![Capability::Video];
    let mut vid_form = Form::from(vid, true, false);
    let mut vm = CatalogModalState::from_catalog(
        &[],
        vec![CatalogModel {
            id: "vid-pro-1".into(),
            display_name: None,
            owned_by: None,
            discovered: None,
        }],
    );
    vm.toggle("vid-pro-1");
    vid_form.catalog_modal = Some(vm);
    assert_eq!(vid_form.commit_catalog_modal(), 1);
    assert_eq!(vid_form.profile.models[0].modality, ModelModality::Video);

    // Autosave persists batch import & emits toast.
    let init_cat = Catalogue::new(Settings {
        version: 1,
        services: vec![openai_chat_profile(
            "cat-save",
            "https://api.example.com/v1",
        )],
        defaults: Default::default(),
    })
    .unwrap();
    let mut rt = dispatch_tx(
        guard.dir.clone(),
        init_cat,
        |s| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            let mut cm = CatalogModalState::from_catalog(
                &ed.profile.models,
                vec![CatalogModel {
                    id: "new-chat-2".into(),
                    display_name: Some("新对话 2".into()),
                    owned_by: None,
                    discovered: None,
                }],
            );
            cm.toggle("new-chat-2");
            ed.catalog_modal = Some(cm);
            let n = ed.commit_catalog_modal();
            assert_eq!(n, 1);
        },
        |s, tx| {
            s.maybe_autosave_with_message(tx, Some("已添加 1 个模型".into()));
        },
    );
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(rt.state.session.services.profiles()[0].models.len(), 2);
    assert!(
        rt.state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| t.message.contains("已添加 1 个模型"))
    );
}

#[test]
fn model_modal_add_edit_duplicate_cancel_default_and_reset() {
    let prof = openai_chat_profile("mm-svc", "https://api.example.com/v1");
    let mut form = Form::from(prof, true, false);

    // Add duplicate fails and retains modal.
    let mut mm = ModelModalState::for_new(
        form.domain,
        &form.profile,
        Some(ChatProtocol::ChatCompletions),
    );
    mm.id_edit = TextEdit::new("gpt-test");
    form.model_modal = Some(mm);
    assert!(form.commit_model_modal().is_err());
    assert!(form.model_modal.is_some());

    // Add valid new model & mark default.
    let mm2 = form.model_modal.as_mut().unwrap();
    mm2.id_edit = TextEdit::new("gpt-second");
    mm2.label_edit = TextEdit::new("第二模型");
    mm2.make_default = true;
    assert_eq!(form.commit_model_modal().unwrap(), "gpt-second");
    assert!(form.model_modal.is_none());
    assert_eq!(form.profile.models.len(), 2);
    assert_eq!(form.profile.model, "gpt-second");

    // Edit model, mutate, cancel -> discards changes.
    let mut edit = ModelModalState::for_edit(form.domain, &form.profile, 0).unwrap();
    edit.label_edit = TextEdit::new("未保存修改");
    edit.supports_vision = true;
    edit.reset_defaults();
    assert!(!edit.supports_vision);
    edit.label_edit = TextEdit::new("取消测试");
    form.model_modal = Some(edit);
    form.model_modal = None;
    assert_eq!(form.profile.models[0].label, "GPT 测试");

    // Unchecking make_default on current default model clears `profile.model`.
    let mut uncheck = ModelModalState::for_edit(form.domain, &form.profile, 1).unwrap();
    assert!(uncheck.make_default);
    uncheck.make_default = false;
    form.model_modal = Some(uncheck);
    form.commit_model_modal().unwrap();
    assert!(form.profile.model.is_empty());
}

#[test]
fn test_model_probes_text_via_chat_and_media_via_catalog_only() {
    let guard = TestDevice::new("test-model");
    let chat_hits = Arc::new(AtomicUsize::new(0));
    let media_gen_hits = Arc::new(AtomicUsize::new(0));
    let catalog_hits = Arc::new(AtomicUsize::new(0));
    let c1 = chat_hits.clone();
    let m1 = media_gen_hits.clone();
    let k1 = catalog_hits.clone();

    let url = start_mock_server(move |head, _body| {
        if head.starts_with("POST /v1/chat/completions") {
            let n = c1.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                let body = r#"{"choices":[{"message":{"content":"ok"},"finish_reason":"stop"}]}"#;
                (200, "application/json", body.as_bytes().to_vec())
            } else {
                let body = r#"{"error":{"message":"invalid model"}}"#;
                (401, "application/json", body.as_bytes().to_vec())
            }
        } else if head.starts_with("POST /v1/images/generations")
            || head.starts_with("POST /v1/videos")
        {
            m1.fetch_add(1, Ordering::SeqCst);
            (500, "application/json", br#"{}"#.to_vec())
        } else if head.starts_with("GET /v1/models") {
            k1.fetch_add(1, Ordering::SeqCst);
            (
                200,
                "application/json",
                br#"{"data":[{"id":"img-ok"}]}"#.to_vec(),
            )
        } else {
            (404, "application/json", br#"{}"#.to_vec())
        }
    });

    let text_prof = openai_chat_profile("probe-text", &format!("{url}/v1"));
    let mut media_prof = Profile::new(Driver::Openai, "probe-media".into());
    media_prof.kind = Some(paida_generation::ProviderKind::Media);
    media_prof.name = "媒体探活服务".into();
    media_prof.base_url = format!("{url}/v1");
    let mut img = ModelEntry::new("img-ok".into(), ModelModality::Image);
    img.audio_control = AudioControl::Unsupported;
    media_prof.models.push(img);
    media_prof.sync_capabilities_from_models();
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![text_prof, media_prof],
        defaults: Default::default(),
    })
    .unwrap();

    // 1. Text probe succeeds -> green ConnectivitySuccess toast.
    let mut rt_ok = dispatch_tx(
        guard.dir.clone(),
        cat.clone(),
        |_| {},
        |s, tx| {
            s.apply_connection(SettingsAction::TestModel("gpt-test".into()), tx);
        },
    );
    wait_for_idle(&mut rt_ok, Duration::from_secs(5));
    assert_eq!(chat_hits.load(Ordering::SeqCst), 1);
    assert!(
        rt_ok
            .state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| matches!(t.kind, ToastKind::ConnectivitySuccess))
    );

    // 2. Text probe error -> red Error toast with Retry(TestModel("gpt-test")).
    let mut rt_err = dispatch_tx(
        guard.dir.clone(),
        cat.clone(),
        |_| {},
        |s, tx| {
            s.apply_connection(SettingsAction::TestModel("gpt-test".into()), tx);
        },
    );
    wait_for_idle(&mut rt_err, Duration::from_secs(5));
    assert_eq!(chat_hits.load(Ordering::SeqCst), 2);
    assert!(rt_err.state.gen_ui.toasts.items().iter().any(|t| {
        matches!(t.kind, ToastKind::Error)
            && matches!(&t.retry, Some(ToastRetry::TestModel(id)) if id == "gpt-test")
    }));

    // 3. Image probe in MediaModels checks catalog only -> zero POST /images/generations.
    let mut rt_img = dispatch_tx(
        guard.dir.clone(),
        cat,
        |s| s.open_settings(SettingsSection::MediaModels),
        |s, tx| {
            s.apply_connection(SettingsAction::TestModel("img-ok".into()), tx);
        },
    );
    wait_for_idle(&mut rt_img, Duration::from_secs(5));
    assert_eq!(media_gen_hits.load(Ordering::SeqCst), 0);
    assert!(catalog_hits.load(Ordering::SeqCst) >= 1);
    assert!(
        rt_img
            .state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| matches!(t.kind, ToastKind::ConnectivitySuccess))
    );
}

#[test]
fn switch_provider_flushes_dirty_edit_and_escape_closes_transients() {
    let guard = TestDevice::new("switch-and-esc");
    let p1 = openai_chat_profile("sw-1", "https://one.example/v1");
    let mut p2 = openai_chat_profile("sw-2", "https://two.example/v1");
    p2.name = "第二个供应商".into();
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![p1, p2],
        defaults: Default::default(),
    })
    .unwrap();

    // 1. Dirty valid edit on sw-1 flushes to disk before switching to sw-2.
    let mut rt = dispatch_tx(
        guard.dir.clone(),
        cat,
        |s| {
            let ed = s.gen_ui.editor.as_mut().unwrap();
            ed.fields[Field::Name as usize] = TextEdit::new("切换前已保存");
        },
        |s, tx| {
            s.switch_provider("sw-2".into(), tx);
        },
    );
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(rt.state.session.services.profiles()[0].name, "切换前已保存");
    assert_eq!(rt.state.gen_ui.editor.as_ref().unwrap().profile.id, "sw-2");

    // 2. ModelModalState modality stays locked to Text in Text domain, and switches among media in Media domain.
    let ed = rt.state.gen_ui.editor.as_mut().unwrap();
    ed.open_model_modal_new();
    let mm = ed.model_modal.as_mut().unwrap();
    mm.set_modality(ModelModality::Video); // rejected in Text domain
    assert_eq!(mm.modality, ModelModality::Text);
    assert_eq!(mm.capabilities, vec![Capability::Chat]);

    let mut media_form = Form::blank_for(paida_generation::ProviderKind::Media);
    media_form.open_model_modal_new();
    let media_mm = media_form.model_modal.as_mut().unwrap();
    media_mm.set_modality(ModelModality::Video);
    assert_eq!(media_mm.capabilities, vec![Capability::Video]);
    media_mm.toggle_capability(Capability::ImageToVideo);
    assert!(media_mm.capabilities.contains(&Capability::ImageToVideo));
    media_mm.toggle_capability(Capability::Chat); // rejected: invalid for Video modality
    assert!(!media_mm.capabilities.contains(&Capability::Chat));
    media_mm.set_modality(ModelModality::Text); // rejected in Media domain
    assert_eq!(media_mm.modality, ModelModality::Video);

    // 3. close_settings_transient unwinds picking_template -> catalog_modal -> model_modal -> renaming.
    ed.begin_rename();
    ed.catalog_modal = Some(CatalogModalState::from_catalog(&[], vec![]));
    rt.state.gen_ui.picking_template = true;
    assert!(rt.state.close_settings_transient());
    assert!(!rt.state.gen_ui.picking_template);
    assert!(rt.state.close_settings_transient());
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .catalog_modal
            .is_none()
    );
    assert!(rt.state.close_settings_transient());
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .model_modal
            .is_none()
    );
    assert!(rt.state.close_settings_transient());
    assert!(!rt.state.gen_ui.editor.as_ref().unwrap().renaming);

    // 4. Clean runtime boots with settings-view visible.
    let rt_boot = boot_runtime(guard.dir.clone(), Catalogue::default());
    assert!(rt_boot.find("settings-view").is_some());
}
