//! The KIID path KiCad addresses a footprint by, read from the schematic beside a layout.

use anyhow::Result;
use pcb_sexpr::find_all_child_lists;
use std::collections::BTreeMap;
use std::path::Path;

use super::sheets::{Child, Sheets, uuid_of};

/// The KIID path of every symbol in the schematic beside a layout, by the symbol's own UUID.
///
/// KiCad addresses a symbol by the UUIDs of the sheets leading to it followed by the symbol's
/// own, and writes that path onto a footprint when it updates a board from the schematic.
pub fn symbol_paths(layout_dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut paths = BTreeMap::new();
    Sheets::read(layout_dir)?.walk(&mut |items, chain| {
        for symbol in find_all_child_lists(items, "symbol") {
            let Some(uuid) = uuid_of(symbol) else {
                continue;
            };
            paths.insert(uuid.clone(), path_of(chain, &uuid));
        }
    });
    Ok(paths)
}

/// The KIID path of a symbol on the sheet reached through `chain`.
fn path_of(chain: &[&Child], uuid: &str) -> String {
    let mut path = String::new();
    for sheet in chain {
        path.push('/');
        path.push_str(&sheet.uuid);
    }
    path.push('/');
    path.push_str(uuid);
    path
}

#[cfg(test)]
mod tests {
    use super::super::sheets::fixture::{POWER, ROOT};
    use super::*;

    #[test]
    fn addresses_a_symbol_by_the_sheets_leading_to_it() -> Result<()> {
        let dir = assert_fs::TempDir::new()?;
        std::fs::write(dir.path().join("board.kicad_sch"), ROOT)?;
        std::fs::write(dir.path().join("power.kicad_sch"), POWER)?;

        let paths = symbol_paths(dir.path())?;

        assert_eq!(
            paths
                .get("11111111-1111-5111-8111-111111111111")
                .map(String::as_str),
            Some("/11111111-1111-5111-8111-111111111111")
        );
        assert_eq!(
            paths
                .get("33333333-3333-5333-8333-333333333333")
                .map(String::as_str),
            Some("/22222222-2222-5222-8222-222222222222/33333333-3333-5333-8333-333333333333")
        );
        Ok(())
    }

    #[test]
    fn a_directory_without_one_root_sheet_gives_no_paths() -> Result<()> {
        let dir = assert_fs::TempDir::new()?;
        assert!(symbol_paths(dir.path())?.is_empty());

        std::fs::write(dir.path().join("one.kicad_sch"), POWER)?;
        std::fs::write(dir.path().join("another.kicad_sch"), POWER)?;
        assert!(symbol_paths(dir.path())?.is_empty());
        Ok(())
    }
}
