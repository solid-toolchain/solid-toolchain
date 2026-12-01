//! `ENGINE_REV` is the revision `Cargo.lock` builds `tsrx_parser_engine`, `tsrx_syntax` and
//! `tsrx_tape_schema` from.

#[test]
fn engine_rev_is_the_locked_revision() {
    let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock"))
        .expect("the workspace's Cargo.lock");
    for name in ["tsrx_parser_engine", "tsrx_syntax", "tsrx_tape_schema"] {
        let entry = lock
            .split("[[package]]")
            .find(|entry| entry.contains(&format!("name = \"{name}\"\n")))
            .unwrap_or_else(|| panic!("{name} in Cargo.lock"));
        let source = entry
            .lines()
            .find_map(|line| line.strip_prefix("source = \""))
            .unwrap_or_else(|| panic!("{name}'s source"));
        let rev = source
            .rsplit('#')
            .next()
            .unwrap_or("")
            .trim_end_matches('"');
        assert_eq!(rev, solid_tsrx::ENGINE_REV, "{name}");
    }
}
