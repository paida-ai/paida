//! Studio 12.11 desktop UI interaction tests covering AssetCard & A7 cross-episode
//! variants, ContinuityPack drawer, hybrid anchored ReferenceToVideo strip,
//! CreationSpec-gated shot controls, and transparent wire preview.
use super::*;
use paida_core::render::{ShotSettings, VideoMode};
use paida_generation::{
    AnchorStrength, Catalogue, Driver, ModelEntry, ModelModality, MotionGuidance, Profile, Settings,
};

// Minimal valid 1x1 RGB PNG.
const TINY_PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0,
    0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 8, 215, 99, 248, 207, 192, 0, 0, 3, 1, 1,
    0, 24, 221, 141, 176, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn attach_png(ui: &mut Ui, id: Id, name: &str) {
    let rel = PathBuf::from("media").join(name);
    let abs = ui.state.session.root.join(&rel);
    fs::create_dir_all(abs.parent().unwrap()).unwrap();
    fs::write(&abs, TINY_PNG).unwrap();
    let mut node = ui.state.board.get(id).unwrap().clone();
    node.image = Some(rel);
    ui.state.session.board.put(node);
    ui.state.after_edit();
    frame(ui);
}

fn attach_dummy_video(ui: &mut Ui, id: Id, name: &str) {
    let rel = PathBuf::from("media").join(name);
    let abs = ui.state.session.root.join(&rel);
    fs::create_dir_all(abs.parent().unwrap()).unwrap();
    fs::write(&abs, b"fake-mp4-for-ui-gating").unwrap();
    let mut node = ui.state.board.get(id).unwrap().clone();
    node.roll
        .receive(paida_core::video::Clip::new(1, rel, [640, 360], 2.0));
    ui.state.session.board.put(node);
    ui.state.after_edit();
    frame(ui);
}

fn tela_h3_provider(ui: &mut Ui, cfg: Option<f32>) {
    let mut p = Profile::new(Driver::Tela, "tela-local".into());
    p.name = "Tela H3 本地".into();
    p.base_url = "http://127.0.0.1:18080".into();
    let mut entry = ModelEntry::new("h3".into(), ModelModality::Video);
    entry.label = "Singularity H3".into();
    entry.enable_tela_h3();
    if let Some(t) = entry.tela.as_mut() {
        t.cfg = cfg;
        t.default_negative_prompt = "watermark, subtitles".into();
    }
    p.models.push(entry);
    p.sync_capabilities_from_models();
    let defaults = p.capabilities.iter().map(|&c| (c, p.id.clone())).collect();
    ui.state.session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults,
    })
    .unwrap();
    frame(ui);
}

fn replace_text(ui: &mut Ui, key: &str, value: &str) {
    click(ui, key);
    ui.key(KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods {
            cmd: cfg!(target_os = "macos"),
            ctrl: !cfg!(target_os = "macos"),
            ..Default::default()
        },
    });
    ui.key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::default(),
    });
    if !value.is_empty() {
        ui.ime(Ime::Commit(value.into()));
    }
    frame(ui);
}

fn reveal_click(ui: &mut Ui, scroll_key: &str, key: &str) {
    for _ in 0..20 {
        let [sx, sy, sw, sh] = rect(ui, scroll_key);
        if let Some((r, _)) = ui.presented(key)
            && r[1] >= sy - 0.5
            && r[1] + r[3] <= sy + sh + 0.5
        {
            click(ui, key);
            return;
        }
        ui.wheel(sx + sw * 0.5, sy + sh * 0.5, -90.);
        frame(ui);
    }
    click(ui, key);
}

#[test]
fn asset_card_and_cross_canvas_variant_preserve_mother_card_in_both_themes() {
    for (size, dark) in [((1370., 932.), false), ((840., 560.), true)] {
        let (_tmp, mut ui, char_id) =
            fixture(Kind::Image, Some(AssetRole::Character), size, dark, 420., 220.);
        attach_png(&mut ui, char_id, "linlan-ep1.png");
        let ep1 = ui.state.board.active_canvas_id();
        let ep2 = ui.state.session.create_canvas("第二集").unwrap();
        ui.state.session.switch_canvas(ep1).unwrap();
        ui.state.session.selected = vec![char_id];
        ui.state.after_edit();
        frame(&mut ui);

        // Open AssetCard editor from card Design menu and save structured identity.
        click(&mut ui, "shot-design");
        click(&mut ui, "shot-asset-card");
        inside(&ui, "asset-card-editor", size);
        replace_text(&mut ui, "asset-card-subject-key", "char-linlan");
        replace_text(&mut ui, "asset-card-variant-label", "灰外套 · 第一集");
        replace_text(&mut ui, "asset-card-locked-traits", "鹅蛋脸，细圆框眼镜");
        replace_text(&mut ui, "asset-card-variable-traits", "深灰短外套");
        click(&mut ui, "asset-card-save");
        assert!(ui.find("asset-card-editor").is_none());

        let mother = ui.state.board.get(char_id).unwrap().asset_card.clone().unwrap();
        assert_eq!(mother.subject_key, "char-linlan");
        assert_eq!(mother.variant_label.as_deref(), Some("灰外套 · 第一集"));
        assert_eq!(mother.locked_traits, vec!["鹅蛋脸", "细圆框眼镜"]);
        assert_eq!(mother.variable_traits, vec!["深灰短外套"]);

        // Create Episode 2 variant without modifying Episode 1 mother card (A7).
        click(&mut ui, "shot-design");
        click(&mut ui, "shot-create-variant");
        inside(&ui, "asset-card-editor", size);
        replace_text(&mut ui, "asset-variant-label", "红外套 · 第二集");
        replace_text(&mut ui, "asset-variant-traits", "酒红长外套，微湿碎发");
        click(&mut ui, &format!("asset-variant-canvas-{ep2}"));
        click(&mut ui, "asset-variant-confirm");
        assert!(ui.find("asset-card-editor").is_none());

        // Mother card on Episode 1 is completely untouched.
        assert_eq!(
            ui.state.board.get(char_id).unwrap().asset_card.as_deref(),
            Some(mother.as_ref())
        );

        // Variant exists on Episode 2 with inherited locked_traits and base_node_id.
        ui.state.session.switch_canvas(ep2).unwrap();
        ui.state.after_edit();
        frame(&mut ui);
        let variant_node = ui
            .state
            .board
            .nodes
            .values()
            .find(|n| {
                n.asset_card
                    .as_deref()
                    .and_then(|c| c.variant_label.as_deref())
                    == Some("红外套 · 第二集")
            })
            .expect("variant created on episode 2 canvas");
        let vcard = variant_node.asset_card.as_deref().unwrap();
        assert_eq!(vcard.subject_key, "char-linlan");
        assert_eq!(vcard.base_node_id, Some(char_id));
        assert_eq!(vcard.locked_traits, vec!["鹅蛋脸", "细圆框眼镜"]);
        assert_eq!(vcard.variable_traits, vec!["酒红长外套", "微湿碎发"]);
    }
}

#[test]
fn continuity_pack_drawer_creates_extracts_applies_and_persists_without_clipping() {
    for (size, dark) in [((1370., 932.), true), ((840., 560.), false)] {
        let (_tmp, mut ui, video_id) = fixture(Kind::Video, None, size, dark, 520., 260.);
        tela_h3_provider(&mut ui, Some(2.0));
        let char_id = ui
            .state
            .session
            .create_with_role(
                Kind::Image,
                [120., 120.],
                "林岚定妆",
                "",
                Some(AssetRole::Character),
            )
            .unwrap();
        let prop_id = ui
            .state
            .session
            .create_with_role(
                Kind::Image,
                [120., 460.],
                "牛皮公文包",
                "",
                Some(AssetRole::Prop),
            )
            .unwrap();
        let stage_id = ui
            .state
            .session
            .create_with_role(Kind::Stage3D, [880., 120.], "办公室片场", "", None)
            .unwrap();
        attach_png(&mut ui, char_id, "char.png");
        attach_png(&mut ui, prop_id, "prop.png");
        ui.state.session.selected = vec![video_id];
        ui.state.after_edit();
        frame(&mut ui);

        // Open asset drawer -> switch to «锁定包» tab.
        click(&mut ui, "production-library");
        click(&mut ui, "production-tab-2");
        inside(&ui, "production-pack-new", size);
        inside(&ui, "production-pack-from-stage", size);

        // Create a pack manually with Character + Prop + anti-text.
        click(&mut ui, "production-pack-new");
        replace_text(&mut ui, "pack-edit-name", "办公室 · 窗边对白");
        reveal_click(&mut ui, "pack-edit-scroll", &format!("pack-pick-char-{char_id}"));
        reveal_click(&mut ui, "pack-edit-scroll", &format!("pack-pick-prop-{prop_id}"));
        click(&mut ui, "pack-edit-save");
        assert_eq!(ui.state.board.continuity_packs.len(), 1);
        let pack_id = *ui.state.board.continuity_packs.keys().next().unwrap();

        // Extract a second pack directly from the 3D Stage node.
        click(&mut ui, "production-pack-from-stage");
        assert_eq!(ui.state.board.continuity_packs.len(), 2);
        assert!(
            ui.state
                .board
                .continuity_packs
                .values()
                .any(|p| p.stage_anchor.as_ref().is_some_and(|a| a.stage_node_id == stage_id))
        );

        // Apply the first pack to the selected Video shot.
        ui.state.session.selected = vec![video_id];
        ui.state.after_edit();
        frame(&mut ui);
        click(&mut ui, &format!("production-pack-apply-{pack_id}"));
        assert_eq!(
            ui.state
                .draft
                .prefs_for(video_id)
                .and_then(|p| p.continuity_pack_id),
            Some(pack_id)
        );
        // Pack thumbnails appear read-only with lock badge in edit-panel strip.
        assert!(ui.presented(&format!("pack-ref-{char_id}")).is_some());
        assert!(ui.presented(&format!("pack-ref-{prop_id}")).is_some());

        // Delete the second pack: nodes and media remain untouched.
        let stage_pack_id = *ui
            .state
            .board
            .continuity_packs
            .keys()
            .find(|&&k| k != pack_id)
            .unwrap();
        click(&mut ui, &format!("production-pack-delete-{stage_pack_id}"));
        assert_eq!(ui.state.board.continuity_packs.len(), 1);
        assert!(ui.state.board.get(stage_id).is_some());
    }
}

#[test]
fn hybrid_anchored_reference_strip_spec_gating_and_transparent_preview() {
    let size = (1370., 932.);
    let (_tmp, mut ui, video_id) = fixture(Kind::Video, None, size, false, 480., 260.);
    tela_h3_provider(&mut ui, Some(2.0));

    let char_id = ui
        .state
        .session
        .create_with_role(
            Kind::Image,
            [80., 120.],
            "林岚主锚",
            "",
            Some(AssetRole::Character),
        )
        .unwrap();
    let first_id = ui
        .state
        .session
        .create(Kind::Image, [80., 360.], "起幅帧", "")
        .unwrap();
    let last_id = ui
        .state
        .session
        .create(Kind::Image, [80., 600.], "收幅帧", "")
        .unwrap();
    let guide_vid = ui
        .state
        .session
        .create(Kind::Video, [80., 840.], "3D动作预演", "")
        .unwrap();
    attach_png(&mut ui, char_id, "char_lock.png");
    attach_png(&mut ui, first_id, "first_frame.png");
    attach_png(&mut ui, last_id, "last_frame.png");
    attach_dummy_video(&mut ui, guide_vid, "stage3d_guide.mp4");

    let pack = ui
        .state
        .session
        .continuity_pack_create(paida_core::continuity::ContinuityPackCreate {
            name: "桌面递文件锁定包".into(),
            character_node_ids: vec![char_id],
            no_onscreen_text: Some(true),
            ..Default::default()
        })
        .unwrap();

    ui.state.session.selected = vec![video_id];
    ui.state.after_edit();
    ui.state.draft.prefs_mut(video_id).continuity_pack_id = Some(pack.id);
    ui.state.draft.input = crate::studio::panel::media_editor("林岚起身递过文件夹，画面无字");
    ui.state.sync_text();
    frame(&mut ui);

    // 1. In Reference mode on Tela H3 (supports_anchored_reference = true):
    // Unset anchors collapse to a single compact `slot-anchor-toggle` button.
    assert!(ui.presented("slot-anchor-toggle").is_some());
    assert!(ui.presented("slot-anchor-first").is_none());

    // Pick opening and closing anchor frames via the existing slot popover.
    click(&mut ui, "slot-anchor-toggle");
    assert_eq!(
        ui.state.draft.popover,
        Some(NodePopover::FrameSlot(true)),
        "popover after clicking slot-anchor-toggle"
    );
    assert!(
        ui.presented("node-keyframe-slot-popover").is_some(),
        "slot popover missing; elements={:?}",
        ui.elements()
            .into_iter()
            .filter_map(|e| e.key)
            .collect::<Vec<_>>()
    );
    click(&mut ui, &format!("keyframe-opt-{first_id}"));
    assert!(ui.presented("slot-anchor-first").is_some());
    assert!(ui.presented("slot-anchor-last").is_some());
    click(&mut ui, "slot-anchor-last");
    click(&mut ui, &format!("keyframe-opt-{last_id}"));
    assert_eq!(
        composer::anchors::resolve_reference_anchors(&ui.state, video_id),
        (Some(first_id), Some(last_id))
    );

    // Persistence across JSON reopen preserves hybrid anchors + continuity pack.
    ui.state.sync_text();
    let saved_json = ui.state.board.to_json().unwrap();
    let reopened = Board::from_json(&saved_json).unwrap();
    let saved_shot = reopened.get(video_id).unwrap().shot.as_deref().unwrap();
    assert_eq!(saved_shot.video_mode, VideoMode::Reference);
    assert_eq!(saved_shot.keyframes, Some((Some(first_id), Some(last_id))));
    assert_eq!(saved_shot.continuity_pack_id, Some(pack.id));

    // 2. Open shot parameters popover: test CreationSpec-gated controls.
    click(&mut ui, "node-params-trigger");
    inside(&ui, "node-params-popover", size);
    // Anchor strength is enabled because model supports it AND anchors are set.
    reveal_click(&mut ui, "shot-parameters-list", "shot-anchor-balanced");
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().anchor_strength,
        Some(AnchorStrength::Balanced)
    );
    // Motion guidance is disabled when no video reference is attached yet.
    reveal_click(&mut ui, "shot-parameters-list", "shot-motion-semantic_only");
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().motion_guidance,
        None
    );
    // Attach video reference -> motion guidance unlocks.
    ui.state.session.link(guide_vid, video_id, true).unwrap();
    ui.state.draft.prefs_mut(video_id).video_reference_ids = vec![guide_vid];
    ui.state.sync_text();
    frame(&mut ui);
    reveal_click(&mut ui, "shot-parameters-list", "shot-motion-semantic_only");
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().motion_guidance,
        Some(MotionGuidance::SemanticOnly)
    );
    // Bound pack has `no_onscreen_text = true` while shot override is `None`:
    // checkbox displays inherited checked state matching generation_plan.
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().no_onscreen_text,
        None
    );
    let inherited_toggle = ui
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("shot-no-onscreen-text") && !e.exiting)
        .expect("shot-no-onscreen-text present");
    assert!(
        inherited_toggle
            .accessible_name
            .as_deref()
            .is_some_and(|n| n.contains("继承锁定包")),
        "expected inherited pack label, got {:?}",
        inherited_toggle.accessible_name
    );
    assert!(
        ui.elements()
            .into_iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some("防画面文字（继承锁定包）"))
    );
    // Clicking once overrides off (`Some(false)`) because displayed state was inherited ON;
    // clicking again sets explicit `Some(true)`.
    reveal_click(&mut ui, "shot-parameters-list", "shot-no-onscreen-text");
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().no_onscreen_text,
        Some(false)
    );
    reveal_click(&mut ui, "shot-parameters-list", "shot-no-onscreen-text");
    assert_eq!(
        ui.state.draft.prefs_for(video_id).unwrap().no_onscreen_text,
        Some(true)
    );
    reveal_click(&mut ui, "shot-parameters-list", "shot-negative-prompt");
    ui.ime(Ime::Commit("extra prop, text".into()));
    frame(&mut ui);
    ui.state.sync_text();
    assert_eq!(
        ui.state
            .draft
            .prefs_for(video_id)
            .unwrap()
            .negative_prompt
            .as_deref(),
        Some("extra prop, text")
    );

    // 3. Open «生成参数与费用» -> «参数与全文» transparent preview.
    // Remove dummy non-mp4 video before real generation_plan so local probe doesn't reject fake bytes.
    ui.state.draft.prefs_mut(video_id).video_reference_ids.clear();
    ui.state.sync_text();
    close(&mut ui);
    click(&mut ui, "shot-price");
    assert!(ui.presented("generation-options").is_some());
    click(&mut ui, "review-preview");
    assert!(ui.presented("review-preview-card").is_some());
    let summary_text = ui
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text.or(e.accessible_name))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(summary_text.contains("<Picture 1>[锁定包]"), "{summary_text}");
    assert!(summary_text.contains("<Picture 2>[起幅]"), "{summary_text}");
    assert!(summary_text.contains("<Picture 3>[收幅]"), "{summary_text}");
    assert!(
        summary_text.contains("CFG 负向引导：已启用"),
        "{summary_text}"
    );
    assert!(summary_text.contains("extra prop, text"), "{summary_text}");
    assert!(summary_text.contains("提示："), "{summary_text}");
    // Original node.prompt on canvas must NEVER be overwritten by anti-text hygiene.
    assert_eq!(
        ui.state.board.get(video_id).unwrap().prompt,
        "林岚起身递过文件夹，画面无字"
    );
    let _ = ShotSettings::default();
}
