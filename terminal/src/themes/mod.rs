use crate::profiles::Transport;
use gpui_kit::component::{Icon, Theme, ThemeColor, ThemeMode};
use gpui_kit::{
    Animation, AnyElement, App, AssetSource, Bounds, Empty, Global, Hsla, IntoElement, Result,
    Rgba, SharedString, Styled, canvas, fill, point, px, rgb, size,
};
use std::borrow::Cow;

mod palettes;
mod tab_effects;
pub use palettes::TerminalTheme;
use tab_effects::{tab_flames, tab_lightning};

pub const NEW_TAB: &str = "icons/plus.svg";

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TabAnimation {
    #[default]
    #[serde(alias = "fire")]
    FastLine,
    #[serde(rename = "burning_fire")]
    Fire,
    Wave,
    Lightning,
    Off,
}

impl Global for TabAnimation {}

impl TabAnimation {
    pub(crate) const ALL: [Self; 5] = [
        Self::FastLine,
        Self::Wave,
        Self::Fire,
        Self::Lightning,
        Self::Off,
    ];

    pub(crate) fn motion_allowed(cx: &App) -> bool {
        !cx.reduce_motion() && cx.try_global::<Self>() != Some(&Self::Off)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::FastLine => "Fast line",
            Self::Fire => "Fire",
            Self::Wave => "Wave",
            Self::Lightning => "Lightning",
            Self::Off => "Off",
        }
    }

    pub(crate) fn animation(
        self,
        settings: crate::settings::tab_motion::TabMotionSettings,
    ) -> Animation {
        let (millis, fps) = match self {
            Self::FastLine => (1650, 24.),
            Self::Wave => (1100, 30.),
            Self::Fire => (950, 30.),
            Self::Lightning => (1500, 30.),
            Self::Off => (0, 30.),
        };
        Animation::new(settings.duration(millis))
            .repeat()
            .with_max_fps(fps)
    }

    pub(crate) fn effect(self, phase: f32, accent: Hsla, scale: f32, top: bool) -> AnyElement {
        match self {
            Self::FastLine => tab_fast_line(phase, scale, top).into_any_element(),
            Self::Wave => tab_wave(phase, accent, scale, top).into_any_element(),
            Self::Fire => tab_flames(phase, scale, top).into_any_element(),
            Self::Lightning => tab_lightning(phase, scale, top).into_any_element(),
            Self::Off => Empty.into_any_element(),
        }
    }
}

fn effect_rect_y(
    bounds: &Bounds<gpui_kit::Pixels>,
    height: gpui_kit::Pixels,
    top: bool,
) -> gpui_kit::Pixels {
    if top {
        bounds.top()
    } else {
        tab_effect_y(bounds, height)
    }
}

pub(crate) fn tab_effect_y(
    bounds: &Bounds<gpui_kit::Pixels>,
    depth: gpui_kit::Pixels,
) -> gpui_kit::Pixels {
    bounds.bottom() - depth
}

pub(crate) fn tab_wave(phase: f32, accent: Hsla, scale: f32, top: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            if let Some(probe) = cx.try_global::<crate::workspace_smoke::TabWaveProbe>() {
                probe.record(phase);
            }
            if phase >= 1. {
                return;
            }
            let width = f32::from(bounds.size.width);
            let half_crest = width * 0.23 * scale;
            let center = (width + 2. * half_crest) * phase - half_crest;
            let mut left = (center - half_crest).max(0.);
            let end = (center + half_crest).min(width);
            while left < end {
                let right = (left + 2.).min(end);
                let distance = ((left + right) * 0.5 - center) / half_crest;
                let crest = (1. - distance * distance).max(0.).powi(2);
                let height = px(11. * scale * crest);
                window.paint_quad(fill(
                    Bounds::new(
                        point(
                            bounds.left() + px(left),
                            effect_rect_y(&bounds, height, top),
                        ),
                        size(px(right - left), height),
                    ),
                    accent.opacity(0.2 + 0.55 * crest),
                ));
                left = right;
            }
        },
    )
    .size_full()
}

fn tab_fast_line(phase: f32, scale: f32, top: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            // Keep the stroke inside the tab strip's scroll clip.
            let bounds = Bounds::new(
                bounds.origin + point(px(1.), px(1.)),
                bounds.size - size(px(2.), px(2.)),
            );
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            if width < 10. || height < 10. {
                return;
            }
            let mut visible_hotspot = false;
            let clip = window.content_mask().bounds;
            let segments = (width / 3.).ceil() as usize;
            let step = width / segments as f32;
            for index in 0..segments {
                let x = index as f32 * step;
                let position = (x + step * 0.5) / width;
                let behind = (phase - position).rem_euclid(1.);
                let heat =
                    (behind / (0.035 * scale)).min(1.) * (1. - behind / (0.55 * scale)).max(0.);
                let flicker =
                    0.88 + 0.12 * (std::f32::consts::TAU * (position * 11. - phase * 3.)).sin();
                for (depth, color) in [
                    (
                        5.,
                        Rgba {
                            r: 1.,
                            g: 0.23,
                            b: 0.02,
                            a: 0.28 * heat * flicker,
                        },
                    ),
                    (
                        3.,
                        Rgba {
                            r: 1.,
                            g: 0.34,
                            b: 0.03,
                            a: 0.48 * heat * flicker,
                        },
                    ),
                    (
                        2.,
                        Rgba {
                            r: 1.,
                            g: 0.25 + 0.58 * heat,
                            b: 0.04 + 0.40 * heat,
                            a: 0.58 + 0.42 * heat * flicker,
                        },
                    ),
                ] {
                    let depth = depth * scale;
                    if color.a == 0. {
                        continue;
                    }
                    let quad = Bounds::new(
                        point(
                            bounds.left() + px(x),
                            effect_rect_y(&bounds, px(depth), top),
                        ),
                        size(px(step), px(depth)),
                    );
                    visible_hotspot |= heat > 0.5 && quad.intersects(&clip);
                    window.paint_quad(fill(quad, color));
                }
            }
            if visible_hotspot
                && let Some(probe) = cx.try_global::<crate::workspace_smoke::FastLineProbe>()
            {
                probe.record(phase, window.is_window_active() && !cx.reduce_motion());
            }
        },
    )
    .size_full()
}

gpui_kit::assets::icon_assets!(
    SftpIcons,
    [
        Clipboard,
        Download,
        EthernetPort,
        File,
        FileUp,
        Folder,
        FolderPlus,
        FolderUp,
        KeyRound,
        Link,
        MonitorCloud,
        Pencil,
        Pin,
        SquareTerminal,
        Terminal,
        Trash,
        Usb,
    ]
);

pub struct Assets;

const EMBEDDED_ASSETS: [(&str, &[u8]); 3] = [
    ("relay.png", include_bytes!("../../assets/relay.png")),
    (
        "profiles/git.svg",
        include_bytes!("../../assets/profile-git.svg"),
    ),
    (
        "profiles/powershell.svg",
        include_bytes!("../../assets/profile-powershell.svg"),
    ),
];

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = EMBEDDED_ASSETS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        if let Some(svg) = SftpIcons.load(path)? {
            return Ok(Some(svg));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut assets = gpui_kit::assets::Assets.list(path)?;
        assets.extend(SftpIcons.list(path)?);
        assets.extend(
            EMBEDDED_ASSETS
                .iter()
                .filter(|(name, _)| name.starts_with(path))
                .map(|(name, _)| SharedString::from(*name)),
        );
        Ok(assets)
    }
}

const CHROME_BAR_TINT: f32 = 0.07;
const CHROME_SURFACE_TINT: f32 = 0.10;
const CHROME_HOVER_TINT: f32 = 0.15;
const CHROME_BORDER_TINT: f32 = 0.24;
const CHROME_MUTED_TEXT_TINT: f32 = 0.20;

fn relative_luminance(color: gpui_kit::Hsla) -> f32 {
    fn linear(channel: f32) -> f32 {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    }
    let color = gpui_kit::Rgba::from(color);
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

fn primary_foreground(accent: gpui_kit::Hsla) -> gpui_kit::Hsla {
    let luminance = relative_luminance(accent) + 0.05;
    if luminance / 0.05 >= 1.05 / luminance {
        rgb(0x000000).into()
    } else {
        rgb(0xffffff).into()
    }
}

pub(crate) fn contrast_ratio(first: gpui_kit::Hsla, second: gpui_kit::Hsla) -> f32 {
    let first = relative_luminance(first);
    let second = relative_luminance(second);
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

fn readable_chrome_text(
    preferred: gpui_kit::Hsla,
    fallback: gpui_kit::Hsla,
    surfaces: &[gpui_kit::Hsla],
) -> gpui_kit::Hsla {
    let minimum = |color| {
        surfaces
            .iter()
            .map(|surface| contrast_ratio(color, *surface))
            .fold(f32::INFINITY, f32::min)
    };
    if minimum(preferred) >= 4.5 {
        return preferred;
    }
    if minimum(fallback) >= 4.5 {
        return fallback;
    }
    let black = rgb(0x000000).into();
    let white = rgb(0xffffff).into();
    if minimum(black) >= minimum(white) {
        black
    } else {
        white
    }
}

fn readable_accent(
    color: gpui_kit::Hsla,
    foreground: gpui_kit::Hsla,
    surfaces: &[gpui_kit::Hsla],
    minimum: f32,
) -> gpui_kit::Hsla {
    for step in 0..=16 {
        let candidate = color.blend(foreground.opacity(step as f32 / 16.));
        if surfaces
            .iter()
            .all(|surface| contrast_ratio(candidate, *surface) >= minimum)
        {
            return candidate;
        }
    }
    readable_chrome_text(foreground, foreground, surfaces)
}

pub fn apply_theme(choice: TerminalTheme, cx: &mut App) {
    let preset = choice.preset();
    let background = Hsla::from(rgb(preset.background));
    let foreground = Hsla::from(rgb(preset.foreground));
    let accent = Hsla::from(rgb(preset.ansi[4]));
    let bar = background.blend(foreground.opacity(CHROME_BAR_TINT));
    let surface = background.blend(foreground.opacity(CHROME_SURFACE_TINT));
    let hover = background.blend(foreground.opacity(CHROME_HOVER_TINT));
    let border = background.blend(foreground.opacity(CHROME_BORDER_TINT));
    let muted = foreground.blend(background.opacity(CHROME_MUTED_TEXT_TINT));
    let surfaces = [background, bar, surface, hover, border];
    let ring = readable_accent(accent, foreground, &surfaces, 3.);
    let link = readable_accent(accent, foreground, &surfaces, 4.5);
    let primary_text = primary_foreground(accent);
    // Tint away from the label so hover and press keep its contrast.
    let primary_tint = primary_foreground(primary_text);
    let (mode, base) = if background.l >= 0.5 {
        (ThemeMode::Light, ThemeColor::light())
    } else {
        (ThemeMode::Dark, ThemeColor::dark())
    };
    if !cx.has_global::<Theme>() || Theme::global(cx).mode != mode {
        Theme::change(mode, None, cx);
    }
    Theme::update(cx, |theme| {
        theme.radius = crate::ui::tokens::CONTROL_RADIUS;
        theme.radius_lg = crate::ui::tokens::PANEL_RADIUS;
        let colors = &mut theme.colors;
        colors.background = background;
        colors.foreground = foreground;
        colors.title_bar = bar;
        colors.title_bar_border = border;
        colors.status_bar = bar;
        colors.status_bar_border = border;
        colors.border = border;
        colors.input = border;
        colors.caret = link;
        colors.selection = background.blend(ring.opacity(0.22));
        colors.muted = surface;
        colors.muted_foreground =
            readable_chrome_text(muted, foreground, &[background, surface, bar]);
        colors.accent = hover;
        colors.accent_foreground = foreground;
        colors.popover = surface;
        colors.popover_foreground = foreground;
        colors.sidebar = surface;
        colors.sidebar_border = border;
        colors.sidebar_foreground = foreground;
        colors.secondary = surface;
        colors.secondary_hover = hover;
        colors.secondary_active = border;
        colors.secondary_foreground =
            readable_chrome_text(foreground, foreground, &[surface, hover, border]);
        colors.button = colors.secondary;
        colors.button_hover = colors.secondary_hover;
        colors.button_active = colors.secondary_active;
        colors.button_foreground = colors.secondary_foreground;
        colors.button_secondary = colors.secondary;
        colors.button_secondary_hover = colors.secondary_hover;
        colors.button_secondary_active = colors.secondary_active;
        colors.button_secondary_foreground = colors.secondary_foreground;
        colors.primary = accent;
        colors.primary_hover = accent.blend(primary_tint.opacity(0.12));
        colors.primary_active = accent.blend(primary_tint.opacity(0.22));
        colors.primary_foreground = primary_text;
        colors.button_primary = colors.primary;
        colors.button_primary_hover = colors.primary_hover;
        colors.button_primary_active = colors.primary_active;
        colors.button_primary_foreground = primary_text;
        colors.link = link;
        colors.link_hover = link.blend(foreground.opacity(0.18));
        colors.link_active = link.blend(foreground.opacity(0.32));
        colors.ring = ring;
        colors.tab = bar;
        colors.tab_bar = bar;
        colors.tab_bar_segmented = bar;
        colors.tab_active = background;
        colors.tab_active_foreground =
            readable_chrome_text(foreground, foreground, &[background, border]);
        colors.tab_foreground = readable_chrome_text(muted, foreground, &[bar, hover, border]);
        colors.danger = readable_accent(base.danger, foreground, &surfaces, 4.5);
        colors.warning = readable_accent(base.warning, foreground, &surfaces, 4.5);
        colors.success = readable_accent(base.success, foreground, &surfaces, 4.5);
        colors.danger_foreground = primary_foreground(colors.danger);
    });
    cx.set_global(choice);
}

fn ssh_icon_path(ec2: bool) -> &'static str {
    if ec2 {
        "icons/monitor-cloud.svg"
    } else {
        "icons/key-round.svg"
    }
}

pub fn ssh_icon(ec2: bool) -> Icon {
    Icon::default().path(ssh_icon_path(ec2))
}

pub fn profile_icon(transport: &Transport) -> Icon {
    let path = match transport {
        Transport::Local { command, .. } => {
            let program = command
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(command)
                .to_ascii_lowercase();
            match program.trim_end_matches(".exe") {
                "cmd" => "icons/square-terminal.svg",
                "powershell" | "pwsh" => "profiles/powershell.svg",
                "bash" => "profiles/git.svg",
                _ => "icons/terminal.svg",
            }
        }
        Transport::Serial { .. } => "icons/usb.svg",
        Transport::Ssh(ssh) => {
            ssh_icon_path(ssh.ec2_key_pair || ssh.ec2_instance_connect.is_some())
        }
        Transport::Telnet { .. } => "icons/ethernet-port.svg",
    };
    Icon::default().path(path)
}

#[cfg(test)]
#[path = "../../../tests/unit/appearance.rs"]
mod tests;
