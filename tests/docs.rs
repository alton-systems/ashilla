// SPDX-License-Identifier: MPL-2.0

//! The code in the docs works: every ```scheme block of the language's
//! page and of the skill loads, unless it is marked `fragment`; the
//! skill's example does what it says, its list of names is the whole base
//! library, and its errors are the ones the language gives. (The README's
//! Rust runs as a doc test.)

use ashilla::{BufferId, DEFAULT_LIMITS, Data, Effect, Host, Package};

const LANGUAGE: &str = include_str!("../docs/language.md");
const README: &str = include_str!("../README.md");
const SKILL: &str = include_str!("../skills/ashilla/SKILL.md");

/// A package with a capability for every effect, as in the REPL example.
fn package(text: &str) -> (Package, Host, BufferId) {
    let host = Host::new(env!("CARGO_MANIFEST_DIR"));
    let buffer = host.new_buffer(text);
    let grants = vec![
        ("fs", host.fs_cap()),
        ("buffer", host.buffer_cap(buffer)),
        ("buffers", host.open_cap()),
    ];
    let effects = [Effect::FsRead, Effect::BufferEdit, Effect::BufferOpen];
    let package =
        Package::load_granted("docs", &effects, grants, "", &host, DEFAULT_LIMITS).unwrap();
    (package, host, buffer)
}

/// The ```scheme blocks of `page`, a list item's indentation included.
fn blocks(page: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut lines = page.lines();
    while let Some(line) = lines.next() {
        if line.trim() == "```scheme" {
            let block: Vec<&str> = lines
                .by_ref()
                .take_while(|line| line.trim() != "```")
                .collect();
            found.push(block.join("\n"));
        }
    }
    found
}

#[test]
fn the_code_in_the_docs_loads() {
    for (name, page, at_least) in [
        ("docs/language.md", LANGUAGE, 7),
        ("README.md", README, 1),
        ("SKILL.md", SKILL, 1),
    ] {
        let (mut p, _, _) = package("");
        let blocks = blocks(page);
        assert!(blocks.len() >= at_least, "{name}: {} blocks", blocks.len());
        for block in blocks {
            if let Err(e) = p.run(&block) {
                panic!("{name}: {e}\n{block}");
            }
        }
    }
}

#[test]
fn the_skills_example_trims_a_buffer() {
    let (mut p, host, buffer) = package("a  \n\n\té \t\n  b\n \nc ");
    p.run(&blocks(SKILL)[0]).unwrap();
    assert_eq!(p.call("trim", &[]), Ok(Data::Int(4)));
    assert_eq!(host.buffer(buffer), (1, "a\n\n\té\n  b\n\nc".to_string()));
    // Nothing to trim, no edit.
    assert_eq!(p.call("trim", &[]), Ok(Data::Int(0)));
    assert_eq!(host.buffer(buffer).0, 1);
}

#[test]
fn the_skill_lists_the_whole_base_library() {
    let (_, rest) = SKILL.split_once("## All there is").unwrap();
    let (section, _) = rest.split_once("`(fold f start list)`").unwrap();
    let (_, table) = section.split_once("|---|---|").unwrap();
    let mut listed: Vec<&str> = table
        .lines()
        .filter_map(|row| row.split('`').nth(1))
        .flat_map(str::split_whitespace)
        .collect();
    listed.sort();
    assert_eq!(listed, package("").0.base_names());
}

#[test]
fn the_skills_errors_are_real() {
    let (_, rest) = SKILL.split_once("## Common errors").unwrap();
    let (section, _) = rest.split_once("## Where to read more").unwrap();
    let rows: Vec<(&str, &str)> = section
        .lines()
        .filter(|line| line.starts_with("| `"))
        .map(|row| {
            let mut cells = row.split('|').skip(1).map(|c| c.trim().trim_matches('`'));
            (cells.next().unwrap(), cells.next().unwrap())
        })
        .collect();
    assert!(rows.len() > 10, "{rows:?}");
    for (message, code) in rows {
        let (mut p, _, _) = package("some text");
        let error = p.run(code).expect_err(code).to_string();
        assert!(error.contains(message), "{code}: {error}, not {message}");
    }
}
