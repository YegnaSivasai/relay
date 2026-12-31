use super::*;

#[test]
fn primary_button_text_meets_aa_contrast_in_every_theme() {
    for theme in TerminalTheme::ALL {
        let accent = rgb(theme.preset().ansi[4]).into();
        let background = relative_luminance(accent);
        let text = relative_luminance(primary_foreground(accent));
        let contrast = (background.max(text) + 0.05) / (background.min(text) + 0.05);
        assert!(contrast >= 4.5, "{} contrast is {contrast}", theme.label());
    }
}

#[test]
fn bundled_theme_preferences_keep_their_ids() {
    let saved = [
        (TerminalTheme::DraculaDefault, "dracula_default"),
        (TerminalTheme::GitHubDark, "git_hub_dark"),
        (TerminalTheme::GruvboxLight, "gruvbox_light"),
        (TerminalTheme::MiasmaDefault, "miasma_default"),
        (TerminalTheme::TomorrowDefault, "tomorrow_default"),
        (TerminalTheme::MidnightInk, "midnight_ink"),
        (TerminalTheme::Evergreen, "evergreen"),
        (
            TerminalTheme::GraphiteHighContrast,
            "graphite_high_contrast",
        ),
        (TerminalTheme::PaperWhite, "paper_white"),
    ];
    assert_eq!(saved.len(), TerminalTheme::ALL.len());
    for (theme, id) in saved {
        assert!(TerminalTheme::ALL.contains(&theme));
        let json = format!("\"{id}\"");
        assert_eq!(serde_json::from_str::<TerminalTheme>(&json).unwrap(), theme);
        assert_eq!(serde_json::to_string(&theme).unwrap(), json);
    }
}

#[test]
fn graphite_terminal_colors_meet_aa_contrast_on_the_default_background() {
    let preset = TerminalTheme::GraphiteHighContrast.preset();
    let background = rgb(preset.background).into();
    for color in preset
        .ansi
        .into_iter()
        .chain([preset.foreground, preset.cursor])
    {
        let ratio = contrast_ratio(rgb(color).into(), background);
        assert!(ratio >= 4.5, "#{color:06x} has {ratio:.2}:1 contrast");
    }
}

#[test]
fn ssh_and_ec2_icons_are_distinct_and_embedded() {
    let ssh = ssh_icon_path(false);
    let ec2 = ssh_icon_path(true);
    assert_ne!(ssh, ec2);
    for path in [ssh, ec2] {
        let svg = Assets.load(path).unwrap().expect(path);
        assert!(std::str::from_utf8(&svg).unwrap().contains("<svg"));
    }
}

#[test]
fn tab_regression_effects_are_anchored_to_the_bottom_across_tab_heights() {
    for height in [24., 32., 48.] {
        let bounds = Bounds::new(point(px(47.), px(13.)), size(px(144.), px(height)));
        for depth in [0., 1., 2., 5., 11.] {
            let y = tab_effect_y(&bounds, px(depth));
            assert_eq!(y + px(depth), bounds.bottom());
            assert!(y > bounds.center().y);
        }
    }
}
