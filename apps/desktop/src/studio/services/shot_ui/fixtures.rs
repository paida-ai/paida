//! One synthetic model shared by all four editor surfaces.
use paida_generation::{Catalogue, Driver, ModelEntry, ModelModality, Profile, Settings};

pub(in crate::studio) fn tela_profile() -> Profile {
    let mut p = Profile::new(Driver::Tela, "local-video".into());
    p.name = "试拍".into();
    p.base_url = "http://127.0.0.1:1".into();
    let mut model = ModelEntry::new("shot".into(), ModelModality::Video);
    model.enable_tela_h3();
    p.model = model.id.clone();
    p.models.push(model);
    p.sync_capabilities_from_models();
    p
}

#[test]
fn preview_and_history_distinguish_reference_sound_from_generated_sound() {
    use paida_generation::{Capability, ReferenceAudioUse, RequestExtras, resolve_plan};
    let mut plan = resolve_plan(
        &tela_profile(),
        Capability::Video,
        0,
        None,
        None,
        &RequestExtras::default(),
    )
    .unwrap()
    .unwrap();
    let generated = super::planned_output(&plan).unwrap();
    assert!(generated.contains("成片音轨开启"));
    assert!(!generated.contains("原声") && !generated.contains("引导"));
    plan.capability = Capability::ReferenceToVideo;
    plan.reference_audio_use = Some(ReferenceAudioUse::Guide);
    assert!(
        super::planned_output(&plan)
            .unwrap()
            .contains("参考音频引导生成")
    );
    plan.reference_audio_use = Some(ReferenceAudioUse::Soundtrack);
    assert!(super::plan_lines(&plan).join(" ").contains("沿用原声"));
    plan.generate_audio = Some(false);
    let muted = super::planned_output(&plan).unwrap();
    assert!(muted.contains("音轨关闭") && !muted.contains("原声"));
}

pub(in crate::studio) fn tela_catalogue() -> Catalogue {
    let p = tela_profile();
    Catalogue::new(Settings {
        version: 1,
        defaults: p.capabilities.iter().map(|&c| (c, p.id.clone())).collect(),
        services: vec![p],
    })
    .unwrap()
}
