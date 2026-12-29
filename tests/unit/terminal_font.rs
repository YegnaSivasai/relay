use super::TerminalFont;

#[test]
fn migrated_font_preference_uses_cascadia_mono() {
    for saved in [r#""consolas""#, r#""cascadia_mono_nf""#] {
        let font = serde_json::from_str::<TerminalFont>(saved).unwrap();
        assert_eq!(font, TerminalFont::CascadiaMono);
        assert_eq!(serde_json::to_string(&font).unwrap(), r#""cascadia_mono""#);
    }
}

#[test]
fn migrated_jetbrains_preference_uses_regular_family() {
    let font = serde_json::from_str::<TerminalFont>(r#""jet_brains_mono_nl""#).unwrap();
    assert_eq!(font, TerminalFont::JetBrainsMono);
    assert_eq!(font.family(), "JetBrains Mono");
}

#[test]
fn terminal_timestamp_preference_round_trips_and_defaults_to_visible() -> gpui_kit::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("terminal-layout.json");
    std::fs::write(&path, r#"{"line_spacing":3,"padding":6}"#)?;
    let mut layout: super::TerminalLayout = crate::read_json(&path)?;
    assert!(!layout.hide_command_times);
    for hidden in [true, false] {
        layout.hide_command_times = hidden;
        crate::write_json(&path, &layout)?;
        let restored: super::TerminalLayout = crate::read_json(&path)?;
        assert_eq!(restored, layout);
    }
    Ok(())
}

#[test]
fn compact_mode_round_trips_and_changes_spacing() -> gpui_kit::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory
        .path()
        .join(crate::preferences::COMPACT_MODE_PREFERENCE);
    assert_eq!(crate::read_json::<Option<bool>>(&path)?, None);
    for enabled in [true, false] {
        crate::write_json(&path, &enabled)?;
        let restored = crate::read_json::<Option<bool>>(&path)?.unwrap();
        let density = crate::ui::Density::from_compact(restored);
        let standard = crate::ui::Density::Standard;
        assert_eq!(density == crate::ui::Density::Compact, enabled);
        assert_eq!(density.row_height() < standard.row_height(), enabled);
        assert_eq!(density.control_gap() < standard.control_gap(), enabled);
    }
    Ok(())
}
