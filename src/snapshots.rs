// Renders each fixture in tests/fixtures through the tree-sitter analyzer as
// «Kind:text» markup and compares it with tests/snapshots, so any change in
// coloring shows up as a diff. Run with JZ_UPDATE_SNAPSHOTS=1 to accept changes.

use crate::analyzer::{Analyzer, AnalyzerResult, SemanticModel};
use crate::language;
use crate::treesitter::TreeSitterAnalyzer;

use std::fs;
use std::path::Path;

fn markup(source: &str, model: &SemanticModel) -> String {
    let mut out = String::new();

    for (line_number, line) in source.lines().enumerate() {
        let mut cursor = 0;

        for span in model.spans.iter().filter(|span| span.line == line_number) {
            let start = utf16_to_byte(line, span.start);
            let end = utf16_to_byte(line, span.start + span.length);

            out.push_str(&line[cursor..start]);
            out.push_str(&format!("«{:?}:{}»", span.kind, &line[start..end]));

            cursor = end;
        }

        out.push_str(&line[cursor..]);
        out.push('\n');
    }

    out
}

fn utf16_to_byte(line: &str, target: usize) -> usize {
    let mut units = 0;

    for (byte, character) in line.char_indices() {
        if units >= target {
            return byte;
        }

        units += character.len_utf16();
    }

    line.len()
}

#[test]
fn fixtures_match_snapshots() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let update = std::env::var_os("JZ_UPDATE_SNAPSHOTS").is_some();

    let mut fixtures: Vec<_> = fs::read_dir(root.join("fixtures"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();

    fixtures.sort();

    let mut failures = Vec::new();

    for fixture in fixtures {
        let source = fs::read_to_string(&fixture).unwrap();
        let file_name = fixture.file_name().unwrap().to_str().unwrap();

        let language = language::detect(Some(&fixture), &source)
            .unwrap_or_else(|| panic!("{file_name}: no language detected"));

        let mut analyzer = TreeSitterAnalyzer::new(language.name);

        let Ok(AnalyzerResult::Success(model)) = analyzer.analyze(&fixture, &source) else {
            panic!("{file_name}: analysis failed");
        };

        let actual = markup(&source, &model);
        let snapshot = root.join("snapshots").join(format!("{file_name}.snap"));

        match fs::read_to_string(&snapshot) {
            Ok(expected) if expected == actual => {}

            _ if update => fs::write(&snapshot, &actual).unwrap(),

            Ok(expected) => {
                let (number, (want, got)) = expected
                    .lines()
                    .zip(actual.lines())
                    .enumerate()
                    .find(|(_, (want, got))| want != got)
                    .unwrap_or((0, ("(line count differs)", "")));

                failures.push(format!(
                    "{file_name}:{}\n  expected: {want}\n  actual:   {got}",
                    number + 1
                ));
            }

            Err(_) => failures.push(format!("{file_name}: no snapshot yet")),
        }
    }

    assert!(
        failures.is_empty(),
        "snapshots differ (rerun with JZ_UPDATE_SNAPSHOTS=1 to accept):\n{}",
        failures.join("\n")
    );
}
