//! Colors and type sizes. The window follows the system appearance.
//!
//! One text color with two quieter steps, one surface per region, and one
//! signal color that marks the write head and the playhead and nothing else.

use gpui::{rgb, rgba, Rgba, WindowAppearance};

#[derive(Clone, Copy)]
pub struct Theme {
    /// The song column. Opaque.
    pub content: Rgba,
    /// The library sidebar. Translucent over the window's blurred backdrop.
    pub sidebar: Rgba,
    pub ink: Rgba,
    pub secondary: Rgba,
    pub tertiary: Rgba,
    pub separator: Rgba,
    /// Fill behind a text field at rest.
    pub field: Rgba,
    /// Fill behind a hovered row or button.
    pub hover: Rgba,
    /// A selected sidebar row.
    pub selected: Rgba,
    /// Text selection inside a field.
    pub selection: Rgba,
    /// Focus ring on a field.
    pub focus: Rgba,
    /// The write head and the playhead.
    pub signal: Rgba,
    /// The primary verb's fill and its text.
    pub verb: Rgba,
    pub verb_text: Rgba,
}

impl Theme {
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }

    pub fn dark() -> Self {
        Self {
            content: rgb(0x0e0e0f),
            sidebar: rgba(0x1c1c1eb8),
            ink: rgb(0xf2f1ee),
            secondary: rgba(0xebebf599),
            tertiary: rgba(0xebebf55c),
            separator: rgba(0xffffff17),
            field: rgba(0xffffff0d),
            hover: rgba(0xffffff12),
            selected: rgba(0xffffff1f),
            selection: rgba(0xe7ff4a40),
            focus: rgba(0xffffff40),
            signal: rgb(0xe7ff4a),
            verb: rgb(0xf2f1ee),
            verb_text: rgb(0x0e0e0f),
        }
    }

    pub fn light() -> Self {
        Self {
            content: rgb(0xfbfbfa),
            sidebar: rgba(0xececeec4),
            ink: rgb(0x1d1d1f),
            secondary: rgba(0x3c3c4399),
            tertiary: rgba(0x3c3c435c),
            separator: rgba(0x0000001a),
            field: rgba(0x0000000a),
            hover: rgba(0x0000000d),
            selected: rgba(0x00000017),
            selection: rgba(0x8aa10040),
            focus: rgba(0x00000033),
            // The same lime would vanish on white. This is its darker sibling.
            signal: rgb(0x6f8500),
            verb: rgb(0x1d1d1f),
            verb_text: rgb(0xfbfbfa),
        }
    }
}

/// macOS sizes, in points.
pub mod size {
    /// The caption: the largest text in the window.
    pub const CAPTION: f32 = 24.0;
    pub const TITLE: f32 = 15.0;
    pub const BODY: f32 = 13.0;
    pub const SMALL: f32 = 11.0;
    pub const SIDEBAR_W: f32 = 248.0;
    /// The song column stops growing here. Extra width is margin.
    pub const COLUMN_MAX: f32 = 680.0;
    /// Height of the unified titlebar and toolbar strip.
    pub const TITLEBAR_H: f32 = 52.0;
    pub const CONTROL_H: f32 = 28.0;
    pub const RADIUS: f32 = 8.0;
}

pub const MONO: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "monospace"
};
