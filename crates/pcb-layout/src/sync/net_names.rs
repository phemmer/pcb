//! The name KiCad gives a net, read from the schematic beside a layout.

use anyhow::Result;
use pcb_sexpr::{Sexpr, find_all_child_lists};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::sheets::{Child, Sheets};

/// KiCad's name for each net a sheet labels locally, by the name the netlist uses.
///
/// KiCad names a net after the label driving it, and a label local to a sheet carries the path of
/// the sheets leading to it: the net the `Antennas` sheet labels `UWB_ANT1_PAR` is
/// `/Antennas/UWB_ANT1_PAR`. A global label names its net outright wherever it sits, so those nets
/// are absent here and keep the name they already have.
///
/// This matters because a board names its nets in full on every pad, track, via and zone, and
/// KiCad matches a zone to its net by that name alone. A zone under a name KiCad does not know
/// loses its net the first time the board is updated from the schematic, and nothing afterwards
/// can tell which net it belonged to.
///
/// A name two sheets both label locally, or that a global label also claims, is left out. Which
/// net such a name means is not decidable from the label alone, and naming the wrong one is worse
/// than leaving it as the netlist has it.
pub fn kicad_net_names(layout_dir: &Path) -> Result<BTreeMap<String, String>> {
    let mut local: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut global: BTreeSet<String> = BTreeSet::new();

    Sheets::read(layout_dir)?.walk(&mut |items, chain| {
        for label in find_all_child_lists(items, "global_label") {
            global.extend(text_of(label));
        }
        for label in find_all_child_lists(items, "label") {
            let Some(text) = text_of(label) else {
                continue;
            };
            local
                .entry(text.clone())
                .or_default()
                .insert(under(chain, &text));
        }
    });

    Ok(local
        .into_iter()
        .filter(|(name, paths)| paths.len() == 1 && !global.contains(name))
        .filter_map(|(name, paths)| Some((name, paths.into_iter().next()?)))
        .collect())
}

/// The name KiCad gives a label of this text on the sheet reached through `chain`.
fn under(chain: &[&Child], text: &str) -> String {
    let mut name = String::new();
    for sheet in chain {
        name.push('/');
        name.push_str(&sheet.name);
    }
    name.push('/');
    name.push_str(text);
    name
}

/// The text a label reads.
fn text_of(items: &[Sexpr]) -> Option<String> {
    Some(items.get(1)?.atom_text()?.into_owned())
}

#[cfg(test)]
mod tests {
    use super::super::sheets::fixture::{POWER, ROOT};
    use super::*;

    #[test]
    fn a_sheets_local_label_names_its_net_under_that_sheet() -> Result<()> {
        let dir = assert_fs::TempDir::new()?;
        std::fs::write(dir.path().join("board.kicad_sch"), ROOT)?;
        std::fs::write(dir.path().join("power.kicad_sch"), POWER)?;

        let names = kicad_net_names(dir.path())?;

        assert_eq!(
            names.get("CHG_SW").map(String::as_str),
            Some("/Power/CHG_SW")
        );
        assert_eq!(
            names.get("P3V3"),
            None,
            "a global label names its net outright"
        );
        Ok(())
    }

    #[test]
    fn a_name_that_is_not_one_sheets_alone_is_left_to_the_netlist() -> Result<()> {
        let dir = assert_fs::TempDir::new()?;
        std::fs::write(
            dir.path().join("board.kicad_sch"),
            r#"(kicad_sch
              (label "ROOT_ONLY" (at 0 0 0))
              (sheet (uuid "a") (property "Sheetname" "One") (property "Sheetfile" "one.kicad_sch"))
              (sheet (uuid "b") (property "Sheetname" "Two") (property "Sheetfile" "two.kicad_sch"))
            )"#,
        )?;
        std::fs::write(
            dir.path().join("one.kicad_sch"),
            r#"(kicad_sch (label "SHARED" (at 0 0 0)) (label "CLAIMED" (at 0 0 0)))"#,
        )?;
        std::fs::write(
            dir.path().join("two.kicad_sch"),
            r#"(kicad_sch (label "SHARED" (at 0 0 0)) (global_label "CLAIMED" (at 0 0 0)))"#,
        )?;

        let names = kicad_net_names(dir.path())?;

        assert_eq!(names.get("SHARED"), None, "two sheets label it");
        assert_eq!(names.get("CLAIMED"), None, "a global label claims it");
        assert_eq!(
            names.get("ROOT_ONLY").map(String::as_str),
            Some("/ROOT_ONLY"),
            "the root sheet contributes no name to the path"
        );
        Ok(())
    }
}
