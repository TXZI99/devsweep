use egui::IconData;

const ICON_64_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");

/// Returns the embedded 64x64 transparent RGBA application icon for the native window & taskbar.
pub fn app_window_icon() -> IconData {
    IconData {
        rgba: ICON_64_RGBA.to_vec(),
        width: 64,
        height: 64,
    }
}
