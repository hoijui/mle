// SPDX-FileCopyrightText: 2022 - 2025 Robin Vobruba <hoijui.quaero@gmail.com>
// SPDX-FileCopyrightText: 2020 Armin Becher <becherarmin@gmail.com>
//
// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(test)]
mod helper;

use cli_utils::StreamIdent;
use helper::benches_dir;
use mle::config::Extractor as ExtractorConfig;
use mle::config::Tool as Config;
use mle::markup;
use mle::result;
use mle::state::State;
use std::convert::TryInto;
use std::fs;
use std::path::Path;
use std::process::Command;

fn report(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_mle"))
        .arg("benches/benchmark/markdown/anchor_links.md")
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
fn turtle_links_and_anchors() {
    let ttl = report(&["--result-format", "ttl", "--anchors", "--result-extended"]);
    assert_eq!(ttl.matches("@prefix mle:").count(), 1);
    assert!(ttl.contains("a mle:Link"));
    assert!(ttl.contains("mle:trg_fragment \"auto-anchor\""));
    assert!(ttl.contains("mle:src_is_local true"));
    assert!(ttl.contains("a mle:Anchor"));
    assert!(ttl.contains("mle:name \"man-anch-1\""));
    assert!(ttl.contains("mle:type \"TitleManual\""));
}

#[test]
fn html_links_and_anchors() {
    let html = report(&["--result-format", "html", "--anchors"]);
    assert_eq!(html.matches("<!doctype html>").count(), 1);
    assert!(html.contains("<caption>Links</caption>"));
    assert!(html.contains("<td>auto-anchor</td>"));
    assert!(html.contains("<caption>Anchors</caption>"));
    assert!(html.contains("<td>man-anch-1</td>"));
    assert!(!html.contains("src_is_local"));
    assert_eq!(html.matches("</table>").count(), 2);
    assert!(html.trim_end().ends_with("</html>"));
}

#[test]
fn separate_html_reports_escape_text() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    fs::write(
        dir.join("input.html"),
        "<a id=\"a<b>&c\">anchor</a>\n<a href=\"https://example.org/?a=1&b=2\">link</a>",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mle"))
        .current_dir(dir)
        .args([
            "input.html",
            "--result-format",
            "html",
            "--anchors",
            "anchors.html",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let links = String::from_utf8(output.stdout).unwrap();
    assert!(links.contains("?a=1&amp;b=2"));
    assert!(!links.contains("<caption>Anchors</caption>"));
    let anchors = fs::read_to_string(dir.join("anchors.html")).unwrap();
    assert!(anchors.contains("<td>a&lt;b&gt;&amp;c</td>"));
    assert!(!anchors.contains("<caption>Links</caption>"));
}

#[tokio::test]
async fn end_to_end() {
    let markup_types = vec![markup::Type::Markdown];
    let root = benches_dir().join("benchmark");
    let ignore_paths = vec![
        "benches/benchmark/markdown/ignore_me.md"
            .try_into()
            .unwrap(),
        "./benches/benchmark/markdown/ignore_me_dir"
            .try_into()
            .unwrap(),
    ];
    let ignore_links = vec![wildmatch::WildMatch::new("./doc/broken-local-link.doc")];
    let markup_files = markup::Type::find(root.as_path().into(), markup_types, ignore_paths)
        .await
        .unwrap();
    let config = Config {
        extractor: ExtractorConfig {
            markup_files,
            links: true,
            anchors: true,
            ignore_links,
        },
        links: Some(StreamIdent::StdOut),
        anchors: Some(StreamIdent::StdOut),
        result_format: result::Type::Json,
        ..Default::default()
    };
    let mut state = State::new(config);
    if let Err(err) = mle::run(&mut state).await {
        panic!("Test with custom root failed. {err:?}");
    }
}

#[tokio::test]
async fn end_to_end_different_root() {
    let markup_types = vec![markup::Type::Markdown];
    let root = benches_dir().join("different_root");
    let ignore_paths = vec![];
    let markup_files = markup::Type::find(root.as_path().into(), markup_types, ignore_paths)
        .await
        .unwrap();
    let config = Config {
        extractor: ExtractorConfig {
            markup_files,
            links: true,
            anchors: true,
            ..Default::default()
        },
        links: Some(StreamIdent::StdOut),
        anchors: Some(StreamIdent::StdOut),
        result_format: result::Type::Json,
        ..Default::default()
    };
    let mut state = State::new(config);
    if let Err(err) = mle::run(&mut state).await {
        panic!("Test with custom root failed. {err:?}");
    }
}
