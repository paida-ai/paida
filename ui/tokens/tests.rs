use super::*;
fn light(color: Swatch, dark: bool) -> f64 {
    let bytes = color.resolve(dark).to_be_bytes();
    let lin = |v: u8| {
        let x = f64::from(v) / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    lin(bytes[1]) * 0.2126 + lin(bytes[2]) * 0.7152 + lin(bytes[3]) * 0.0722
}
#[test]
fn follow_system_respects_both_os_appearances_and_explicit_overrides() {
    for sys in [false, true] {
        assert_eq!(Appearance::System.is_dark(sys), sys);
        assert!(!Appearance::Day.is_dark(sys));
        assert!(Appearance::Night.is_dark(sys));
    }
    for v in [Appearance::System, Appearance::Night, Appearance::Day] {
        assert_eq!(Appearance::parse(v.key()), v);
    }
    assert_eq!(Appearance::parse("invalid"), Appearance::System);
}
#[test]
fn text_contrast_and_interaction_states_in_both_palettes() {
    for dark in [false, true] {
        for (fg, bg) in [
            (INK, BG),
            (INK, PANEL),
            (LESS, SURF),
            (MUTED, CANVAS),
            (ON_MEDIA, MEDIA),
            (HINT_LABEL, HINT_BG),
            (ON_PRIMARY, INK),
            (LINK, BG),
            (SUCCESS, SUCCESS_BG),
            (WARNING, WARNING_BG),
            (INK, SUBMENU.hover),
            (INK, NAME_DIALOG),
            (INK, NAME_ENTRY),
            (INK, PROJECT_HOVER),
            (NOTE_INK, STICKY),
        ] {
            let (a, b) = (light(fg, dark), light(bg, dark));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(ratio >= 4.5, "{fg:?} on {bg:?}, dark={dark}, {ratio}");
        }
        for pair in [TAB, ROW, ACTION, TOOL, FIELD, SUBMENU, TILE, PROJECT] {
            assert_ne!(pair.normal.resolve(dark), pair.hover.resolve(dark));
            assert_ne!(pair.focus.resolve(dark), pair.disabled.resolve(dark));
            assert_ne!(pair.normal.resolve(dark), pair.pressed.resolve(dark));
        }
    }
    for swatch in [
        MEDIA,
        MEDIA_TILE,
        MEDIA_BUTTON,
        ON_MEDIA,
        ON_MEDIA_SECONDARY,
        MEDIA_DIM,
        MEDIA_ACTIVE,
        MEDIA_FAVORITE,
        MEDIA_WARNING,
    ]
    .into_iter()
    .chain(artwork::TINTS)
    {
        assert_eq!(swatch.resolve(false), swatch.resolve(true));
    }
    assert_eq!(ON_MEDIA.resolve(false), ON_MEDIA.resolve(true));
}
