//! Production Rune controls with an isolated per-test connection. Nothing
//! here sends prompts, uploads files or contacts a catalogue endpoint.
use super::super::state::ModelModalState;
use super::*;
use paida_generation::{Dimensions, ModelSource, ProviderKind, SlotKind, TelaModel};

fn profile(mapped: bool) -> Profile {
    let mut p = Profile::new(Driver::Tela, "local-tela-129".into());
    p.name = "Tela 镜头".into();
    p.kind = Some(ProviderKind::Media);
    p.model = "artist-choice".into();
    let mut row = ModelEntry::new(p.model.clone(), ModelModality::Image);
    if mapped {
        row.enable_tela_h3();
    }
    row.label = "城市短片".into();
    p.models.push(row);
    p.sync_capabilities_from_models();
    p
}

fn open(
    device: &TestDevice,
    p: Profile,
    size: (f32, f32),
    dark: bool,
    managed: bool,
) -> Runtime<Studio> {
    let mut cat = Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults: Default::default(),
    })
    .unwrap();
    cat.managed = managed;
    boot_section(
        device.dir.clone(),
        cat,
        SettingsSection::MediaModels,
        size,
        dark,
    )
}

fn modal(rt: &Runtime<Studio>) -> &ModelModalState {
    rt.state
        .gen_ui
        .editor
        .as_ref()
        .unwrap()
        .model_modal
        .as_ref()
        .unwrap()
}

fn text(rt: &Runtime<Studio>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text.or(e.accessible_name))
        .unwrap_or_else(|| panic!("No text for {key}"))
}

fn reveal(rt: &mut Runtime<Studio>, scroll: &str, key: &str) {
    for _ in 0..30 {
        let [x, y, w, h] = rect_of(rt, scroll);
        let delta = if let Some((r, _)) = rt.presented(key) {
            if r[1] >= y - 0.5 && r[1] + r[3] <= y + h + 0.5 {
                assert_inside(rt, key, scroll);
                return;
            }
            if r[1] < y { 85. } else { -85. }
        } else {
            -85.
        };
        rt.wheel(x + w / 2., y + h / 2., delta);
        rt.frame(0.04);
    }
    panic!("Control {key} not reachable in {scroll}");
}

fn replace(rt: &mut Runtime<Studio>, key: &str, value: &str) {
    click(rt, key);
    rt.key(KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    rt.ime(Ime::Commit(value.into()));
    rt.frame(0.03);
}

#[test]
fn opt_in_is_model_local_and_persists_on_disk_without_switching_other_models() {
    let device = TestDevice::new("tela-save");
    let p = profile(false);
    let unchanged = p.models[0].clone();
    let mut rt = open(&device, p, (1370., 932.), false, false);
    click(&mut rt, "cfg-add-model-open");
    assert!(rt.find("cfg-tela-tab-basic").is_none());
    replace(&mut rt, "cfg-model-id", "alternate");
    replace(&mut rt, "cfg-model-label", "长镜头");
    click(&mut rt, "cfg-tela-h3");
    for word in ["首帧引导", "首尾帧", "全能参考"] {
        assert!(text(&rt, "cfg-tela-summary-modes").contains(word));
    }
    assert!(text(&rt, "cfg-tela-summary-timing").contains("56 帧"));
    click(&mut rt, "cfg-tela-tab-spec");
    replace(&mut rt, "cfg-tela-seconds", "5");
    replace(&mut rt, "cfg-tela-durations", "2, 5, 10");
    let timing = text(&rt, "cfg-tela-duration");
    assert!(
        timing.contains("124 帧") && timing.contains("5.167 秒"),
        "{timing}"
    );
    click(&mut rt, "cfg-tela-level-28");
    let size = text(&rt, "cfg-tela-format-28");
    assert!(size.contains("1280 × 736"), "{size}");
    click(&mut rt, "cfg-tela-format-28");
    click(&mut rt, "cfg-tela-tab-refs");
    replace(&mut rt, "cfg-tela-images", "6");
    replace(&mut rt, "cfg-tela-videos", "2");
    replace(&mut rt, "cfg-tela-audios", "2");
    click(&mut rt, "cfg-tela-reference-forced");
    assert!(text(&rt, "cfg-tela-limits").contains("音频 1 段"));
    click(&mut rt, "cfg-tela-default-off");
    click(&mut rt, "cfg-tela-tab-basic");
    assert!(text(&rt, "cfg-tela-summary-size").contains("1280 × 736"));
    assert!(text(&rt, "cfg-tela-summary-sound").contains("默认静音"));
    let expected = modal(&rt).build_entry().unwrap();
    assert_eq!(expected.id, "alternate");
    assert_eq!(expected.max_input_images, Some(6));
    assert_eq!(expected.max_input_videos, Some(2));
    assert_eq!(expected.durations, vec![2, 5, 10]);
    let mapping = expected.tela.as_ref().unwrap();
    assert_eq!(mapping.default_seconds, 5);
    assert_eq!(mapping.max_input_audios, 2);
    assert!(mapping.force_reference_audio && !mapping.generate_audio);
    assert_eq!(mapping.formats[0].resolution, "720P");
    assert_eq!(
        mapping.formats[0].dimensions,
        Dimensions {
            width: 1280,
            height: 736
        }
    );
    assert!(!device.path.exists());
    assert!(rt.state.gen_ui.saving.is_none());
    click(&mut rt, "cfg-model-save");
    wait_for_idle(&mut rt, Duration::from_secs(4));
    let persisted = Catalogue::from_path(&device.path, false).unwrap();
    let saved = &persisted.profiles()[0];
    assert_eq!(saved.models, [unchanged, expected]);
    let spec = saved
        .creation_spec_for_inputs("alternate", Capability::ReferenceToVideo, 1, 1, 1)
        .unwrap()
        .unwrap();
    assert_eq!(spec.frames_default(), Some(124));
    assert_eq!(spec.slot_limit(SlotKind::Video), 2);
    // ADR 0016 §4: `force_reference_audio` no longer statically clamps audio slots to 1;
    // per-shot modes (`Auto`/`LipSync`/`VoiceGuide`) enforce counts dynamically in `tela/plan.rs`.
    assert_eq!(spec.slot_limit(SlotKind::Audio), 2);
    assert!(spec.supports_lip_sync && spec.supports_lip_sync_window && spec.supports_voice_guide);
    let mut reopened = Form::from(saved.clone(), true, false);
    reopened.open_model_modal_edit(1);
    let rebuilt = reopened
        .model_modal
        .as_ref()
        .unwrap()
        .build_entry()
        .unwrap();
    assert_eq!(&rebuilt, &saved.models[1]);
}

#[test]
fn saving_then_immediately_closing_keeps_both_tela_models_through_a_tab_change() {
    use crate::studio::services::settings_exit::Exit;

    let device = TestDevice::new("tela-immediate-exit");
    let mut rt = open(&device, profile(false), (1370., 932.), false, false);
    click(&mut rt, "cfg-add-model-open");
    replace(&mut rt, "cfg-model-id", "second-tela");
    click(&mut rt, "cfg-tela-h3");
    click(&mut rt, "cfg-model-save");
    // The editor already shows the row. No services_tick has consumed the
    // result yet, even if the background thread finished immediately.
    assert!(rt.find("model-edit-1").is_some());
    rt.update(|s, tx| {
        assert!(s.gen_ui.device_write_pending());
        assert_eq!(s.on_close_request(tx), rune::CloseResponse::Defer);
        assert_eq!(s.gen_ui.pending_exit, Some(Exit::Window));
        assert_eq!(s.on_quit_request(tx), rune::QuitResponse::Defer);
        assert_eq!(s.on_close_request(tx), rune::CloseResponse::Defer);
        assert_eq!(s.gen_ui.pending_exit, Some(Exit::App));
        let mut next = Default::default();
        s.gen_ui.handoff_on_switch(&mut next);
        assert!(!s.gen_ui.device_write_pending());
        assert!(next.device_write_pending());
        assert_eq!(next.pending_exit, Some(Exit::App));
        s.gen_ui = next;
    });
    wait_for_idle(&mut rt, Duration::from_secs(4));
    assert!(rt.state.gen_ui.pending_exit.is_none());
    let reloaded = Catalogue::from_path(&device.path, false).unwrap();
    let models = &reloaded.profiles()[0].models;
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "artist-choice");
    assert!(models[0].tela.is_none());
    assert_eq!(models[1].id, "second-tela");
    assert!(models[1].tela.is_some());
    assert_eq!(&rt.state.session.services.profiles()[0].models, models);
}

#[test]
fn an_exit_waits_for_queued_changes_but_not_for_a_probe_alone() {
    use crate::studio::services::{Finish, SavingMeta, settings_exit::Exit};

    let device = TestDevice::new("tela-after-probe");
    let mut rt = open(&device, profile(true), (1370., 932.), true, false);
    let (send, rx) = std::sync::mpsc::channel();
    rt.update(|s, tx| {
        s.gen_ui.saving = Some(rx);
        s.gen_ui.saving_meta = Some(SavingMeta::non_save("local-tela-129".into()));
        assert_eq!(s.on_close_request(tx), rune::CloseResponse::Close);
        assert_eq!(s.on_quit_request(tx), rune::QuitResponse::Quit);
        let edit = s.gen_ui.editor.as_mut().unwrap();
        edit.profile.models[0]
            .tela
            .as_mut()
            .unwrap()
            .force_reference_audio = true;
        s.maybe_autosave(tx);
        assert!(s.gen_ui.needs_resave);
        assert_eq!(s.on_close_request(tx), rune::CloseResponse::Defer);
        assert_eq!(s.gen_ui.pending_exit, Some(Exit::Window));
        assert!(send.send(Finish::Probe(Ok("已连接".into()))).is_ok());
        s.services_tick(tx);
        assert!(s.gen_ui.device_write_pending());
        assert_eq!(s.gen_ui.pending_exit, Some(Exit::Window));
    });
    wait_for_idle(&mut rt, Duration::from_secs(4));
    assert!(rt.state.gen_ui.pending_exit.is_none());
    let reloaded = Catalogue::from_path(&device.path, false).unwrap();
    let config = reloaded.profiles()[0].models[0].tela.as_ref().unwrap();
    assert!(config.force_reference_audio);
}

#[test]
fn rejected_or_interrupted_saves_do_not_close_or_lock_the_settings_window() {
    use crate::studio::services::{Finish, SavingMeta};

    for disconnected in [true, false] {
        let device = TestDevice::new("tela-save-error");
        let mut rt = open(&device, profile(true), (840., 560.), true, false);
        rt.update(|s, tx| {
            let (send, rx) = std::sync::mpsc::channel();
            s.gen_ui.saving = Some(rx);
            s.gen_ui.saving_meta = Some(SavingMeta {
                is_save: true,
                ..SavingMeta::non_save("local-tela-129".into())
            });
            assert_eq!(s.on_quit_request(tx), rune::QuitResponse::Defer);
            if !disconnected {
                let failure = Finish::Change(
                    s.session.services.clone(),
                    Err("测试写入失败".into()),
                    Some("local-tela-129".into()),
                );
                assert!(send.send(failure).is_ok());
            }
            drop(send);
            s.services_tick(tx);
            assert!(s.gen_ui.pending_exit.is_none());
            assert!(!s.gen_ui.device_write_pending());
            assert!(
                s.gen_ui
                    .toasts
                    .items()
                    .iter()
                    .any(|t| t.kind == ToastKind::Error)
            );
            assert_eq!(s.on_close_request(tx), rune::CloseResponse::Close);
        });
        assert!(!device.path.exists());
    }
}

#[test]
fn display_limits_cover_both_themes_and_small_windows() {
    for size in [(840., 560.), (1110., 680.), (1370., 932.)] {
        for dark in [false, true] {
            let device = TestDevice::new("tela-ui");
            let mut rt = open(&device, profile(true), size, dark, false);
            reveal(&mut rt, "cfg-card-scroll", "model-edit-0");
            assert!(text(&rt, "model-capabilities-0").contains("H3 转换"));
            click(&mut rt, "model-edit-0");
            let save = rect_of(&rt, "cfg-model-save");
            for key in [
                "cfg-tela-tab-basic",
                "cfg-tela-tab-spec",
                "cfg-tela-tab-refs",
                "cfg-tela-h3",
            ] {
                assert_fully_visible(&rt, key, size);
                assert_inside(&rt, key, "cfg-model-dialog");
            }
            reveal(&mut rt, "cfg-model-dialog-scroll", "cfg-tela-summary-sound");
            click(&mut rt, "cfg-tela-tab-spec");
            for v in [0, 7, 14, 21, 28, 35] {
                let key = format!("cfg-tela-level-{v}");
                assert_inside(&rt, &key, "cfg-tela-spec-scroll");
                click(&mut rt, &key);
                let row = format!("cfg-tela-format-{v}");
                reveal(&mut rt, "cfg-tela-spec-scroll", &row);
                assert_no_overlap(rect_of(&rt, &row), save, "size list and fixed footer");
            }
            reveal(&mut rt, "cfg-tela-spec-scroll", "cfg-tela-format-41");
            click(&mut rt, "cfg-tela-format-41");
            assert_eq!(
                modal(&rt).build_entry().unwrap().tela.unwrap().formats[0].resolution,
                "1080P"
            );
            click(&mut rt, "cfg-tela-tab-refs");
            for key in [
                "cfg-tela-images",
                "cfg-tela-videos",
                "cfg-tela-audios",
                "cfg-tela-default-off",
            ] {
                reveal(&mut rt, "cfg-tela-refs-scroll", key);
                assert_no_overlap(rect_of(&rt, key), save, "sound options and footer");
            }
            click(&mut rt, "cfg-tela-default-off");
            click(&mut rt, "cfg-model-reset");
            assert_eq!(
                modal(&rt).build_entry().unwrap().tela,
                Some(TelaModel::default())
            );
            click(&mut rt, "cfg-model-cancel");
            assert!(!device.path.exists());
        }
    }
}

#[test]
fn invalid_geometry_stays_in_the_dialog_and_custom_rows_are_editable() {
    let device = TestDevice::new("tela-geometry");
    let mut rt = open(&device, profile(true), (1370., 932.), true, false);
    click(&mut rt, "model-edit-0");
    click(&mut rt, "cfg-tela-tab-spec");
    click(&mut rt, "cfg-tela-add");
    for (field, value) in [
        ("ratio", "5:3"),
        ("resolution", "预览"),
        ("width", "640"),
        ("height", "385"),
    ] {
        let key = format!("cfg-tela-{field}-0");
        reveal(&mut rt, "cfg-tela-spec-scroll", &key);
        replace(&mut rt, &key, value);
    }
    // A bad row may be concealed by a different resolution group or tab.
    click(&mut rt, "cfg-tela-tab-basic");
    click(&mut rt, "cfg-model-save");
    assert!(modal(&rt).error.as_ref().unwrap().contains("32"));
    assert!(!device.path.exists());
    replace(&mut rt, "cfg-tela-height-0", "384");
    click(&mut rt, "cfg-tela-format-0");
    let mapping = modal(&rt).build_entry().unwrap().tela.unwrap();
    assert_eq!(mapping.formats[0].ratio, "5:3");
    assert_eq!(mapping.formats[0].resolution, "预览");
    assert_eq!(
        mapping.formats[0].dimensions,
        Dimensions {
            width: 640,
            height: 384
        }
    );
    assert_eq!(
        mapping.formats.len(),
        TelaModel::default().formats.len() + 1
    );
    click(&mut rt, "cfg-tela-remove-0");
    assert_eq!(
        modal(&rt).build_entry().unwrap().tela,
        Some(TelaModel::default())
    );
    press_esc(&mut rt);
    assert!(!device.path.exists());
}

#[test]
fn switch_to_generic_retains_each_unsaved_draft_and_existing_catalog_mapping() {
    let device = TestDevice::new("tela-switch");
    let p = profile(false);
    let generic = p.models[0].clone();
    let mut rt = open(&device, p, (1370., 932.), false, false);
    click(&mut rt, "model-edit-0");
    click(&mut rt, "cfg-tela-h3");
    click(&mut rt, "cfg-tela-tab-refs");
    click(&mut rt, "cfg-tela-output-off");
    click(&mut rt, "cfg-tela-tab-basic");
    click(&mut rt, "cfg-tela-generic");
    assert_eq!(modal(&rt).build_entry().unwrap(), generic);
    click(&mut rt, "cfg-tela-h3");
    let draft = modal(&rt).build_entry().unwrap();
    assert_eq!(draft.audio_control, AudioControl::Unsupported);
    assert!(!draft.tela.unwrap().generate_audio);
    click(&mut rt, "cfg-model-cancel");
    assert!(!device.path.exists());
    let mut active = profile(true);
    active.models[0].source = ModelSource::Catalog;
    active.models[0].tela.as_mut().unwrap().default_seconds = 5;
    let mut form = Form::from(active.clone(), true, false);
    let catalog = CatalogModel {
        id: generic.id.clone(),
        display_name: None,
        owned_by: None,
        discovered: Some(generic.clone()),
    };
    assert!(!form.refresh_catalog_entries(&[catalog]));
    assert_eq!(form.profile.models, active.models);
    form.switch_format(crate::studio::services::form::ApiFormat::Custom);
    assert_eq!(form.profile.driver, Driver::Tela);
    assert!(form.status.contains("H3"));
    let incoming = CatalogModel {
        id: generic.id.clone(),
        display_name: None,
        owned_by: None,
        discovered: Some(active.models[0].clone()),
    };
    let mut legacy = profile(false);
    legacy.models[0].source = ModelSource::Catalog;
    let mut ordinary = Form::from(legacy, true, false);
    assert!(!ordinary.refresh_catalog_entries(&[incoming]));
    assert!(ordinary.profile.models[0].tela.is_none());
}

#[test]
fn read_only_mapping_is_inspectable_by_keyboard_and_other_drivers_stay_generic() {
    let device = TestDevice::new("tela-readonly");
    let p = profile(true);
    let mut rt = open(&device, p.clone(), (840., 560.), false, true);
    reveal(&mut rt, "cfg-card-scroll", "model-edit-0");
    click(&mut rt, "model-edit-0");
    rt.focus_by_role("button", "画幅与时长");
    assert!(rt.find_by_role("button", "画幅与时长").unwrap().focused);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.03);
    click(&mut rt, "cfg-tela-level-28");
    let key = "cfg-tela-format-28";
    reveal(&mut rt, "cfg-tela-spec-scroll", key);
    assert!(text(&rt, key).contains("1280 × 736"));
    for item in [
        "cfg-model-save",
        "cfg-model-reset",
        "cfg-tela-add",
        "cfg-tela-edit-28",
        "cfg-tela-remove-28",
    ] {
        assert!(rt.find(item).is_none());
    }
    click(&mut rt, "cfg-tela-tab-refs");
    click(&mut rt, "cfg-tela-reference-forced");
    assert_eq!(modal(&rt).build_entry().unwrap(), p.models[0]);
    assert!(!device.path.exists());
    let mut plain = boot_section(
        device.dir.clone(),
        base_cat(false),
        SettingsSection::MediaModels,
        (1370., 932.),
        false,
    );
    click(&mut plain, "model-edit-0");
    assert!(plain.find("cfg-tela-h3").is_none());
    assert!(plain.find("cfg-tela-tab-spec").is_none());
}

#[test]
fn compatible_legacy_limits_and_defaults_are_retained_per_model() {
    let device = TestDevice::new("tela-narrow-model");
    let mut p = profile(false);
    p.size = Some(Dimensions {
        width: 640,
        height: 384,
    });
    p.seconds = Some(5);
    p.models[0].max_input_images = Some(1);
    p.models[0].max_input_videos = Some(2);
    p.models[0].resolutions = vec!["384P".into()];
    p.models[0].durations = vec![2, 5, 10];
    let mut rt = open(&device, p, (1370., 932.), true, false);
    click(&mut rt, "model-edit-0");
    click(&mut rt, "cfg-tela-h3");
    assert!(text(&rt, "cfg-tela-summary-restricted").contains("首尾帧"));
    assert!(!text(&rt, "cfg-tela-summary-modes").contains("首尾帧"));
    assert!(text(&rt, "cfg-tela-summary-size").contains("640 × 384"));
    click(&mut rt, "cfg-model-save");
    wait_for_idle(&mut rt, Duration::from_secs(5));
    let stored = Catalogue::from_path(&device.path, false).unwrap();
    let model = &stored.profiles()[0].models[0];
    assert_eq!(model.max_input_images, Some(1));
    assert_eq!(model.max_input_videos, Some(2));
    assert_eq!(model.durations, vec![2, 5, 10]);
    let updated = model.tela.as_ref().unwrap();
    assert!(updated.formats.iter().all(|f| f.resolution == "384P"));
    assert_eq!(updated.default_seconds, 5);
    assert_eq!(updated.formats[0].ratio, "5:3");
    assert_eq!(
        updated.formats[0].dimensions,
        Dimensions {
            width: 640,
            height: 384
        }
    );
}

#[test]
fn incompatible_legacy_mapping_stays_editable_until_the_user_repairs_it() {
    let device = TestDevice::new("tela-unmapped-legacy");
    let mut p = profile(false);
    p.models[0].resolutions = vec!["1K".into()];
    let old = p.models[0].clone();
    let mut rt = open(&device, p, (1370., 932.), false, false);
    click(&mut rt, "model-edit-0");
    click(&mut rt, "cfg-tela-h3");
    assert!(text(&rt, "cfg-tela-summary-restricted").contains("暂不可用"));
    click(&mut rt, "cfg-model-save");
    assert!(modal(&rt).error.as_deref().unwrap().contains("恢复默认"));
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().profile.models[0],
        old
    );
    assert!(!device.path.exists());
    click(&mut rt, "cfg-model-reset");
    assert!(rt.find("cfg-tela-summary-restricted").is_none());
    click(&mut rt, "cfg-model-save");
    wait_for_idle(&mut rt, Duration::from_secs(5));
    let stored = Catalogue::from_path(&device.path, false).unwrap();
    assert_eq!(
        stored.profiles()[0].models[0].tela,
        Some(TelaModel::default())
    );
}

#[test]
fn validates_duration_and_separates_input_limits_from_output_audio() {
    let device = TestDevice::new("tela-disabled-audio");
    let mut rt = open(&device, profile(true), (1370., 932.), true, false);
    click(&mut rt, "model-edit-0");
    click(&mut rt, "cfg-tela-tab-spec");
    replace(&mut rt, "cfg-tela-durations", "5, 8");
    click(&mut rt, "cfg-tela-tab-refs");
    click(&mut rt, "cfg-model-save");
    assert!(modal(&rt).error.as_deref().unwrap().contains("默认时长"));
    replace(&mut rt, "cfg-tela-seconds", "8");
    assert!(text(&rt, "cfg-tela-duration").contains("192 帧"));
    click(&mut rt, "cfg-tela-tab-refs");
    replace(&mut rt, "cfg-tela-audios", "4");
    click(&mut rt, "cfg-model-save");
    assert!(modal(&rt).error.as_deref().unwrap().contains("音频上限"));
    replace(&mut rt, "cfg-tela-audios", "2");
    click(&mut rt, "cfg-tela-output-off");
    assert!(text(&rt, "cfg-tela-limits").contains("固定静音"));
    assert!(rt.find("cfg-tela-reference-forced").is_none());
    click(&mut rt, "cfg-tela-output-toggle");
    assert!(text(&rt, "cfg-tela-limits").contains("音频 2 段"));
    for key in [
        "cfg-tela-cap-start",
        "cfg-tela-cap-pair",
        "cfg-tela-cap-video",
        "cfg-tela-cap-refs",
    ] {
        click(&mut rt, key);
    }
    let image = modal(&rt).build_entry().unwrap();
    assert_eq!(image.capabilities, [Capability::Image]);
    assert!(image.durations.is_empty());
    assert_eq!(image.audio_control, AudioControl::Unsupported);
    assert!(rt.find("cfg-tela-output-toggle").is_none());
    click(&mut rt, "cfg-model-cancel");
    assert!(!device.path.exists());
}

#[test]
fn connection_overrides_cannot_shadow_the_new_mapping_or_close_its_draft() {
    let old = profile(true);
    let mut f = Form::from(old.clone(), true, false);
    f.open_model_modal_edit(0);
    f.model_modal.as_mut().unwrap().label_edit = TextEdit::new("合成试拍");
    f.fields[Field::Extra as usize] = TextEdit::new(r#"{"seconds":1}"#);
    let error = f.commit_model_modal().unwrap_err();
    assert!(error.contains("扩展参数"), "{error}");
    assert_eq!(f.profile.models, old.models);
    assert_eq!(f.model_modal.as_ref().unwrap().label_edit.text, "合成试拍");
    f.fields[Field::Extra as usize] = TextEdit::new("");
    f.commit_model_modal().unwrap();
    assert_eq!(f.profile.models[0].label, "合成试拍");
}

#[test]
fn first_model_inherits_visible_nominal_dimensions_without_writing_during_preview() {
    let device = TestDevice::new("tela-prepared");
    let p = Form::from_preset("tela").profile;
    let mut rt = open(&device, p, (1370., 932.), false, false);
    {
        let form = rt.state.gen_ui.editor.as_mut().unwrap();
        form.fields[Field::Width as usize] = TextEdit::new("1280");
        form.fields[Field::Height as usize] = TextEdit::new("720");
        form.fields[Field::Seconds as usize] = TextEdit::new("8");
        form.fields[Field::Limit as usize] = TextEdit::new("1");
    }
    click(&mut rt, "cfg-add-model-open");
    {
        let form = rt.state.gen_ui.editor.as_ref().unwrap();
        assert!(form.profile.models.is_empty());
        assert!(form.profile.size.is_none());
        assert!(form.profile.seconds.is_none());
    }
    replace(&mut rt, "cfg-model-id", "starter");
    click(&mut rt, "cfg-tela-h3");
    let mapping = modal(&rt).build_entry().unwrap().tela.unwrap();
    assert_eq!(
        mapping.formats[0].dimensions,
        Dimensions {
            width: 1280,
            height: 736
        }
    );
    assert_eq!(mapping.default_seconds, 8);
    assert!(text(&rt, "cfg-tela-summary-restricted").contains("首尾帧"));
    click(&mut rt, "cfg-model-cancel");
    assert!(!device.path.exists());
}

#[test]
fn enabling_h3_keeps_a_previously_declared_video_combination() {
    let device = TestDevice::new("tela-tuple");
    let mut p = profile(false);
    let entry = &mut p.models[0];
    entry.modality = ModelModality::Video;
    entry.capabilities = vec![Capability::Video];
    entry.video_profiles = vec![VideoProfile {
        seconds: 5,
        resolution: "720P".into(),
        aspect_ratios: vec!["9:16".into()],
    }];
    p.sync_capabilities_from_models();
    let mut rt = open(&device, p, (1370., 932.), true, false);
    click(&mut rt, "model-edit-0");
    click(&mut rt, "cfg-tela-h3");
    let draft = modal(&rt).build_entry().unwrap();
    let cfg = draft.tela.as_ref().unwrap();
    assert_eq!(cfg.default_seconds, 5);
    assert_eq!(draft.durations, [5]);
    assert_eq!(cfg.formats.len(), 1);
    assert_eq!(cfg.formats[0].ratio, "9:16");
    assert_eq!(cfg.formats[0].resolution, "720P");
    click(&mut rt, "cfg-model-save");
    wait_for_idle(&mut rt, Duration::from_secs(5));
    let stored = Catalogue::from_path(&device.path, false).unwrap();
    let saved = &stored.profiles()[0];
    assert!(saved.supports_model_route("artist-choice", Capability::Video));
    assert_eq!(&saved.models[0], &draft);
}

#[test]
fn tela_refs_tab_edits_and_persists_cfg_negative_prompt_and_motion_thresholds() {
    let device = TestDevice::new("tela-consistency-1211");
    let mut rt = open(&device, profile(true), (1370., 932.), true, false);
    click(&mut rt, "model-edit-0");
    click(&mut rt, "cfg-tela-tab-refs");
    reveal(&mut rt, "cfg-tela-refs-scroll", "cfg-tela-cfg-on");
    click(&mut rt, "cfg-tela-cfg-on");
    reveal(&mut rt, "cfg-tela-refs-scroll", "cfg-tela-cfg-warning");
    assert!(text(&rt, "cfg-tela-cfg-warning").contains("翻倍"));
    reveal(&mut rt, "cfg-tela-refs-scroll", "cfg-tela-cfg-value");
    replace(&mut rt, "cfg-tela-cfg-value", "2.2");
    reveal(&mut rt, "cfg-tela-refs-scroll", "cfg-tela-neg-prompt");
    replace(&mut rt, "cfg-tela-neg-prompt", "subtitles, watermark");
    reveal(&mut rt, "cfg-tela-refs-scroll", "cfg-tela-anchor-balanced");
    replace(&mut rt, "cfg-tela-anchor-balanced", "0.68");
    replace(&mut rt, "cfg-tela-anchor-loose", "0.4");
    replace(&mut rt, "cfg-tela-guide-mp", "0.25");
    click(&mut rt, "cfg-model-save");
    wait_for_idle(&mut rt, Duration::from_secs(5));

    let stored = Catalogue::from_path(&device.path, false).unwrap();
    let saved = stored.profiles()[0].models[0].tela.as_ref().unwrap();
    assert_eq!(saved.cfg, Some(2.2));
    assert_eq!(saved.default_negative_prompt, "subtitles, watermark");
    assert!((saved.anchor_balanced_until - 0.68).abs() < 1e-5);
    assert!((saved.anchor_loose_until - 0.4).abs() < 1e-5);
    assert!((saved.guide_megapixels_balanced - 0.25).abs() < 1e-5);
    assert!(saved.cfg_active());
}
