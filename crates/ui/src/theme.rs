use gpui::{rgb, rgba, transparent_black, Hsla, Rgba};

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub foreground: Hsla,
    pub background: Hsla,
    pub black: Hsla,
    pub bright_white: Hsla,
    pub bright_red: Hsla,
    pub bright_green: Hsla,
    pub bright_yellow: Hsla,
    pub bright_blue: Hsla,
    pub cyan: Hsla,
    pub sidebar_bg: Hsla,
    pub main_bg: Hsla,
    pub surface: Hsla,
    pub surface_raised: Hsla,
    pub modal_bg: Hsla,
    pub border: Hsla,
    pub muted: Hsla,
    pub muted_strong: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub accent: Hsla,
}

impl Theme {
    pub fn groknight() -> Self {
        let foreground = hex(0xe1e1e1);
        let bright_black = hex(0x787878);
        let blue = hex(0x7aa2f7);

        Self {
            foreground,
            background: hex(0x141414),
            black: hex(0x0a0a0a),
            bright_white: hex(0xf3f3f3),
            bright_red: hex(0xff8fa3),
            bright_green: hex(0xb9f27c),
            bright_yellow: hex(0xffc777),
            bright_blue: hex(0x89b4fa),
            cyan: hex(0x7dcfff),
            sidebar_bg: rgba(0x101010c8).into(),
            main_bg: rgba(0x14141452).into(),
            surface: rgba(0x1a1a1abd).into(),
            surface_raised: rgba(0x222222d9).into(),
            modal_bg: hex(0x202022),
            border: rgba(0x2a2a2aaa).into(),
            muted: bright_black,
            muted_strong: hex(0xa6a6a6),
            hover: rgba(0x1f1f1fb8).into(),
            selected: rgba(0x2b2b2bcc).into(),
            accent: blue,
        }
    }

    /// The light counterpart of [`Theme::groknight`]. `bright_white` is the strongest text colour
    /// and `black` its opposite, whichever theme is on.
    pub fn daylight() -> Self {
        Self {
            foreground: hex(0x26272b),
            background: hex(0xf4f4f5),
            black: hex(0xffffff),
            bright_white: hex(0x0d0e11),
            bright_red: hex(0xb3243f),
            bright_green: hex(0x3f6f12),
            bright_yellow: hex(0x8a5300),
            bright_blue: hex(0x1f55c4),
            cyan: hex(0x0b6e86),
            sidebar_bg: rgba(0xe9e9ece6).into(),
            main_bg: rgba(0xf6f6f7e6).into(),
            surface: rgba(0xffffffd9).into(),
            surface_raised: rgba(0xfffffff2).into(),
            modal_bg: hex(0xffffff),
            border: rgba(0xd4d4d9ff).into(),
            muted: hex(0x6b6c73),
            muted_strong: hex(0x4a4b52),
            hover: rgba(0xe4e4e8cc).into(),
            selected: rgba(0xdbe2f3ee).into(),
            accent: hex(0x1f55c4),
        }
    }

    pub fn window_fill(self) -> Hsla {
        transparent_black()
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::groknight()
    }
}

fn hex(value: u32) -> Hsla {
    let Rgba { r, g, b, a } = rgb(value);
    Rgba { r, g, b, a }.into()
}
