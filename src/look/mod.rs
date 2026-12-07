//! How taskmanager looks: rustyfiles' palette, its light/dark/black choice, accent, window material and theme folder.

pub mod accent;
pub mod kit;
pub mod palette;
pub mod resolve;
pub mod rf_settings;
pub mod theme_folder;
pub mod watch;

use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{App, Window, WindowAppearance};

pub use resolve::{Look, Sources, resolve};

pub fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Puts a look on the window and on gpui-kit's components.
pub fn apply(look: &Look, window: &mut Window, cx: &mut App) {
    let mode = if look.palette.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    // switching the mode loads gpui-kit's registered theme for it, so the colours go on in a second step
    Theme::change(mode, None, cx);
    Theme::update(cx, |t| kit::apply_to_kit(look, &mut t.colors));
    window.set_background_appearance(look.material);
}
