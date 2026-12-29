// SPDX-FileCopyrightText: 2026 mle contributors
//
// SPDX-License-Identifier: AGPL-3.0-or-later

use pulldown_cmark::{Event, Options, Parser, Tag};
use std::process::Command;

const SAMPLE: &str = "tests/results.md";
const EMPTY: &str = "benches/benchmark/markdown/no_links/no_links.md";

fn run(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_mle"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn html_escapes_each_cell_and_closes_both_tables() {
    let html = run(&["-F", "html", "-a", "-", "-f", SAMPLE]);
    assert_eq!(html.matches("<!doctype html>").count(), 1);
    assert_eq!(html.matches("</tbody></table>").count(), 2);
    assert_eq!(html.matches("<tr><td>").count(), 10);
    assert!(html.contains("<td>a&amp;b&quot;c&#39;d.md</td><td>中文</td>"));
    assert!(html.contains("<td></td><td>intro</td>"));
    assert!(html.contains("<td>&lt;script&gt;</td>"));
    assert!(html.contains("<td>he&quot;llo&amp;you</td>"));
    assert!(html.contains("<td>docs(abc).md</td><td></td>"));
    assert!(html.contains("<td>docs(abc).md</td><td data-missing></td>"));
    assert!(!html.contains("TitleManual"));
    assert!(html.ends_with("</body>\n</html>\n"));
}

#[test]
fn turtle_preserves_literals_and_omits_absent_fragments() {
    let ttl = run(&["-F", "ttl", "-a", "-", "-E", SAMPLE]);
    assert_eq!(ttl.matches("@prefix mle:").count(), 1);
    assert_eq!(ttl.matches("[] a mle:Link").count(), 8);
    assert_eq!(ttl.matches("[] a mle:Anchor").count(), 2);
    assert_eq!(ttl.matches("mle:trg_fragment").count(), 5);
    assert!(ttl.contains(r#"mle:trg_fragment """#));
    assert!(ttl.contains(r#"mle:trg_link "a&b\"c'd.md""#));
    assert!(ttl.contains(r#"mle:trg_link "docs/that\\thing.md""#));
    assert!(ttl.contains(r#"mle:trg_link "first\nsecond.md""#));
    assert!(ttl.contains(r#"mle:name "he\"llo&you""#));
    assert!(ttl.contains("mle:src_is_local true"));
    assert!(ttl.contains("mle:src_line 9 "));
    assert!(ttl.contains(r#"mle:type "TitleManual""#));
}

#[test]
fn empty_results_are_complete_documents() {
    let html = run(&["-F", "html", EMPTY]);
    assert!(html.contains("No links or anchors found."));
    assert!(html.ends_with("</html>\n"));
    let ttl = run(&["-F", "ttl", EMPTY]);
    assert_eq!(ttl, "@prefix mle: <https://github.com/hoijui/mle#> .\n");
}

#[test]
fn anchors_only() {
    let html = run(&["-F", "html", "-n", "-a", "-", "-E", SAMPLE]);
    assert!(html.contains("<caption>Anchors</caption>"));
    assert!(!html.contains("<caption>Links</caption>"));
    assert!(html.contains("<td>TitleManual</td>"));
    let ttl = run(&["-F", "ttl", "-n", "-a", "-", SAMPLE]);
    assert!(ttl.contains("mle:Anchor"));
    assert!(!ttl.contains("mle:Link"));
    assert!(!ttl.contains("mle:type"));
}

#[test]
fn markdown_has_one_row_per_link_and_anchor() {
    for args in [
        &["-F", "md", "-a", "-", SAMPLE][..],
        &["-F", "md", "-a", "-", "-E", SAMPLE],
    ] {
        let report = run(args);
        let events = Parser::new_ext(&report, Options::ENABLE_TABLES);
        let mut rows = 0;
        let mut links = Vec::new();
        let mut text = String::new();
        for event in events {
            match event {
                Event::Start(Tag::TableRow) => rows += 1,
                Event::Start(Tag::Link { dest_url, .. }) => links.push(dest_url),
                Event::Text(value) => text.push_str(&value),
                _ => (),
            }
        }
        assert_eq!(rows, 10);
        assert!(links.iter().any(|dest| dest.as_ref() == "docs(abc).md"));
        assert!(text.contains("left|right.md"));
        assert!(text.contains("first\nsecond.md"));
        assert!(!report.contains("<script>"));
        assert!(report.contains("](#intro)"));
    }
}

#[test]
fn one_document_per_destination() {
    let dir = std::env::temp_dir().join(format!("mle-results-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let links = dir.join("links");
    let alias = dir.join("..").join(dir.file_name().unwrap()).join("links");
    let anchors = dir.join("anchors");
    for format in ["ttl", "html"] {
        for output in [&alias, &anchors] {
            let stdout = run(&[
                "-F",
                format,
                "-P",
                links.to_str().unwrap(),
                "-a",
                output.to_str().unwrap(),
                SAMPLE,
            ]);
            assert!(stdout.is_empty());
            let combined = output == &alias;
            let expected_links = if combined {
                run(&["-F", format, "-a", "-", SAMPLE])
            } else {
                run(&["-F", format, SAMPLE])
            };
            assert_eq!(std::fs::read_to_string(&links).unwrap(), expected_links);
            if !combined {
                let expected_anchors = run(&["-F", format, "-n", "-a", "-", SAMPLE]);
                assert_eq!(std::fs::read_to_string(&anchors).unwrap(), expected_anchors);
            }
        }
    }
    std::fs::remove_file(links).unwrap();
    std::fs::remove_file(anchors).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
