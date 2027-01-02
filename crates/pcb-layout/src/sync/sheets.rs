//! The tree of schematic files beside a layout.
//!
//! KiCad addresses what a schematic holds by the sheets leading to it, so reading a symbol's KIID
//! path or a net's name means walking the tree from the root rather than reading one file.

use anyhow::{Context, Result};
use pcb_sexpr::{Sexpr, find_all_child_lists, find_child_list};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// A sub-sheet as its parent instantiates it.
pub struct Child {
    /// The UUID of the instance, which KiCad addresses symbols below it by.
    pub uuid: String,
    /// The `Sheetname` of the instance, which KiCad names nets below it by.
    pub name: String,
    /// The file the instance draws.
    pub file: String,
}

/// One schematic file: what it holds and what it instantiates.
struct Sheet {
    contents: Sexpr,
    children: Vec<Child>,
}

/// The schematic files in a directory, walkable from the root sheet down.
pub struct Sheets {
    files: BTreeMap<String, Sheet>,
}

impl Sheets {
    /// Read and parse every schematic file in a directory.
    pub fn read(layout_dir: &Path) -> Result<Self> {
        let mut files = BTreeMap::new();
        let Ok(entries) = std::fs::read_dir(layout_dir) else {
            return Ok(Self { files });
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
            let contents = pcb_sexpr::parse(&text).map_err(|err| {
                anyhow::anyhow!("failed to parse schematic {}: {err}", file.display())
            })?;
            let children = contents.as_list().map(children).unwrap_or_default();
            files.insert(name.to_string(), Sheet { contents, children });
        }
        Ok(Self { files })
    }

    /// Call `visit` with each sheet's contents and the sheets leading to it from the root.
    ///
    /// The root sheet is the one no other sheet instantiates. A directory holding no schematic, or
    /// more than one such sheet, visits nothing: there is no tree to walk.
    pub fn walk(&self, visit: &mut impl FnMut(&[Sexpr], &[&Child])) {
        let Some(root) = self.root() else {
            return;
        };
        let mut seen = BTreeSet::new();
        let mut pending = vec![(root, Vec::new())];
        while let Some((file, chain)) = pending.pop() {
            let Some(sheet) = self.files.get(&file) else {
                continue;
            };
            if !seen.insert(file) {
                continue;
            }
            if let Some(items) = sheet.contents.as_list() {
                visit(items, &chain);
            }
            for child in &sheet.children {
                let mut under = chain.clone();
                under.push(child);
                pending.push((child.file.clone(), under));
            }
        }
    }

    /// The one sheet no other sheet instantiates.
    fn root(&self) -> Option<String> {
        let instantiated: BTreeSet<&str> = self
            .files
            .values()
            .flat_map(|sheet| sheet.children.iter().map(|child| child.file.as_str()))
            .collect();
        let mut roots = self
            .files
            .keys()
            .filter(|name| !instantiated.contains(name.as_str()));
        let root = roots.next()?;
        roots.next().is_none().then(|| root.clone())
    }
}

/// The sub-sheets a schematic instantiates.
fn children(items: &[Sexpr]) -> Vec<Child> {
    let mut children = Vec::new();
    for child in find_all_child_lists(items, "sheet") {
        let (Some(uuid), Some(file)) = (uuid_of(child), property(child, "Sheetfile")) else {
            continue;
        };
        let name = property(child, "Sheetname").unwrap_or_default();
        children.push(Child { uuid, name, file });
    }
    children
}

/// The UUID an item carries.
pub fn uuid_of(items: &[Sexpr]) -> Option<String> {
    let uuid = find_child_list(items, "uuid")?;
    Some(uuid.get(1)?.atom_text()?.into_owned())
}

/// The value of one of an item's properties.
fn property(items: &[Sexpr], name: &str) -> Option<String> {
    let property = find_all_child_lists(items, "property")
        .into_iter()
        .find(|property| property.get(1).and_then(Sexpr::as_str) == Some(name))?;
    Some(property.get(2)?.atom_text()?.into_owned())
}

#[cfg(test)]
pub(crate) mod fixture {
    pub const ROOT: &str = r#"(kicad_sch
      (symbol (lib_id "L:R") (uuid "11111111-1111-5111-8111-111111111111"))
      (sheet (uuid "22222222-2222-5222-8222-222222222222")
        (property "Sheetname" "Power")
        (property "Sheetfile" "power.kicad_sch"))
    )"#;

    pub const POWER: &str = r#"(kicad_sch
      (symbol (lib_id "L:C") (uuid "33333333-3333-5333-8333-333333333333"))
      (label "CHG_SW" (at 0 0 0))
      (global_label "P3V3" (at 0 0 0))
    )"#;
}

#[cfg(test)]
mod tests {
    use super::fixture::{POWER, ROOT};
    use super::*;

    #[test]
    fn walks_from_the_root_carrying_the_sheets_leading_down() -> Result<()> {
        let dir = assert_fs::TempDir::new()?;
        std::fs::write(dir.path().join("board.kicad_sch"), ROOT)?;
        std::fs::write(dir.path().join("power.kicad_sch"), POWER)?;

        let mut chains = Vec::new();
        Sheets::read(dir.path())?.walk(&mut |items, chain| {
            let symbols = find_all_child_lists(items, "symbol").len();
            let names: Vec<&str> = chain.iter().map(|child| child.name.as_str()).collect();
            chains.push((names.join("/"), symbols));
        });
        chains.sort();

        assert_eq!(chains, vec![(String::new(), 1), ("Power".into(), 1)]);
        Ok(())
    }

    #[test]
    fn a_directory_without_one_root_sheet_has_no_tree() -> Result<()> {
        let dir = assert_fs::TempDir::new()?;
        let mut visited = 0;
        Sheets::read(dir.path())?.walk(&mut |_, _| visited += 1);
        assert_eq!(visited, 0);

        std::fs::write(dir.path().join("one.kicad_sch"), POWER)?;
        std::fs::write(dir.path().join("another.kicad_sch"), POWER)?;
        Sheets::read(dir.path())?.walk(&mut |_, _| visited += 1);
        assert_eq!(visited, 0);
        Ok(())
    }
}
