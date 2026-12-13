//! Select fullscreen only for the Gamescope desktop session, not Steam on KDE/GNOME.

pub(super) fn start_fullscreen(current: Option<&str>, session: Option<&str>, capture: bool) -> bool {
    let gamescope = |value: &str| {
        value.split(':').any(|desktop| desktop.eq_ignore_ascii_case("gamescope"))
    };
    !capture && (current.is_some_and(gamescope) || session.is_some_and(gamescope))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamescope_chooses_fullscreen_without_pinning_a_resolution() {
        assert!(start_fullscreen(Some("gamescope"), None, false));
        assert!(start_fullscreen(None, Some("Gamescope"), false));
        assert!(start_fullscreen(Some("gamescope:Steam"), Some("steam"), false));
    }

    #[test]
    fn ordinary_desktop_and_explicit_captures_keep_their_window_size() {
        assert!(!start_fullscreen(Some("KDE"), Some("plasma"), false));
        assert!(!start_fullscreen(Some("ubuntu:GNOME"), None, false));
        assert!(!start_fullscreen(Some("steam"), None, false));
        assert!(!start_fullscreen(Some("not-gamescope"), None, false));
        assert!(!start_fullscreen(None, None, false));
        assert!(!start_fullscreen(Some("gamescope"), None, true));
    }
}
