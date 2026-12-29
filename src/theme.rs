use iced::widget::{button, container, pick_list, progress_bar, rule, scrollable, svg, text_editor, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub sidebar_bg: Color,
    pub editor_bg: Color,
    pub surface_bg: Color,
    pub surface_hover: Color,
    pub dock_bg: Color,
    pub border: Color,
    pub selected_bg: Color,
    pub selected_border: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub mic_idle_bg: Color,
    pub mic_idle_hover: Color,
    pub mic_idle_fg: Color,
    pub mic_rec_bg: Color,
    pub mic_rec_hover: Color,
    pub mic_rec_fg: Color,
    pub danger: Color,
    pub success: Color,
    pub selection: Color,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            sidebar_bg: Color::from_rgb8(0xF4, 0xF1, 0xEA),
            editor_bg: Color::from_rgb8(0xFD, 0xFC, 0xFA),
            surface_bg: Color::from_rgb8(0xEB, 0xE6, 0xDC),
            surface_hover: Color::from_rgb8(0xE8, 0xE2, 0xD6),
            dock_bg: Color::from_rgb8(0xFF, 0xFF, 0xFF),
            border: Color::from_rgb8(0xE4, 0xDF, 0xD5),
            selected_bg: Color::from_rgb8(0xF8, 0xE9, 0xC4),
            selected_border: Color::from_rgb8(0xE6, 0xCB, 0x8A),
            text_primary: Color::from_rgb8(0x1E, 0x1C, 0x19),
            text_secondary: Color::from_rgb8(0x69, 0x63, 0x5A),
            text_muted: Color::from_rgb8(0x9A, 0x92, 0x86),
            accent: Color::from_rgb8(0xC8, 0x87, 0x18),
            accent_soft: Color::from_rgba8(0xC8, 0x87, 0x18, 0.14),
            mic_idle_bg: Color::from_rgb8(0x22, 0x20, 0x1D),
            mic_idle_hover: Color::from_rgb8(0x36, 0x33, 0x2E),
            mic_idle_fg: Color::from_rgb8(0xFF, 0xFF, 0xFF),
            mic_rec_bg: Color::from_rgb8(0xDC, 0x38, 0x3B),
            mic_rec_hover: Color::from_rgb8(0xC2, 0x2B, 0x2E),
            mic_rec_fg: Color::from_rgb8(0xFF, 0xFF, 0xFF),
            danger: Color::from_rgb8(0xC9, 0x34, 0x37),
            success: Color::from_rgb8(0x2C, 0x8A, 0x4E),
            selection: Color::from_rgba8(0xE6, 0xB8, 0x4D, 0.35),
        }
    }

    pub fn dark() -> Self {
        Self {
            sidebar_bg: Color::from_rgb8(0x18, 0x18, 0x1B),
            editor_bg: Color::from_rgb8(0x1F, 0x1F, 0x23),
            surface_bg: Color::from_rgb8(0x27, 0x27, 0x2D),
            surface_hover: Color::from_rgb8(0x2F, 0x2F, 0x36),
            dock_bg: Color::from_rgb8(0x28, 0x28, 0x2E),
            border: Color::from_rgb8(0x2F, 0x2F, 0x37),
            selected_bg: Color::from_rgb8(0x3B, 0x31, 0x1B),
            selected_border: Color::from_rgb8(0x5E, 0x4B, 0x22),
            text_primary: Color::from_rgb8(0xF3, 0xF1, 0xEC),
            text_secondary: Color::from_rgb8(0xA3, 0x9F, 0x98),
            text_muted: Color::from_rgb8(0x70, 0x6D, 0x68),
            accent: Color::from_rgb8(0xE6, 0xA9, 0x3B),
            accent_soft: Color::from_rgba8(0xE6, 0xA9, 0x3B, 0.16),
            mic_idle_bg: Color::from_rgb8(0xE6, 0xA9, 0x3B),
            mic_idle_hover: Color::from_rgb8(0xF0, 0xB7, 0x4F),
            mic_idle_fg: Color::from_rgb8(0x1A, 0x18, 0x14),
            mic_rec_bg: Color::from_rgb8(0xE5, 0x48, 0x4D),
            mic_rec_hover: Color::from_rgb8(0xCC, 0x38, 0x3D),
            mic_rec_fg: Color::from_rgb8(0xFF, 0xFF, 0xFF),
            danger: Color::from_rgb8(0xE5, 0x53, 0x53),
            success: Color::from_rgb8(0x46, 0xB4, 0x6E),
            selection: Color::from_rgba8(0xE6, 0xA9, 0x3B, 0.30),
        }
    }

    pub fn for_mode(dark: bool) -> Self {
        if dark {
            Self::dark()
        } else {
            Self::light()
        }
    }
}

pub fn sidebar_style(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.sidebar_bg)),
        border: Border {
            color: p.border,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn editor_bg_style(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.editor_bg)),
        ..Default::default()
    }
}

pub fn dock_style(p: Palette, recording: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.dock_bg)),
        border: Border {
            color: if recording { p.mic_rec_bg } else { p.border },
            width: if recording { 1.5 } else { 1.0 },
            radius: 28.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.10),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 18.0,
        },
        ..Default::default()
    }
}

pub fn live_preview_style(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.surface_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

pub fn model_badge_style(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.surface_bg)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn error_banner_style(p: Palette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(Color::from_rgba(
            p.danger.r, p.danger.g, p.danger.b, 0.12,
        ))),
        border: Border {
            color: Color::from_rgba(p.danger.r, p.danger.g, p.danger.b, 0.35),
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn divider_style(p: Palette) -> impl Fn(&Theme) -> rule::Style {
    move |_| rule::Style {
        color: p.border,
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

pub fn note_card_button(p: Palette, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = if selected {
            p.selected_bg
        } else {
            match status {
                button::Status::Hovered => p.surface_hover,
                button::Status::Pressed => p.surface_bg,
                _ => Color::TRANSPARENT,
            }
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.text_primary,
            border: Border {
                color: if selected {
                    p.selected_border
                } else {
                    Color::TRANSPARENT
                },
                width: if selected { 1.0 } else { 0.0 },
                radius: 10.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn icon_button_style(p: Palette, danger: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = match status {
            button::Status::Hovered => {
                if danger {
                    Color::from_rgba(p.danger.r, p.danger.g, p.danger.b, 0.14)
                } else {
                    p.surface_hover
                }
            }
            button::Status::Pressed => p.surface_bg,
            _ => Color::TRANSPARENT,
        };
        let fg = if danger && matches!(status, button::Status::Hovered | button::Status::Pressed) {
            p.danger
        } else {
            p.text_secondary
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn primary_accent_button(p: Palette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = match status {
            button::Status::Hovered => Color::from_rgba(p.accent.r, p.accent.g, p.accent.b, 0.22),
            button::Status::Pressed => Color::from_rgba(p.accent.r, p.accent.g, p.accent.b, 0.30),
            _ => p.accent_soft,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.accent,
            border: Border {
                color: Color::from_rgba(p.accent.r, p.accent.g, p.accent.b, 0.25),
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn mic_button_style(p: Palette, recording: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let (base_bg, hover_bg, fg) = if recording {
            (p.mic_rec_bg, p.mic_rec_hover, p.mic_rec_fg)
        } else {
            (p.mic_idle_bg, p.mic_idle_hover, p.mic_idle_fg)
        };

        let bg = match status {
            button::Status::Hovered => hover_bg,
            button::Status::Pressed => hover_bg,
            button::Status::Disabled => p.surface_bg,
            _ => base_bg,
        };

        let text_color = match status {
            button::Status::Disabled => p.text_muted,
            _ => fg,
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 22.0.into(),
            },
            shadow: Shadow {
                color: if recording {
                    Color::from_rgba(p.mic_rec_bg.r, p.mic_rec_bg.g, p.mic_rec_bg.b, 0.35)
                } else {
                    Color::from_rgba8(0, 0, 0, 0.12)
                },
                offset: Vector::new(0.0, 3.0),
                blur_radius: 10.0,
            },
            snap: true,
        }
    }
}

pub fn search_input_style(p: Palette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let border_color = match status {
            text_input::Status::Focused { .. } => p.accent,
            _ => p.border,
        };
        text_input::Style {
            background: Background::Color(p.surface_bg),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 9.0.into(),
            },
            icon: p.text_muted,
            placeholder: p.text_muted,
            value: p.text_primary,
            selection: p.selection,
        }
    }
}

pub fn title_input_style(p: Palette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, _| text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        icon: p.text_muted,
        placeholder: p.text_muted,
        value: p.text_primary,
        selection: p.selection,
    }
}

pub fn body_editor_style(p: Palette) -> impl Fn(&Theme, text_editor::Status) -> text_editor::Style {
    move |_, _| text_editor::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        placeholder: p.text_muted,
        value: p.text_primary,
        selection: p.selection,
    }
}

pub fn language_picker_style(p: Palette) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
    move |_, status| {
        let bg = match status {
            pick_list::Status::Hovered | pick_list::Status::Opened { .. } => p.surface_hover,
            _ => p.surface_bg,
        };
        pick_list::Style {
            text_color: p.text_primary,
            placeholder_color: p.text_muted,
            handle_color: p.text_secondary,
            background: Background::Color(bg),
            border: Border {
                color: p.border,
                width: 1.0,
                radius: 8.0.into(),
            },
        }
    }
}

pub fn progress_style(p: Palette) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_| progress_bar::Style {
        background: Background::Color(p.border),
        bar: Background::Color(p.accent),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 4.0.into(),
        },
    }
}

pub fn svg_tint(color: Color) -> impl Fn(&Theme, svg::Status) -> svg::Style {
    move |_, _| svg::Style { color: Some(color) }
}

pub fn subtle_scrollable_style(p: Palette) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style {
    move |theme, status| {
        let mut style = scrollable::default(theme, status);
        style.vertical_rail.background = None;
        style.vertical_rail.scroller.background = Background::Color(p.border);
        style.vertical_rail.scroller.border = Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 4.0.into(),
        };
        style
    }
}
