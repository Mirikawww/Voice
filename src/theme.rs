use gpui::WindowAppearance;

#[derive(Clone, Copy)]
pub struct Palette {
    pub surface: u32,
    pub menu: u32,
    pub text: u32,
    pub muted: u32,
    pub border: u32,
    pub control: u32,
    pub hover: u32,
    pub focus: u32,
    pub selected: u32,
    pub selected_text: u32,
    pub selected_hover: u32,
}

impl Palette {
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self {
                surface: 0x202020,
                menu: 0x2a2a2a,
                text: 0xf4f4f4,
                muted: 0xb8b8b8,
                border: 0x434343,
                control: 0x383838,
                hover: 0x454545,
                focus: 0x595959,
                selected: 0xe2e2e2,
                selected_text: 0x202020,
                selected_hover: 0xc6c6c6,
            },
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self {
                surface: 0xffffff,
                menu: 0xffffff,
                text: 0x252525,
                muted: 0x606060,
                border: 0xe6e6e6,
                control: 0xe6e6e6,
                hover: 0xd6d6d6,
                focus: 0xc8c8c8,
                selected: 0x383838,
                selected_text: 0xffffff,
                selected_hover: 0x505050,
            },
        }
    }
}
