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

pub(in crate::studio) fn tela_catalogue() -> Catalogue {
    let p = tela_profile();
    Catalogue::new(Settings {
        version: 1,
        defaults: p.capabilities.iter().map(|&c| (c, p.id.clone())).collect(),
        services: vec![p],
    })
    .unwrap()
}
