//! Icons that are not in Superlogical's set, drawn by hand in its tile shape: the generator
//! (`scripts/program-icons.py`) rewrites `catalog.rs` only, so these survive a refresh. Their
//! artwork's terms are in `resources/program-icons/NOTICE.md`.

use rune::Icon;

use super::ProgramIcon;

#[rustfmt::skip]
pub(super) static EXTRA: [ProgramIcon; 1] = [
    ProgramIcon {
        name: "Axel",
        slug: "axel",
        tint: 0xf9b9a0,
        glyph: Icon { name: "program-axel", view: 31.25, body: include_str!("../../../resources/program-icons/glyphs/axel.svg") },
        tile: Icon { name: "program-tile-axel", view: 60.0, body: include_str!("../../../resources/program-icons/tiles/axel.svg") },
    },
];
