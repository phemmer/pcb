//! The KIID path KiCad addresses a footprint by, read from the schematic beside a layout.

use anyhow::{Context, Result};
use pcb_sexpr::{Sexpr, find_all_child_lists, find_child_list};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// One schematic file: the symbols it places and the sheets it instantiates.
#[derive(Default)]
struct Sheet {
    /// The UUID of each symbol placed on the sheet.
    symbols: Vec<String>,
    /// The UUID and file name of each sub-sheet the sheet instantiates.
    children: Vec<(String, String)>,
}

/// The KIID path of every symbol in the schematic beside a layout, by the symbol's own UUID.
///
/// KiCad addresses a symbol by the UUIDs of the sheets leading to it followed by the symbol's
/// own, and writes that path onto a footprint when it updates a board from the schematic.
///
/// The root sheet is the one no other sheet instantiates. A directory holding no schematic, or
/// more than one such sheet, yields no paths.
pub fn symbol_paths(layout_dir: &Path) -> Result<BTreeMap<String, String>> {
    let sheets = read(layout_dir)?;
    let Some(root) = root_of(&sheets) else {
        return Ok(BTreeMap::new());
    };

    let mut paths = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut pending = vec![(root, Vec::new())];
    while let Some((name, chain)) = pending.pop() {
        let Some(sheet) = sheets.get(&name) else {
            continue;
        };
        if !seen.insert(name) {
            continue;
        }
        for uuid in &sheet.symbols {
            paths.insert(uuid.clone(), path_of(&chain, uuid));
        }
        for (uuid, file) in &sheet.children {
            let mut under = chain.clone();
            under.push(uuid.clone());
            pending.push((file.clone(), under));
        }
    }
    Ok(paths)
}

/// The KIID path of a symbol on the sheet reached through `chain`.
fn path_of(chain: &[String], uuid: &str) -> String {
    let mut path = String::new();
    for sheet in chain {
        path.push('/');
        path.push_str(sheet);
    }
    path.push('/');
    path.push_str(uuid);
    path
}

/// Every schematic file in a directory, by file name.
fn read(layout_dir: &Path) -> Result<BTreeMap<String, Sheet>> {
    let mut sheets = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(layout_dir) else {
        return Ok(sheets);
    };
    for entry in entries {
        let file = entry
            .with_context(|| format!("reading {}", layout_dir.display()))?
            .path();
        if file.extension().and_then(|ext| ext.to_str()) != Some("kicad_sch") {
            continue;
        }
        let Some(name) = file.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let text = std::fs::read_to_string(&file)
            .with_context(|| format!("schematic {}", file.display()))?;
        let parsed = pcb_sexpr::parse(&text).map_err(|err| {
            anyhow::anyhow!("failed to parse schematic {}: {err}", file.display())
        })?;
        let Some(items) = parsed.as_list() else {
            continue;
        };
        sheets.insert(name.to_string(), sheet(items));
    }
    Ok(sheets)
}

/// What a schematic file places and instantiates.
fn sheet(items: &[Sexpr]) -> Sheet {
    let mut sheet = Sheet::default();
    for symbol in find_all_child_lists(items, "symbol") {
        sheet.symbols.extend(uuid_of(symbol));
    }
    for child in find_all_child_lists(items, "sheet") {
        let (Some(uuid), Some(file)) = (uuid_of(child), property(child, "Sheetfile")) else {
            continue;
        };
        sheet.children.push((uuid, file));
    }
    sheet
}

fn uuid_of(items: &[Sexpr]) -> Option<String> {
    let uuid = find_child_list(items, "uuid")?;
    Some(uuid.get(1)?.atom_text()?.into_owned())
}

fn property(items: &[Sexpr], name: &str) -> Option<String> {
    let property = find_all_child_lists(items, "property")
        .into_iter()
        .find(|property| property.get(1).and_then(Sexpr::as_str) == Some(name))?;
    Some(property.get(2)?.atom_text()?.into_owned())
}

/// The one sheet no other sheet instantiates.
fn root_of(sheets: &BTreeMap<String, Sheet>) -> Option<String> {
    let instantiated: BTreeSet<&str> = sheets
        .values()
        .flat_map(|sheet| sheet.children.iter().map(|(_, file)| file.as_str()))
        .collect();
    let mut roots = sheets
        .keys()
        .filter(|name| !instantiated.contains(name.as_str()));
    let root = roots.next()?;
    roots.next().is_none().then(|| root.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = r#"(kicad_sch
      (symbol (lib_id "L:R") (uuid "11111111-1111-5111-8111-111111111111"))
      (sheet (uuid "22222222-2222-5222-8222-222222222222")
        (property "Sheetname" "Power")
        (property "Sheetfile" "power.kicad_sch"))
    )"#;

    const POWER: &str = r#"(kicad_sch
      (symbol (lib_id "L:C") (uuid "33333333-3333-5333-8333-333333333333"))
    )"#;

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
