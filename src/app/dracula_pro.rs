//! Checks that the build-time Dracula Pro chrome derivation uses the app's own fills.

#[cfg(test)]
mod tests {
    use rex_rune::dracula_pro::derive;

    #[test]
    fn the_build_checks_use_the_apps_fills() {
        use super::super::theme::{KEYCAP_FILL, KEYCAP_LIT, SELECTION_FILL};
        assert_eq!(derive::KEYCAP_FILL, KEYCAP_FILL);
        assert_eq!(derive::KEYCAP_LIT, KEYCAP_LIT);
        assert_eq!(derive::SELECTION_FILL, SELECTION_FILL);
    }
}
