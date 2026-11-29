//! Dracula Pro themes built from a user's local, licensed Ghostty checkout. Each one is a
//! terminal theme under `rex/<id>`; a dark one with legible colours is also a chrome theme in
//! its own group of the theme library.

// Parts of `derive` are used only by `build.rs` (which includes the file by path) or tests.
#[allow(dead_code)]
pub mod derive;

use crate::{
    chrome_theme::{ChromeTheme, PaletteSpec, ResolvedTheme},
    terminal_theme::TerminalTheme,
};
use std::sync::LazyLock;

/// A Dracula Pro theme read from the local checkout at build time.
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub source: derive::Source,
    /// `None` for light themes and for dark ones whose colours can't be made legible.
    pub chrome: Option<derive::ChromeTokens>,
}

include!(concat!(env!("OUT_DIR"), "/dracula_pro.rs"));

/// Chrome setting ids start with this (`dracula_pro`, `dracula_pro_blade`). A saved one is
/// kept even by a build without that theme, which draws Midnight in its place.
pub const CHROME_PREFIX: &str = "dracula_pro";

/// Terminal theme ids start with this, after `rex/`.
pub const TERMINAL_PREFIX: &str = "dracula-pro";

/// The terminal theme for `t`: every colour straight from its source file.
pub fn terminal(t: &Theme) -> TerminalTheme {
    let s = &t.source;
    TerminalTheme {
        background: Some(s.background),
        foreground: Some(s.foreground),
        cursor: Some(s.cursor),
        cursor_text: s.cursor_text,
        selection_background: Some(s.selection_background),
        selection_foreground: s.selection_foreground,
        palette: s
            .palette
            .iter()
            .enumerate()
            .map(|(i, &c)| (i as u8, c))
            .collect(),
        scheme: Some(if derive::is_light(s.background) {
            "light"
        } else {
            "dark"
        }),
    }
}

/// The terminal theme whose id (after `rex/`) is `id`.
pub fn terminal_theme(id: &str) -> Option<TerminalTheme> {
    THEMES.iter().find(|t| t.id == id).map(terminal)
}

/// The chrome palette of derived tokens: dark, the card and sidebar on the ground, and the
/// library's default borders and raised surface.
pub fn palette(t: &derive::ChromeTokens) -> PaletteSpec {
    PaletteSpec {
        dark: true,
        ground: t.ground,
        card: t.ground,
        sidebar: t.ground,
        popover: t.popover,
        ink: t.ink,
        muted: t.muted,
        accent: t.accent,
        accent2: t.accent2,
        live: t.live,
        warning: t.warning,
        danger: t.danger,
        on_accent: t.on_accent,
        terminal_selection: t.terminal_selection,
        border_subtle: None,
        border_strong: None,
        surface_raised: None,
    }
}

/// Every theme with a chrome palette, as theme library entries, in `THEMES` order.
pub fn chromes() -> &'static [(ChromeTheme, ResolvedTheme)] {
    static CHROMES: LazyLock<Vec<(ChromeTheme, ResolvedTheme)>> = LazyLock::new(|| {
        THEMES
            .iter()
            .filter_map(|t| {
                let tokens = t.chrome.as_ref()?;
                Some((
                    ChromeTheme::from_id(&t.id.replace('-', "_")),
                    ResolvedTheme {
                        palette: palette(tokens),
                        terminal: terminal(t),
                        name: t.name.to_owned(),
                    },
                ))
            })
            .collect()
    });
    &CHROMES
}

#[cfg(test)]
#[path = "../build/dracula_pro.rs"]
mod generate;

#[cfg(test)]
mod generate_tests {
    use super::generate::{generate, source_dir};
    use std::path::{Path, PathBuf};

    fn fixture(file: &str) -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/dracula-pro")
                .join(file),
        )
        .unwrap()
    }

    /// A temp checkout holding the given files, removed on drop.
    struct Checkout(PathBuf);

    impl Checkout {
        fn new(name: &str, files: &[(&str, &str)]) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("rex-dracula-test-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            for (file, text) in files {
                std::fs::write(dir.join(file), text).unwrap();
            }
            Self(dir)
        }
    }

    impl Drop for Checkout {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn no_directory_generates_empty_tables() {
        let out = generate(None);
        assert_eq!((out.themes, out.chromes), (0, 0));
        assert!(out.code.contains("THEMES: &[Theme] = &[]"));
        assert!(out.watch.is_empty());
    }

    #[test]
    fn known_files_become_themes_in_order() {
        let (pro, blade) = (fixture("pro"), fixture("blade"));
        let c = Checkout::new("order", &[("blade", &blade), ("pro", &pro)]);
        let out = generate(Some(&c.0));
        assert_eq!((out.themes, out.chromes), (2, 2));
        let first = out.code.find("\"dracula-pro\"").unwrap();
        let second = out.code.find("\"dracula-pro-blade\"").unwrap();
        assert!(first < second);
        assert!(out.warnings.is_empty());
    }

    #[test]
    fn a_dark_file_has_a_chrome_and_a_light_one_does_not() {
        let (pro, alucard) = (fixture("pro"), fixture("alucard"));
        let c = Checkout::new("chromes", &[("pro", &pro), ("alucard", &alucard)]);
        let out = generate(Some(&c.0));
        assert_eq!((out.themes, out.chromes), (2, 1));
        assert!(out.code.contains("chrome: Some("));
        assert!(out.code.contains("chrome: None"));
    }

    #[test]
    fn generated_chromes_join_the_library_and_keep_their_ids() {
        for (id, theme) in super::chromes() {
            assert!(id.id().starts_with(super::CHROME_PREFIX));
            assert_eq!(super::ChromeTheme::from_id(id.id()), *id);
            assert!(theme.palette.dark);
            assert_eq!(theme.palette.card, theme.palette.ground);
        }
        // A build without the theme keeps a saved id, so a later build can draw it again.
        let missing = super::ChromeTheme::from_id("dracula_pro_not_built");
        assert_eq!(missing.id(), "dracula_pro_not_built");
    }

    #[test]
    fn a_light_file_is_terminal_only() {
        let c = Checkout::new("light", &[("alucard", &fixture("alucard"))]);
        let out = generate(Some(&c.0));
        assert_eq!((out.themes, out.chromes), (1, 0));
        assert!(out.code.contains("chrome: None"));
        assert!(out.warnings.is_empty());
    }

    #[test]
    fn an_incomplete_file_is_skipped_with_a_warning() {
        let text: String = fixture("pro")
            .lines()
            .filter(|l| !l.starts_with("palette = 3="))
            .map(|l| format!("{l}\n"))
            .collect();
        let c = Checkout::new("incomplete", &[("pro", &text)]);
        let out = generate(Some(&c.0));
        assert_eq!(out.themes, 0);
        assert_eq!(out.warnings.len(), 1);
        assert!(out.warnings[0].contains("pro") && out.warnings[0].contains("palette 3"));
    }

    #[test]
    fn an_illegible_dark_file_is_terminal_only_with_a_warning() {
        // Foreground nearly equal to the background: no legible chrome.
        let text: String = fixture("pro")
            .lines()
            .map(|l| {
                if l.starts_with("foreground") {
                    "foreground = #121219".to_owned()
                } else {
                    l.to_owned()
                }
            })
            .map(|l| format!("{l}\n"))
            .collect();
        let c = Checkout::new("illegible", &[("pro", &text)]);
        let out = generate(Some(&c.0));
        assert_eq!((out.themes, out.chromes), (1, 0));
        assert_eq!(out.warnings.len(), 1);
    }

    #[test]
    fn unknown_files_are_ignored() {
        let c = Checkout::new("unknown", &[("dracula-plus", &fixture("pro"))]);
        let out = generate(Some(&c.0));
        assert_eq!(out.themes, 0);
        assert!(out.warnings.is_empty());
    }

    #[test]
    fn source_dir_resolution() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| v.to_string())
            }
        };
        assert_eq!(
            source_dir(env(&[
                ("REX_DRACULA_PRO", "0"),
                ("REX_DRACULA_PRO_DIR", "/x")
            ])),
            None
        );
        assert_eq!(
            source_dir(env(&[
                ("REX_DRACULA_PRO_DIR", "/override"),
                ("XDG_DATA_HOME", "/data"),
                ("HOME", "/home/u"),
            ])),
            Some(PathBuf::from("/override"))
        );
        assert_eq!(
            source_dir(env(&[("XDG_DATA_HOME", "/data"), ("HOME", "/home/u")])),
            Some(PathBuf::from("/data/rex-rune/dracula-pro-ghostty"))
        );
        assert_eq!(
            source_dir(env(&[("XDG_DATA_HOME", "relative"), ("HOME", "/home/u")])),
            Some(PathBuf::from(
                "/home/u/.local/share/rex-rune/dracula-pro-ghostty"
            ))
        );
        assert_eq!(
            source_dir(env(&[("REX_DRACULA_PRO_DIR", ""), ("HOME", "/home/u")])),
            Some(PathBuf::from(
                "/home/u/.local/share/rex-rune/dracula-pro-ghostty"
            ))
        );
        assert_eq!(source_dir(env(&[])), None);
    }

    #[test]
    fn watch_lists_only_existing_paths() {
        let c = Checkout::new("watch", &[("pro", &fixture("pro"))]);
        let out = generate(Some(&c.0));
        assert_eq!(out.watch, [c.0.clone(), c.0.join("pro")]);

        let missing = c.0.join("missing");
        assert_eq!(generate(Some(&missing)).watch, std::slice::from_ref(&c.0));

        let nowhere = c.0.join("a/b");
        assert!(generate(Some(&nowhere)).watch.is_empty());
    }

    #[test]
    fn watch_covers_a_checkout_created_later() {
        let c = Checkout::new("later", &[]);
        let dir = c.0.join("checkout");
        let mtime = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
        assert_eq!(generate(Some(&dir)).watch, std::slice::from_ref(&c.0));
        let before = mtime(&c.0);
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::create_dir(&dir).unwrap();
        assert_ne!(mtime(&c.0), before);
    }
}
