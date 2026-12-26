//! Colors, light and dark palettes and the themes.

/// Zero is the terminal's own color, 1 to 256 is its palette and RGB has bit 24 set.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Color(pub u32);

const RGB: u32 = 0x0100_0000;

impl Color {
    pub const NONE: Color = Color(0);

    pub const fn rgb(value: u32) -> Self {
        Color(RGB | value)
    }

    pub const fn palette(index: u8) -> Self {
        Color(index as u32 + 1)
    }

    pub const fn is_none(self) -> bool {
        self.0 == 0
    }

    pub const fn is_rgb(self) -> bool {
        self.0 >= RGB
    }

    pub const fn channels(self) -> [i32; 3] {
        [(self.0 >> 16 & 255) as i32, (self.0 >> 8 & 255) as i32, (self.0 & 255) as i32]
    }

    pub fn mix(self, to: Color, amount: f64) -> Color {
        let (a, b) = (self.channels(), to.channels());
        let at = |i: usize| (a[i] as f64 + (b[i] - a[i]) as f64 * amount + 0.5).floor() as u32;
        Color::rgb(at(0) << 16 | at(1) << 8 | at(2))
    }

    /// The same hue with light and dark swapped.
    pub fn mirrored(self) -> Color {
        let c = self.channels();
        let shift = 255 - c.iter().max().unwrap() - c.iter().min().unwrap();
        let [r, g, b] = c.map(|value| (value + shift).clamp(0, 255) as u32);
        Color::rgb(r << 16 | g << 8 | b)
    }

    /// The same hue, readable on a light or a dark background.
    pub fn readable(self, on_light: bool) -> Color {
        let c = self.channels();
        let is_bright = c.iter().max().unwrap() + c.iter().min().unwrap() > 255;
        if is_bright == on_light { self.mirrored() } else { self }
    }

    pub fn near(self, other: Color) -> bool {
        self.is_rgb() && self.channels().iter().zip(other.channels()).all(|(a, b)| (a - b).abs() <= 2)
    }

    pub fn is_light(self) -> bool {
        let [r, g, b] = self.channels();
        0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64 > 128.0
    }

    /// Grays are surfaces. A strong color behind a row means that row is the selected one.
    pub fn is_vivid(self) -> bool {
        let c = self.channels();
        self.is_rgb() && c.iter().max().unwrap() - c.iter().min().unwrap() > 60
    }
}

const fn c(value: u32) -> Color {
    Color::rgb(value)
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub soft: Color,
    pub rule: Color,
    pub faint: Color,
    pub menu: Color,
    pub code: Color,
    pub good: Color,
    pub bad: Color,
    pub shell: Color,
    pub plan: Color,
    pub amber: Color,
    pub added: Color,
    pub removed: Color,
    pub plus: Color,
    pub minus: Color,
    pub eyes: Color,
    pub speech: Color,
    /// The moon and its lit side.
    pub body: Color,
    pub lit: Color,
    pub aurora: [Color; 6],
}

impl Palette {
    pub fn amber_or_code(&self) -> Color {
        if self.amber.is_none() { Color::rgb(0xe5c07b) } else { self.amber }
    }
}

const DARK: Palette = Palette {
    soft: c(0xa8a8a8),
    rule: c(0x5c6068),
    faint: c(0x505050),
    menu: c(0xb1b9f9),
    code: c(0xb1b9f9),
    good: c(0x4eba65),
    bad: c(0xff6b80),
    shell: c(0xfd5db1),
    plan: c(0x48968c),
    amber: Color::NONE,
    added: c(0x022800),
    removed: c(0x3d0100),
    plus: c(0x78e178),
    minus: c(0xe17373),
    eyes: c(0x0e1626),
    speech: c(0x8a8f98),
    body: c(0x5a9eff),
    lit: c(0xb9d6ff),
    aurora: [c(0x5a9eff), c(0x7fb2ff), c(0xb1b9f9), c(0xdcd6ff), c(0xb1b9f9), c(0x7fb2ff)],
};

const LIGHT: Palette = Palette {
    soft: c(0x666666),
    rule: c(0xc4c6ca),
    faint: c(0xc4c4c4),
    menu: c(0x5769f7),
    code: c(0x5769f7),
    good: c(0x2c7a39),
    bad: c(0xab2b3f),
    shell: c(0xd6006c),
    plan: c(0x006666),
    amber: c(0x966c1e),
    added: Color::NONE,
    removed: Color::NONE,
    plus: c(0x2c7a39),
    minus: c(0xab2b3f),
    eyes: c(0x0e1626),
    speech: c(0x8a8f98),
    body: c(0x5a9eff),
    lit: c(0xa9ccff),
    aurora: [c(0x1c64c8), c(0x3f63d6), c(0x6a5be0), c(0x9a6be8), c(0x6a5be0), c(0x3f63d6)],
};

/// What a theme changes: the accent, the moon and the light that moves. Everything that carries meaning,
/// such as green for done and red for failed, stays the same in all of them.
struct Accent {
    menu: Color,
    body: Color,
    lit: Color,
    aurora: [Color; 3],
}

pub struct Named {
    pub name: &'static str,
    pub about: &'static str,
    accents: Option<[Accent; 2]>,
}

const fn accent(menu: u32, body: u32, lit: u32, aurora: [u32; 3]) -> Accent {
    Accent { menu: c(menu), body: c(body), lit: c(lit), aurora: [c(aurora[0]), c(aurora[1]), c(aurora[2])] }
}

/// Dark first, then light.
pub const THEMES: [Named; 5] = [
    Named { name: "moonlight", about: "blue into violet", accents: None },
    Named {
        name: "ember",
        about: "coral into gold",
        accents: Some([accent(0xffb38a, 0xf0825a, 0xffd2b8, [0xf0825a, 0xffb060, 0xffe0a3]), accent(0xb5471f, 0xf0825a, 0xffc3a3, [0xb5471f, 0xc9711a, 0xa8801a])]),
    },
    Named {
        name: "moss",
        about: "green into teal",
        accents: Some([accent(0x9ee0b0, 0x4fb98a, 0xb8f0cf, [0x4fb98a, 0x6fd3c0, 0xc8f5d0]), accent(0x1f7a4d, 0x4fb98a, 0xa8e6c4, [0x1f7a4d, 0x177a78, 0x4a8a2a])]),
    },
    Named {
        name: "rose",
        about: "pink into plum",
        accents: Some([accent(0xf5b0d0, 0xe06a9f, 0xffcfe2, [0xe06a9f, 0xc78bf0, 0xffd6ea]), accent(0xb02a6b, 0xe06a9f, 0xffb8d6, [0xb02a6b, 0x8a3fc0, 0xc9508a])]),
    },
    Named {
        name: "mono",
        about: "quiet grays",
        accents: Some([accent(0xe4e4e4, 0xb8bcc4, 0xf2f4f8, [0x9a9ea6, 0xc8ccd4, 0xffffff]), accent(0x222222, 0x9a9ea6, 0xd4d8de, [0x222222, 0x5a5e66, 0x8a8e96])]),
    },
];

#[derive(Clone)]
pub struct Theme {
    accents: Option<&'static [Accent; 2]>,
    pub palette: Palette,
    pub background: Option<Color>,
    pub foreground: Option<Color>,
    pub light: bool,
    /// The background Codex started with. It keeps drawing for that one when the terminal changes later.
    native: Option<Color>,
    /// The bar behind a message you sent.
    pub message: Option<Color>,
}

impl Theme {
    pub fn named(name: &str) -> Self {
        let accents = THEMES.iter().find(|theme| theme.name == name).and_then(|theme| theme.accents.as_ref());
        let mut theme = Theme { accents, palette: DARK, background: None, foreground: None, light: false, native: None, message: None };
        theme.set(None, None);
        theme
    }

    /// The colors of the moon and its light, for showing a theme in a list.
    pub fn sample(&self) -> [Color; 4] {
        [self.palette.lit, self.palette.body, self.palette.aurora[2], self.palette.aurora[3]]
    }

    /// Codex asks the terminal for its colors at startup. The same answer sets ours.
    pub fn start(&mut self, background: Option<Color>, foreground: Option<Color>) {
        self.native = background;
        self.set(background, foreground);
    }

    /// True after the terminal has changed between light and dark.
    pub fn is_turned(&self) -> bool {
        self.native.is_some_and(|native| native.is_light() != self.light)
    }

    pub fn set(&mut self, background: Option<Color>, foreground: Option<Color>) {
        self.background = background;
        self.light = background.is_some_and(Color::is_light);
        let ink = c(if self.light { 0x141414 } else { 0xffffff });
        self.foreground = foreground.or(background.map(|_| ink));
        self.palette = if self.light { LIGHT } else { DARK };
        if let Some(accents) = self.accents {
            let Accent { menu, body, lit, aurora: [a, b, c] } = accents[self.light as usize];
            self.palette = Palette { menu, code: menu, body, lit, aurora: [a, b, c, c, b, a], ..self.palette };
        }
        self.message = background.map(|color| color.mix(self.edge(), 0.065));
        // Changed lines get a tint of the background itself, so they sit well on any of them.
        if let Some(back) = background.filter(|_| !self.light) {
            self.palette.added = back.mix(self.palette.plus, 0.12);
            self.palette.removed = back.mix(self.palette.minus, 0.15);
        }
        if self.light && self.is_turned() {
            (self.palette.added, self.palette.removed) = (c(0xdafbe1), c(0xffebe9));
        }
    }

    /// Another theme for the same terminal.
    pub fn restyle(&mut self, name: &str) {
        self.accents = THEMES.iter().find(|theme| theme.name == name).and_then(|theme| theme.accents.as_ref());
        self.set(self.background, self.foreground);
    }

    fn edge(&self) -> Color {
        c(if self.light { 0x000000 } else { 0xffffff })
    }

    /// Codex tints sent messages by a fixed share of the background, see `history_prompt_style` in its style.rs.
    pub fn is_sent(&self, color: Color) -> bool {
        let edge = |light: bool| c(if light { 0x000000 } else { 0xffffff });
        self.native.is_some_and(|back| color.near(back.mix(edge(back.is_light()), if back.is_light() { 0.02 } else { 0.16 })))
    }

    /// A smooth loop through the aurora colors. One turn is 1.
    pub fn glow(&self, turn: f64) -> Color {
        let colors = &self.palette.aurora;
        let at = (turn - turn.floor()) * colors.len() as f64;
        let i = (at as usize).min(colors.len() - 1);
        colors[i].mix(colors[(i + 1) % colors.len()], at - i as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_readable_when_the_background_turns() {
        let [blue, navy] = [0x5f9fff, 0x0a3069].map(Color::rgb);
        assert_eq!((blue.readable(false), navy.readable(true)), (blue, navy));
        assert!(!blue.readable(true).is_light() && navy.readable(false).is_light());
    }
}
