//! Shared KiCad identity rules for schematic symbols and PCB footprints.

use uuid::Uuid;

/// Python's `uuid.NAMESPACE_URL`, used by the KiCad layout sync implementation.
pub const UUID_NAMESPACE_URL: Uuid = Uuid::from_u128(0x6ba7b811_9dad_11d1_80b4_00c04fd430c8);

/// Generate the stable KiCad UUID for a canonical component path.
pub fn uuid_for_path(path: &str) -> String {
    Uuid::new_v5(&UUID_NAMESPACE_URL, path.as_bytes()).to_string()
}

/// Generate the KIID path stored on a managed PCB footprint.
pub fn footprint_kiid_path(path: &str) -> String {
    let uuid = uuid_for_path(path);
    format!("/{uuid}/{uuid}")
}

/// The symbol UUID a footprint's KIID path ends in.
///
/// KiCad reads the field as a sheet UUID chain followed by the symbol's own UUID, so the trailing
/// component is the one that names the component.
pub fn footprint_kiid_symbol_uuid(kiid_path: &str) -> &str {
    kiid_path.trim_matches('/').rsplit('/').next().unwrap_or("")
}

/// Whether a footprint's KIID path names the component at `path`.
///
/// KiCad rewrites the field to its own hierarchical form when it updates a board from the
/// schematic: `/<sheet-uuid>/<symbol-uuid>` for a symbol on a sub-sheet, `/<symbol-uuid>` for one
/// on the root sheet. Every form ends in the symbol UUID, which is what the component is matched
/// by.
pub fn footprint_kiid_path_names(kiid_path: &str, path: &str) -> bool {
    footprint_kiid_symbol_uuid(kiid_path) == uuid_for_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_existing_layout_identity_contract() {
        assert_eq!(
            uuid_for_path("Power.R1"),
            "af22c38c-01f1-5f54-bffa-a866b8a62586"
        );
        assert_eq!(
            footprint_kiid_path("Power.R1"),
            "/af22c38c-01f1-5f54-bffa-a866b8a62586/af22c38c-01f1-5f54-bffa-a866b8a62586"
        );
    }

    #[test]
    fn names_a_component_in_every_form_kicad_writes() {
        let uuid = uuid_for_path("Power.R1");
        let sheet = uuid_for_path("a sheet");

        assert!(footprint_kiid_path_names(
            &footprint_kiid_path("Power.R1"),
            "Power.R1"
        ));
        assert!(footprint_kiid_path_names(
            &format!("/{sheet}/{uuid}"),
            "Power.R1"
        ));
        assert!(footprint_kiid_path_names(&format!("/{uuid}"), "Power.R1"));
        assert!(!footprint_kiid_path_names(
            &format!("/{uuid}/{sheet}"),
            "Power.R1"
        ));
        assert!(!footprint_kiid_path_names(
            &footprint_kiid_path("Power.R2"),
            "Power.R1"
        ));
    }
}
