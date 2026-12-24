use paida_ui::{Hints, Window, appearance, controls, glyph, provider_logo, tokens};
use rune::{Cx, El, Env, Runtime, el};

struct Fixture {
    hints: Hints,
    count: usize,
    model_on: bool,
    provider_on: bool,
    standard_on: bool,
}

impl Default for Fixture {
    fn default() -> Self {
        Self {
            hints: Hints::default(),
            count: 0,
            model_on: true,
            provider_on: false,
            standard_on: true,
        }
    }
}

impl Window for Fixture {
    fn hints(&mut self) -> &mut Hints {
        &mut self.hints
    }
}

fn view(_: &Fixture, cx: &mut Cx<Fixture>) -> El {
    appearance::render(cx.system_dark(), || {
        let mut root = el().size(300., 150.);
        for (key, x, enabled) in [("save", 10., true), ("blocked", 160., false)] {
            root = root.child(
                controls::button(
                    key,
                    "保存项目",
                    120.,
                    36.,
                    true,
                    enabled,
                    |s: &mut Fixture, _| s.count += 1,
                )
                .absolute(x, 20.),
            );
        }
        root
    })
}

fn switch_view(s: &Fixture, cx: &mut Cx<Fixture>) -> El {
    appearance::render(cx.system_dark(), || {
        el().size(240., 120.)
            .child(
                controls::switch(
                    "m-sw",
                    "启用模型",
                    [28., 16.],
                    s.model_on,
                    true,
                    |s: &mut Fixture, _| s.model_on = !s.model_on,
                )
                .absolute(10., 10.),
            )
            .child(
                controls::switch(
                    "h-sw",
                    "启用供应商",
                    [32., 18.],
                    s.provider_on,
                    true,
                    |s: &mut Fixture, _| s.provider_on = !s.provider_on,
                )
                .absolute(60., 10.),
            )
            .child(
                controls::switch(
                    "s-sw",
                    "常规开关",
                    [42., 24.],
                    s.standard_on,
                    true,
                    |s: &mut Fixture, _| s.standard_on = !s.standard_on,
                )
                .absolute(120., 10.),
            )
    })
}

fn icon_view(_: &Fixture, cx: &mut Cx<Fixture>) -> El {
    appearance::render(cx.system_dark(), || {
        el().size(120., 40.)
            .child(glyph::icon("plug", 16., tokens::INK).key("ic-plug").absolute(8., 8.))
            .child(
                glyph::icon("eye-off", 16., tokens::INK)
                    .key("ic-eye-off")
                    .absolute(36., 8.),
            )
            .child(glyph::icon("info", 16., tokens::INK).key("ic-info").absolute(64., 8.))
    })
}

fn switch_geometry(app: &Runtime<Fixture>, key: &str) -> ([f32; 4], [f32; 4], f32, [f32; 4], f32) {
    let elements = app.elements();
    let (sw_idx, sw) = elements
        .iter()
        .enumerate()
        .find(|(_, e)| e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing switch {key}"));
    assert_eq!(sw.role, "switch");
    let (track_idx, track) = elements
        .iter()
        .enumerate()
        .find(|(_, e)| e.parent == Some(sw_idx))
        .unwrap_or_else(|| panic!("missing track for {key}"));
    let knob = elements
        .iter()
        .find(|e| e.parent == Some(track_idx))
        .unwrap_or_else(|| panic!("missing knob for {key}"));
    (sw.rect, track.rect, track.radius, knob.rect, knob.radius)
}

#[test]
fn only_enabled_controls_can_execute_with_either_palette() {
    for dark in [true, false] {
        let mut app = Runtime::new(Fixture::default(), view, (300., 150.), Env::new(dark, 1.));
        app.frame(0.);
        for (x, count) in [(192., 0), (63., 1), (203., 1)] {
            app.pointer_down(x, 32.);
            app.pointer_up(x, 32.);
            app.frame(0.);
            assert_eq!(app.state.count, count);
        }
    }
}

#[test]
fn compact_and_standard_switches_size_track_and_knob_within_bounds() {
    for dark in [true, false] {
        let mut app =
            Runtime::new(Fixture::default(), switch_view, (240., 120.), Env::new(dark, 1.));
        app.frame(0.);

        let (m_sw, m_track, m_tr, m_knob, m_kr) = switch_geometry(&app, "m-sw");
        assert_eq!(m_sw, [10., 10., 28., 16.]);
        assert_eq!(m_track, [10., 10., 28., 16.]);
        assert_eq!(m_tr, 8.);
        assert_eq!(m_knob, [24., 12., 12., 12.]);
        assert_eq!(m_kr, 6.);

        let (h_sw, h_track, h_tr, h_knob, h_kr) = switch_geometry(&app, "h-sw");
        assert_eq!(h_sw, [60., 10., 32., 18.]);
        assert_eq!(h_track, [60., 10., 32., 18.]);
        assert_eq!(h_tr, 9.);
        assert_eq!(h_knob, [62., 12., 14., 14.]);
        assert_eq!(h_kr, 7.);

        let (s_sw, s_track, s_tr, s_knob, s_kr) = switch_geometry(&app, "s-sw");
        assert_eq!(s_sw, [120., 10., 42., 24.]);
        assert_eq!(s_track, [124., 11., 38., 22.]);
        assert_eq!(s_tr, 11.);
        assert_eq!(s_knob, [142., 13., 18., 18.]);
        assert_eq!(s_kr, 9.);

        app.click("m-sw");
        assert!(!app.state.model_on);
        let (_, _, _, m_knob_off, _) = switch_geometry(&app, "m-sw");
        assert_eq!(m_knob_off, [12., 12., 12., 12.]);

        app.click("h-sw");
        assert!(app.state.provider_on);
        let (_, _, _, h_knob_on, _) = switch_geometry(&app, "h-sw");
        assert_eq!(h_knob_on, [76., 12., 14., 14.]);

        app.click("s-sw");
        assert!(!app.state.standard_on);
        let (_, _, _, s_knob_off, _) = switch_geometry(&app, "s-sw");
        assert_eq!(s_knob_off, [126., 13., 18., 18.]);
    }
}

#[test]
fn self_drawn_icons_exist_and_avoid_fallback_path() {
    let more = glyph::icon_path("more").expect("more icon path");
    assert_eq!(glyph::icon_path("unknown-missing-icon"), None);
    for name in ["plug", "eye-off", "info"] {
        let d = glyph::icon_path(name).unwrap_or_else(|| panic!("missing icon {name}"));
        assert!(!d.is_empty(), "empty icon path for {name}");
        assert_ne!(d, more, "icon {name} must not fall back to more");
    }
    for dark in [true, false] {
        let mut app = Runtime::new(Fixture::default(), icon_view, (120., 40.), Env::new(dark, 1.));
        app.frame(0.);
        let elements = app.elements();
        for (key, x) in [("ic-plug", 8.), ("ic-eye-off", 36.), ("ic-info", 64.)] {
            let icon = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing icon element {key}"));
            assert_eq!(icon.rect, [x, 8., 16., 16.]);
        }
    }
}

#[test]
fn provider_logos_cover_all_builtin_presets_and_render_in_day_and_night() {
    use provider_logo::{ProviderBrand, logo};

    let preset_ids = [
        ("openai-chat", ProviderBrand::OpenAi),
        ("anthropic-chat", ProviderBrand::Anthropic),
        ("deepseek-chat", ProviderBrand::DeepSeek),
        ("bigmodel-chat", ProviderBrand::BigModel),
        ("ark-chat", ProviderBrand::Ark),
        ("openrouter-chat", ProviderBrand::OpenRouter),
        ("gemini-chat", ProviderBrand::Gemini),
        ("ollama-chat", ProviderBrand::Ollama),
        ("openai", ProviderBrand::OpenAi),
        ("deepseek", ProviderBrand::DeepSeek),
        ("gemini", ProviderBrand::Gemini),
        ("openrouter", ProviderBrand::OpenRouter),
        ("ark", ProviderBrand::Ark),
        ("new-api", ProviderBrand::NewApi),
        ("fal", ProviderBrand::Fal),
        ("wavespeed", ProviderBrand::WaveSpeed),
        ("runway", ProviderBrand::Runway),
        ("comfyui", ProviderBrand::ComfyUi),
        ("tela", ProviderBrand::Tela),
    ];
    for (id, expected) in preset_ids {
        assert_eq!(
            ProviderBrand::from_preset_id(id),
            Some(expected),
            "preset {id} must resolve to {expected:?}"
        );
    }
    assert_eq!(ProviderBrand::from_preset_id("custom-chat"), None);
    assert_eq!(
        ProviderBrand::resolve(None, "https://api.deepseek.com/v1", "自定义"),
        Some(ProviderBrand::DeepSeek)
    );
    assert_eq!(
        ProviderBrand::resolve(None, "https://api.anthropic.com", "自定义"),
        Some(ProviderBrand::Anthropic)
    );
    assert_eq!(
        ProviderBrand::resolve(None, "https://custom.example.com/v1", "自建网关"),
        None
    );

    fn logos_view(_: &Fixture, cx: &mut Cx<Fixture>) -> El {
        appearance::render(cx.system_dark(), || {
            let mut root = el().size(480., 120.);
            for (i, brand) in ProviderBrand::ALL.iter().enumerate() {
                let x = 8. + i as f32 * 28.;
                root = root
                    .child(logo(*brand, 16.).key(format!("brand16-{i}")).absolute(x, 12.))
                    .child(logo(*brand, 20.).key(format!("brand20-{i}")).absolute(x, 48.));
            }
            root
        })
    }

    for dark in [true, false] {
        let mut app =
            Runtime::new(Fixture::default(), logos_view, (480., 120.), Env::new(dark, 1.));
        app.frame(0.);
        let elements = app.elements();
        for i in 0..ProviderBrand::ALL.len() {
            let x = 8. + i as f32 * 28.;
            let e16 = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(&format!("brand16-{i}")))
                .unwrap_or_else(|| panic!("missing brand16-{i}"));
            assert_eq!(e16.rect, [x, 12., 16., 16.]);
            let e20 = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(&format!("brand20-{i}")))
                .unwrap_or_else(|| panic!("missing brand20-{i}"));
            assert_eq!(e20.rect, [x, 48., 20., 20.]);
        }
    }
}
