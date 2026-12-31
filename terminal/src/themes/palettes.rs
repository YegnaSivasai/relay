use crate::terminal_core::Palette;
use gpui_kit::Global;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalTheme {
    #[default]
    DraculaDefault,
    GitHubDark,
    GruvboxLight,
    MiasmaDefault,
    TomorrowDefault,
    MidnightInk,
    Evergreen,
    GraphiteHighContrast,
    PaperWhite,
}

impl Global for TerminalTheme {}

pub(crate) struct ThemePreset {
    pub(crate) label: &'static str,
    pub(crate) background: u32,
    pub(crate) foreground: u32,
    pub(crate) cursor: u32,
    pub(crate) selection: u32,
    pub(crate) ansi: [u32; 16],
}

impl TerminalTheme {
    pub const ALL: [Self; 9] = [
        Self::DraculaDefault,
        Self::GitHubDark,
        Self::MidnightInk,
        Self::MiasmaDefault,
        Self::Evergreen,
        Self::GraphiteHighContrast,
        Self::GruvboxLight,
        Self::TomorrowDefault,
        Self::PaperWhite,
    ];

    pub fn label(self) -> &'static str {
        self.preset().label
    }

    pub fn palette(self) -> Palette {
        let preset = self.preset();
        Palette {
            foreground: Some(preset.foreground),
            background: Some(preset.background),
            cursor: Some(preset.cursor),
            selection: Some(preset.selection),
            ansi: preset.ansi.map(Some),
        }
    }

    pub(crate) const fn preset(self) -> &'static ThemePreset {
        match self {
            Self::DraculaDefault => &ThemePreset {
                label: "Dracula Default",
                background: 0x282a36,
                foreground: 0xf8f8f2,
                cursor: 0xff79c6,
                selection: 0x44475a,
                ansi: [
                    0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
                    0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
                ],
            },
            Self::GitHubDark => &ThemePreset {
                label: "GitHub Dark",
                background: 0x010409,
                foreground: 0xe6edf3,
                cursor: 0xf78166,
                selection: 0x264f78,
                ansi: [
                    0x484f58, 0xff7b72, 0x3fb950, 0xd29922, 0x58a6ff, 0xbc8cff, 0x39c5cf, 0xb1bac4,
                    0x6e7681, 0xffa198, 0x56d364, 0xe3b341, 0x79c0ff, 0xd2a8ff, 0x56d4dd, 0xffffff,
                ],
            },
            Self::GruvboxLight => &ThemePreset {
                label: "Gruvbox Light",
                background: 0xfbf1c7,
                foreground: 0x3c3836,
                cursor: 0xd65d0e,
                selection: 0x3c3836,
                ansi: [
                    0xfbf1c7, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0x7c6f64,
                    0x928374, 0x9d0006, 0x79740e, 0xb57614, 0x076678, 0x8f3f71, 0x427b58, 0x3c3836,
                ],
            },
            Self::MiasmaDefault => &ThemePreset {
                label: "Miasma Default",
                background: 0x222222,
                foreground: 0xc2c2b0,
                cursor: 0xb36d43,
                selection: 0xe5c47b,
                ansi: [
                    0x000000, 0x685742, 0x5f875f, 0xb36d43, 0x78824b, 0xbb7744, 0xc9a554, 0xd7c483,
                    0x666666, 0x685742, 0x5f875f, 0xb36d43, 0x78824b, 0xbb7744, 0xc9a554, 0xd7c483,
                ],
            },
            Self::TomorrowDefault => &ThemePreset {
                label: "Tomorrow Default",
                background: 0xffffff,
                foreground: 0x4d4d4c,
                cursor: 0xeab700,
                selection: 0xd6d6d6,
                ansi: [
                    0x000000, 0xc82829, 0x718c00, 0xeab700, 0x4271ae, 0x8959a8, 0x3e999f, 0xffffff,
                    0x000000, 0xc82829, 0x718c00, 0xeab700, 0x4271ae, 0x8959a8, 0x3e999f, 0xffffff,
                ],
            },
            Self::MidnightInk => &ThemePreset {
                label: "Midnight Ink",
                background: 0x101a2b,
                foreground: 0xd8e4f7,
                cursor: 0x8ce6f5,
                selection: 0x354d78,
                ansi: [
                    0x1c2a40, 0xf38391, 0x82d2ab, 0xe7bb78, 0x81b3ff, 0xc7a0ec, 0x77cfdc, 0xcad7ec,
                    0x7388a8, 0xffa1ad, 0xa3eac5, 0xffd391, 0xa7c9ff, 0xe0baf8, 0xa2eaf3, 0xf4f8ff,
                ],
            },
            Self::Evergreen => &ThemePreset {
                label: "Evergreen",
                background: 0x14241e,
                foreground: 0xdce9df,
                cursor: 0xa9e5bb,
                selection: 0x355848,
                ansi: [
                    0x24372d, 0xee9387, 0x8ed9a4, 0xdfc67e, 0x85c5c2, 0xd5a6d0, 0x8fd5b1, 0xc7dacf,
                    0x788f81, 0xffaea2, 0xb0edbd, 0xf5dc97, 0xa8ded9, 0xebc0e5, 0xb9ead1, 0xf2faf3,
                ],
            },
            Self::GraphiteHighContrast => &ThemePreset {
                label: "Graphite High Contrast",
                background: 0x101114,
                foreground: 0xf7f8fa,
                cursor: 0xffea83,
                selection: 0x8cc8ff,
                ansi: [
                    0x7d8594, 0xff8b91, 0x91e6a4, 0xffde78, 0x8cc8ff, 0xf1aaff, 0x85e4ed, 0xe2e6ee,
                    0xa7afbf, 0xffb5b9, 0xb7f5c5, 0xffea9b, 0xb6dbff, 0xf8ccff, 0xb4f1f5, 0xffffff,
                ],
            },
            Self::PaperWhite => &ThemePreset {
                label: "Paper White",
                background: 0xf4f6fa,
                foreground: 0x263143,
                cursor: 0x315ba6,
                selection: 0xbcd2f1,
                ansi: [
                    0x242e3b, 0xa43247, 0x276546, 0x805615, 0x315ba6, 0x754284, 0x276574, 0x4d5c70,
                    0x4b596c, 0x8d2137, 0x1e5938, 0x6c470d, 0x244d91, 0x633373, 0x1b5265, 0x263143,
                ],
            },
        }
    }
}
