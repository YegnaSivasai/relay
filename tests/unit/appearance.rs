use super::*;

#[test]
fn primary_button_text_meets_aa_contrast_in_every_theme() {
    for theme in TerminalTheme::ALL {
        let accent = rgb(theme.palette().ansi[4].unwrap_or(0xbd93f9)).into();
        let background = relative_luminance(accent);
        let text = relative_luminance(primary_foreground(accent));
        let contrast = (background.max(text) + 0.05) / (background.min(text) + 0.05);
        assert!(contrast >= 4.5, "{} contrast is {contrast}", theme.label());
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
