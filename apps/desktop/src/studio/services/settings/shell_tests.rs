//! Geometry and interaction tests for Task 4: merged split-card shell,
//! minimal outline-only provider nav, inline template picker, inline rename,
//! overflow menu actions, and switch autosave across all 4 target sizes in Day & Night.
use super::super::{Form, SettingsSection, Studio};
use super::list_col::status_dot_tone;
use super::state_tests::env_lock;
use crate::studio::view;
use paida_generation::{
    Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, Profile, Settings,
};
use paida_ui::tokens::{Appearance, DANGER, DISABLED, SUCCESS, WARNING};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime, TextEdit};
use std::{
    fs,
    path::PathBuf,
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
        let lock = env_lock();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "paida-settings-shell-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("generation.json");
        let prev = std::env::var_os("PAIDA_GENERATION_CONFIG");
        // Safety: serialized by `env_lock()`.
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
        // Safety: serialized by `env_lock()`.
        unsafe {
            match self.prev.take() {
                Some(v) => std::env::set_var("PAIDA_GENERATION_CONFIG", v),
                None => std::env::remove_var("PAIDA_GENERATION_CONFIG"),
            }
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn synthetic_catalogue() -> Catalogue {
    let mut preset = Profile::new(Driver::Openai, "preset-one".into());
    preset.name = "OpenAI 预设".into();
    preset.preset_id = Some("openai-chat".into());
    preset.base_url = "https://api.example.com/v1".into();
    preset.capabilities = vec![Capability::Chat];
    preset.models = vec![ModelEntry::new("gpt-synth".into(), ModelModality::Text)];

    let mut custom = Profile::new(Driver::Openai, "custom-one".into());
    custom.name = "我的自定义网关名称非常长用来检查左栏截断".into();
    custom.base_url = "https://custom.example.com/v1".into();
    custom.capabilities = vec![Capability::Chat];
    custom.models = vec![ModelEntry::new("chat-synth".into(), ModelModality::Text)];

    let mut disabled = Profile::new(Driver::Openai, "disabled-one".into());
    disabled.name = "停用服务".into();
    disabled.base_url = "https://disabled.example.com/v1".into();
    disabled.capabilities = vec![Capability::Chat];
    disabled.enabled = false;
    disabled.models = vec![ModelEntry::new("off-synth".into(), ModelModality::Text)];

    Catalogue::new(Settings {
        version: 1,
        services: vec![preset, custom, disabled],
        defaults: Default::default(),
    })
    .unwrap()
}

fn test_view(s: &Studio, cx: &mut rune::Cx<Studio>) -> rune::El {
    let base = view(s, cx);
    let [_, _, w, h] = cx.visible_viewport();
    rune::el().size(w, h).child(base).child(
        rune::el()
            .key("shell-test-tick")
            .size(6., 6.)
            .absolute(0., 0.)
            .hit()
            .on_press(|s: &mut Studio, tx: &mut rune::Tx| {
                s.services_tick(tx);
            }),
    )
}

fn boot(dir: PathBuf, cat: Catalogue, size: (f32, f32), dark: bool) -> Runtime<Studio> {
    let mut studio = Studio::home(dir);
    studio.session.services = cat;
    studio.shell.appearance = if dark {
        Appearance::Night
    } else {
        Appearance::Day
    };
    studio.open_settings(SettingsSection::TextModels);
    let mut rt = Runtime::new(studio, test_view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    rt
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing key {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

fn press_key(rt: &mut Runtime<Studio>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.02);
}

fn rect_of(rt: &Runtime<Studio>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .unwrap_or_else(|| panic!("not presented: {key}"))
        .0
}

fn assert_fully_visible(rt: &Runtime<Studio>, key: &str, size: (f32, f32)) {
    let [x, y, w, h] = rect_of(rt, key);
    assert!(
        x >= 0. && y >= 0. && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
        "{key} clipped at {size:?}: [{x}, {y}, {w}, {h}]"
    );
}

fn assert_inside(rt: &Runtime<Studio>, child: &str, parent: &str) {
    let c = rect_of(rt, child);
    let p = rect_of(rt, parent);
    assert!(
        c[0] >= p[0] - 0.5
            && c[1] >= p[1] - 0.5
            && c[0] + c[2] <= p[0] + p[2] + 0.5
            && c[1] + c[3] <= p[1] + p[3] + 0.5,
        "{child} ({c:?}) escapes {parent} ({p:?})"
    );
}

fn assert_no_overlap(a: [f32; 4], b: [f32; 4], label: &str) {
    let overlap_x = a[0] < b[0] + b[2] - 0.5 && a[0] + a[2] > b[0] + 0.5;
    let overlap_y = a[1] < b[1] + b[3] - 0.5 && a[1] + a[3] > b[1] + 0.5;
    assert!(!(overlap_x && overlap_y), "{label}: {a:?} overlaps {b:?}");
}

fn wait_for_idle(rt: &mut Runtime<Studio>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        click(rt, "shell-test-tick");
        if rt.state.gen_ui.saving.is_none() {
            return;
        }
        thread::sleep(Duration::from_millis(15));
    }
    panic!("timed out waiting for background save");
}

#[test]
fn split_card_geometry_fits_all_four_sizes_in_day_and_night() {
    let guard = ConfigEnvGuard::new("geom");
    let sizes = [(840., 560.), (932., 620.), (1110., 680.), (1370., 932.)];
    for size in sizes {
        for dark in [false, true] {
            let mut rt = boot(guard.dir.clone(), synthetic_catalogue(), size, dark);
            assert!(rt.find("provider-search").is_none());
            assert!(rt.find("cfg-save").is_none());

            for key in [
                "cfg-test",
                "cfg-preset-open",
                "providers-split-card",
                "providers-nav-col",
                "providers-split-divider",
                "provider-editor-card",
                "cfg-detail-header",
                "cfg-enabled",
                "cfg-more",
                "service-entry-0",
                "service-entry-1",
                "service-entry-2",
            ] {
                assert_fully_visible(&rt, key, size);
            }
            assert_inside(&rt, "providers-nav-col", "providers-split-card");
            assert_inside(&rt, "providers-split-divider", "providers-split-card");
            assert_inside(&rt, "provider-editor-card", "providers-split-card");
            assert_inside(&rt, "service-dot-0", "service-entry-0");
            assert_inside(&rt, "service-dot-1", "service-entry-1");
            assert_inside(&rt, "service-dot-2", "service-entry-2");
            assert_no_overlap(
                rect_of(&rt, "providers-nav-col"),
                rect_of(&rt, "provider-editor-card"),
                "nav vs detail",
            );
            assert_no_overlap(
                rect_of(&rt, "cfg-enabled"),
                rect_of(&rt, "cfg-more"),
                "enabled switch vs more",
            );
            let divider = rect_of(&rt, "providers-split-divider");
            let card = rect_of(&rt, "providers-split-card");
            assert!((divider[2] - 1.0).abs() < 0.1, "divider must be 1px wide");
            assert!(
                (divider[3] - (card[3] - 2.0)).abs() < 1.0,
                "divider spans card interior height"
            );

            let row0 = rect_of(&rt, "service-entry-0");
            assert!((row0[3] - 32.0).abs() < 0.5, "nav rows must be 32px tall");
            assert_eq!(rect_of(&rt, "cfg-test")[2], 28.0);
            assert_eq!(rect_of(&rt, "cfg-test")[3], 28.0);
            assert_eq!(rect_of(&rt, "cfg-preset-open")[3], 28.0);
            assert_eq!(rect_of(&rt, "cfg-more")[2], 24.0);
            assert_eq!(rect_of(&rt, "cfg-more")[3], 24.0);

            // Toggle inline template picker and verify clean swap + back button
            click(&mut rt, "cfg-preset-open");
            assert!(rt.find("provider-editor-card").is_none());
            assert_fully_visible(&rt, "provider-template-picker", size);
            assert_inside(&rt, "provider-template-picker", "providers-split-card");
            assert_fully_visible(&rt, "template-back", size);
            let c0 = rect_of(&rt, "cfg-add-chat-preset-openai-chat");
            let c1 = rect_of(&rt, "cfg-add-chat-preset-anthropic-chat");
            assert!((c0[3] - 60.0).abs() < 0.5, "template cards must be 60px tall");
            assert!(
                (c0[1] - c1[1]).abs() < 0.5,
                "template picker uses 2-column grid"
            );
            assert_no_overlap(c0, c1, "template grid columns");

            click(&mut rt, "template-back");
            assert!(rt.find("provider-template-picker").is_none());
            assert_fully_visible(&rt, "provider-editor-card", size);

            // Toggle picker again via header button closes it cleanly
            click(&mut rt, "cfg-preset-open");
            assert!(rt.find("provider-template-picker").is_some());
            click(&mut rt, "cfg-preset-open");
            assert!(rt.find("provider-template-picker").is_none());
        }
    }
}

#[test]
fn nav_draft_indicator_and_status_dot_tones() {
    let guard = ConfigEnvGuard::new("nav");
    let mut rt = boot(guard.dir.clone(), synthetic_catalogue(), (1110., 680.), false);

    // Unsaved draft shows up in left nav with `"草稿"` indicator
    rt.state.gen_ui.editor = Some(Form::blank_for(paida_generation::ProviderKind::Text));
    rt.invalidate();
    rt.frame(0.05);
    assert_fully_visible(&rt, "provider-draft-tag", (1110., 680.));
    assert_inside(&rt, "provider-draft-tag", "providers-nav-col");

    // Verify status dot tone ordering
    let mut p = Profile::new(Driver::Openai, "dot-test".into());
    p.capabilities = vec![Capability::Chat];
    assert_eq!(status_dot_tone(&p), SUCCESS);
    p.credential = Some(Credential::Env("PAIDA_MISSING_TEST_VAR_XYZ".into()));
    assert_eq!(status_dot_tone(&p), WARNING);
    p.enabled = false;
    assert_eq!(status_dot_tone(&p), DISABLED);
    let mut no_cap = Profile::new(Driver::Openai, "empty-cap".into());
    no_cap.capabilities.clear();
    assert_eq!(status_dot_tone(&no_cap), WARNING);
    no_cap.enabled = false;
    assert_eq!(status_dot_tone(&no_cap), DISABLED);
    assert_ne!(DANGER, DISABLED);
}

#[test]
fn overflow_rename_enter_esc_blur_and_enable_switch_autosave() {
    let guard = ConfigEnvGuard::new("actions");
    let mut rt = boot(guard.dir.clone(), synthetic_catalogue(), (1110., 680.), true);

    // 1. Overflow -> Rename -> Escape cancels without saving
    click(&mut rt, "cfg-more");
    assert_fully_visible(&rt, "cfg-overflow-menu", (1110., 680.));
    assert_fully_visible(&rt, "cfg-rename", (1110., 680.));
    assert_fully_visible(&rt, "cfg-default", (1110., 680.));
    assert_fully_visible(&rt, "cfg-test-menu", (1110., 680.));
    assert_fully_visible(&rt, "cfg-delete", (1110., 680.));
    click(&mut rt, "cfg-rename");
    assert!(rt.find("cfg-overflow-menu").is_none());
    assert_fully_visible(&rt, "cfg-rename-input", (1110., 680.));
    press_key(&mut rt, Key::Escape);
    assert!(rt.find("cfg-rename-input").is_none());
    assert_eq!(rt.state.session.services.profiles()[0].name, "OpenAI 预设");

    // 2. Overflow -> Rename -> Enter commits & triggers autosave
    click(&mut rt, "cfg-more");
    click(&mut rt, "cfg-rename");
    rt.state.gen_ui.editor.as_mut().unwrap().rename_edit = TextEdit::new("新网关");
    rt.invalidate();
    rt.frame(0.02);
    click(&mut rt, "cfg-rename-input");
    rt.ime(Ime::Commit("A".into()));
    rt.frame(0.02);
    press_key(&mut rt, Key::Enter);
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(rt.find("cfg-rename-input").is_none());
    let saved_name = rt.state.session.services.profiles()[0].name.clone();
    assert!(saved_name.starts_with("新网关"));

    // 3. Inline rename blur commits & triggers autosave
    click(&mut rt, "cfg-more");
    click(&mut rt, "cfg-rename");
    rt.state.gen_ui.editor.as_mut().unwrap().rename_edit = TextEdit::new("失焦名称");
    rt.state.gen_ui.editor.as_mut().unwrap().rename_edit.focused = true;
    rt.state.gen_ui.editor.as_mut().unwrap().poll_blur();
    rt.state.gen_ui.editor.as_mut().unwrap().rename_edit.focused = false;
    click(&mut rt, "shell-test-tick");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(rt.state.session.services.profiles()[0].name, "失焦名称");

    // 4. Enable switch flips state & immediately triggers autosave (off then on)
    assert!(rt.state.session.services.profiles()[0].enabled);
    click(&mut rt, "cfg-enabled");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(!rt.state.session.services.profiles()[0].enabled);
    click(&mut rt, "cfg-enabled");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(rt.state.session.services.profiles()[0].enabled);

    // 5. Overflow -> Default triggers autosave
    click(&mut rt, "cfg-more");
    click(&mut rt, "cfg-default");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(
        rt.state
            .session
            .services
            .resolve(Capability::Chat, None)
            .is_ok_and(|p| p.id == "preset-one")
    );
}

#[test]
fn review_edge_cases_rename_switch_errors_resave_and_empty_editor() {
    use super::super::Field;
    use super::toast::ToastKind;
    use std::sync::mpsc;

    let guard = ConfigEnvGuard::new("edge-cases");
    let mut rt = boot(guard.dir.clone(), synthetic_catalogue(), (1110., 680.), false);

    // 1. Re-clicking active saved provider preserves in-progress edits & active rename.
    rt.state.gen_ui.editor.as_mut().unwrap().fields[Field::Address as usize] =
        TextEdit::new("https://edited.example.com/v1");
    click(&mut rt, "cfg-more");
    click(&mut rt, "cfg-rename");
    rt.state.gen_ui.editor.as_mut().unwrap().rename_edit = TextEdit::new("暂存名称");
    rt.invalidate();
    rt.frame(0.02);
    click(&mut rt, "service-entry-0");
    let ed = rt.state.gen_ui.editor.as_ref().unwrap();
    assert!(ed.renaming);
    assert_eq!(ed.rename_edit.text, "暂存名称");
    assert_eq!(ed.value(Field::Address), "https://edited.example.com/v1");

    // 2. Switching provider while renaming commits valid rename and flushes before switch.
    rt.state.gen_ui.editor.as_mut().unwrap().fields[Field::Address as usize] =
        TextEdit::new("https://api.example.com/v1");
    click(&mut rt, "service-entry-1");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(rt.state.session.services.profiles()[0].name, "暂存名称");
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().profile.id,
        "custom-one"
    );

    // 3. >64-char rename shows Error toast; Escape cancels rename and clears Field::Name error.
    click(&mut rt, "cfg-more");
    click(&mut rt, "cfg-rename");
    rt.state.gen_ui.editor.as_mut().unwrap().rename_edit = TextEdit::new("长".repeat(65));
    rt.invalidate();
    rt.frame(0.02);
    click(&mut rt, "cfg-rename-input");
    press_key(&mut rt, Key::Enter);
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .field_errors
            .contains_key(&Field::Name)
    );
    assert!(
        rt.state
            .gen_ui
            .toasts
            .items()
            .iter()
            .any(|t| t.kind == ToastKind::Error)
    );
    assert_fully_visible(&rt, "cfg-toasts", (1110., 680.));
    press_key(&mut rt, Key::Escape);
    let ed = rt.state.gen_ui.editor.as_ref().unwrap();
    assert!(!ed.renaming);
    assert!(!ed.field_errors.contains_key(&Field::Name));

    // 4. Floating toasts stay hidden while a model modal dialog is open.
    rt.state.gen_ui.editor.as_mut().unwrap().open_model_modal_new();
    rt.invalidate();
    rt.frame(0.02);
    assert!(rt.find("cfg-toasts").is_none());
    rt.state.gen_ui.editor.as_mut().unwrap().cancel_model_modal();
    rt.invalidate();
    rt.frame(0.02);

    // 5. Escape resets overflow_menu deleting confirmation flag.
    click(&mut rt, "cfg-more");
    click(&mut rt, "cfg-delete");
    assert!(rt.state.gen_ui.editor.as_ref().unwrap().deleting);
    press_key(&mut rt, Key::Escape);
    let ed = rt.state.gen_ui.editor.as_ref().unwrap();
    assert!(!ed.overflow_menu);
    assert!(!ed.deleting);

    // 6. Long draft name keeps status dot strictly inside draft row bounds.
    let mut draft = Form::blank_for(paida_generation::ProviderKind::Text);
    draft.fields[Field::Name as usize] = TextEdit::new("非常长的未保存草稿名称用于验证状态点不越界");
    rt.state.gen_ui.editor = Some(draft);
    rt.invalidate();
    rt.frame(0.05);
    assert_inside(&rt, "service-dot-3", "service-entry-3");
    assert_inside(&rt, "provider-draft-tag", "service-entry-3");

    // 7. Dirty edit while saving is in flight sets `needs_resave` and flushes on finish.
    click(&mut rt, "service-entry-0");
    let (_hold_tx, hold_rx) = mpsc::channel();
    rt.state.gen_ui.saving = Some(hold_rx);
    rt.state.gen_ui.saving_meta = Some(super::autosave::SavingMeta::non_save("preset-one".into()));
    click(&mut rt, "cfg-enabled"); // flips true -> false while saving == Some
    assert!(rt.state.gen_ui.needs_resave);
    let (done_tx, done_rx) = mpsc::channel();
    done_tx
        .send(super::super::Finish::Probe(Ok("probe ok".into())))
        .unwrap();
    rt.state.gen_ui.saving = Some(done_rx);
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(!rt.state.gen_ui.needs_resave);
    assert!(!rt.state.session.services.profiles()[0].enabled);

    // 8. cfg-preset-open cancels active rename, skips poll_blur, and works with editor == None.
    click(&mut rt, "cfg-more");
    click(&mut rt, "cfg-rename");
    rt.state.gen_ui.editor.as_mut().unwrap().rename_edit = TextEdit::new("不应提交");
    rt.state.gen_ui.editor.as_mut().unwrap().rename_edit.focused = true;
    click(&mut rt, "cfg-preset-open");
    assert_fully_visible(&rt, "provider-template-picker", (1110., 680.));
    assert!(!rt.state.gen_ui.editor.as_ref().unwrap().renaming);
    // Even if a field blurs while picking_template is true, services_tick skips poll_blur.
    rt.state.gen_ui.editor.as_mut().unwrap().fields[Field::Name as usize].focused = true;
    rt.state.gen_ui.editor.as_mut().unwrap().poll_blur();
    rt.state.gen_ui.editor.as_mut().unwrap().fields[Field::Name as usize] = TextEdit::new("未失焦");
    click(&mut rt, "shell-test-tick");
    assert!(rt.state.gen_ui.saving.is_none());

    rt.state.gen_ui.editor = None;
    rt.state.gen_ui.picking_template = false;
    rt.invalidate();
    rt.frame(0.05);
    click(&mut rt, "cfg-preset-open");
    assert_fully_visible(&rt, "provider-template-picker", (1110., 680.));

    // 9. Switching provider with dirty edit during an in-flight non-save task saves before switch.
    click(&mut rt, "service-entry-0");
    let (_hold_tx2, hold_rx2) = mpsc::channel();
    rt.state.gen_ui.saving = Some(hold_rx2);
    rt.state.gen_ui.saving_meta = Some(super::autosave::SavingMeta::non_save("preset-one".into()));
    rt.state.gen_ui.editor.as_mut().unwrap().fields[Field::Name as usize] =
        TextEdit::new("探活期间修改");
    click(&mut rt, "service-entry-1");
    assert!(rt.state.gen_ui.needs_resave);
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().profile.id,
        "preset-one"
    );
    let (done_tx2, done_rx2) = mpsc::channel();
    done_tx2
        .send(super::super::Finish::Probe(Ok("probe ok".into())))
        .unwrap();
    rt.state.gen_ui.saving = Some(done_rx2);
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert!(!rt.state.gen_ui.needs_resave);
    assert_eq!(
        rt.state.session.services.profiles()[0].name,
        "探活期间修改"
    );
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().profile.id,
        "custom-one"
    );

    // 10. Editing a field then clicking + 添加供应商 and picking a template flushes dirty edits first.
    rt.state.gen_ui.editor.as_mut().unwrap().fields[Field::Address as usize] =
        TextEdit::new("https://saved-before-template.example/v1");
    click(&mut rt, "cfg-preset-open");
    assert_fully_visible(&rt, "provider-template-picker", (1110., 680.));
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(
        rt.state.session.services.profiles()[1].base_url,
        "https://saved-before-template.example/v1"
    );
    // Programmatic/direct select_template on a dirty editor also flushes before switching to the new draft.
    click(&mut rt, "template-back");
    rt.state.gen_ui.editor.as_mut().unwrap().fields[Field::Address as usize] =
        TextEdit::new("https://saved-in-select-template.example/v1");
    rt.state.gen_ui.picking_template = true;
    rt.invalidate();
    rt.frame(0.05);
    let scroll_r = rect_of(&rt, "template-picker-scroll");
    let sx = scroll_r[0] + scroll_r[2] * 0.5;
    let sy = scroll_r[1] + scroll_r[3] * 0.5;
    for _ in 0..8 {
        if rt
            .find("cfg-add-blank")
            .is_some_and(|(_, cy)| cy < scroll_r[1] + scroll_r[3] - 12.)
        {
            break;
        }
        rt.wheel(sx, sy, -180.);
        rt.frame(0.02);
    }
    click(&mut rt, "cfg-add-blank");
    wait_for_idle(&mut rt, Duration::from_secs(3));
    assert_eq!(
        rt.state.session.services.profiles()[1].base_url,
        "https://saved-in-select-template.example/v1"
    );
    assert!(!rt.state.gen_ui.editor.as_ref().unwrap().existing);
}

#[test]
fn standalone_settings_view_reuses_split_card_and_inline_picker() {
    let size = (840., 560.);
    let mut studio = Studio::demo();
    studio.session.services = synthetic_catalogue();
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..3 {
        rt.frame(0.02);
    }
    click(&mut rt, "service-settings");
    assert_fully_visible(&rt, "providers-split-card", size);
    assert_fully_visible(&rt, "providers-split-divider", size);
    assert!(rt.find("provider-search").is_none());
    assert!(rt.find("cfg-save").is_none());
    click(&mut rt, "cfg-preset-open");
    assert_fully_visible(&rt, "provider-template-picker", size);
    click(&mut rt, "template-back");
    assert_fully_visible(&rt, "provider-editor-card", size);
    click(&mut rt, "cfg-close");
}
