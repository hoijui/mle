// SPDX-FileCopyrightText: 2026 mle contributors
//
// SPDX-License-Identifier: AGPL-3.0-or-later

use async_std::io::{self, WriteExt};
use async_trait::async_trait;
use cli_utils::StreamIdent;
use serde::Serialize;
use serde_json::{Map, Value};
use std::fmt::Write as _;

use crate::{anchor::Anchor, config::Tool as Config, link::Link};

use super::{AnchorRec, LinkRec, Type, Writer, WriterOpt};

const TURTLE_HEADER: &str = "@prefix mle: <https://github.com/hoijui/mle#> .\n";
const HTML_HEADER: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Links and anchors</title>
</head>
<body>
<h1>Links and anchors</h1>
"#;
const TABLE_END: &str = "</tbody></table>\n";

// Use the same field names as CSV and JSON, in reading order for HTML.
const COLUMNS: &[(&str, &str)] = &[
    ("src_file", "File"),
    ("src_line", "Line"),
    ("src_column", "Column"),
    ("src_is_file_system", "Source is file"),
    ("src_is_url", "Source is URL"),
    ("src_is_local", "Source is local"),
    ("src_is_remote", "Source is remote"),
    ("trg_link", "Target"),
    ("trg_fragment", "Fragment"),
    ("trg_is_file_system", "Target is file"),
    ("trg_is_url", "Target is URL"),
    ("trg_is_local", "Target is local"),
    ("trg_is_remote", "Target is remote"),
    ("name", "Name"),
    ("type", "Type"),
];

fn turtle(kind: &str, fields: &Map<String, Value>) -> String {
    let mut row = format!("\n[] a mle:{kind}");
    for (key, value) in fields {
        if !value.is_null() {
            // serde_json's quoted strings, integers and booleans are valid Turtle literals.
            write!(row, " ;\n    mle:{key} {value}").unwrap();
        }
    }
    row.push_str(" .\n");
    row
}

fn html_text(text: &str, output: &mut String) {
    for ch in text.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            _ => output.push(ch),
        }
    }
}

fn html(
    table: &mut Option<&'static str>,
    kind: &'static str,
    fields: &Map<String, Value>,
) -> String {
    let mut row = String::new();
    let columns = COLUMNS
        .iter()
        .filter_map(|(key, title)| fields.get(*key).map(|value| (title, value)));
    if *table != Some(kind) {
        if table.replace(kind).is_some() {
            row.push_str(TABLE_END);
        }
        writeln!(row, "<table><caption>{kind}s</caption>").unwrap();
        row.push_str("<thead><tr>");
        for (title, _) in columns.clone() {
            write!(row, r#"<th scope="col">{title}</th>"#).unwrap();
        }
        row.push_str("</tr></thead>\n<tbody>\n");
    }
    row.push_str("<tr>");
    for (_, value) in columns {
        match value {
            // An absent fragment (page.md) differs from an empty one (page.md#).
            Value::Null => row.push_str("<td data-missing></td>"),
            Value::String(text) => {
                row.push_str("<td>");
                html_text(text, &mut row);
                row.push_str("</td>");
            }
            _ => write!(row, "<td>{value}</td>").unwrap(),
        }
    }
    row.push_str("</tr>\n");
    row
}

struct Document {
    writer: Writer,
    format: Type,
    table: Option<&'static str>,
}

impl Document {
    async fn open(stream: WriterOpt, format: Type) -> io::Result<Option<Self>> {
        let Some(mut writer) = stream else {
            return Ok(None);
        };
        let header = match format {
            Type::Html => HTML_HEADER,
            Type::RdfTurtle => TURTLE_HEADER,
            _ => unreachable!(),
        };
        writer.write_all(header.as_bytes()).await?;
        Ok(Some(Self {
            writer,
            format,
            table: None,
        }))
    }

    async fn record(
        &mut self,
        kind: &'static str,
        record: impl Serialize,
        flush: bool,
    ) -> io::Result<()> {
        let Value::Object(fields) = serde_json::to_value(record)? else {
            unreachable!("Link and anchor records are structs");
        };
        let row = match self.format {
            Type::Html => html(&mut self.table, kind, &fields),
            Type::RdfTurtle => turtle(kind, &fields),
            _ => unreachable!(),
        };
        self.writer.write_all(row.as_bytes()).await?;
        if flush {
            self.writer.flush().await?;
        }
        Ok(())
    }

    async fn finish(&mut self) -> io::Result<()> {
        if matches!(self.format, Type::Html) {
            let end = if self.table.is_some() {
                TABLE_END
            } else {
                "<p>No links or anchors found.</p>\n"
            };
            self.writer.write_all(end.as_bytes()).await?;
            self.writer.write_all(b"</body>\n</html>\n").await?;
        }
        self.writer.flush().await
    }
}

// Check after opening the links file, so even a new file can be recognized via an alias.
pub(super) async fn shared_output(config: &Config) -> bool {
    if config.links == config.anchors {
        return true;
    }
    let (Some(StreamIdent::Path(links, false)), Some(StreamIdent::Path(anchors, false))) =
        (&config.links, &config.anchors)
    else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!(
            (links.as_path().metadata().await, anchors.as_path().metadata().await),
            (Ok(a), Ok(b)) if a.dev() == b.dev() && a.ino() == b.ino()
        )
    }
    #[cfg(not(unix))]
    {
        matches!(
            (links.as_path().canonicalize().await, anchors.as_path().canonicalize().await),
            (Ok(a), Ok(b)) if a == b
        )
    }
}

pub struct Sink {
    links: Option<Document>,
    anchors: Option<Document>,
    combined: bool,
    extended: bool,
    flush: bool,
}

#[async_trait]
impl super::Sink for Sink {
    async fn init(
        format: Type,
        config: &Config,
        links_stream: WriterOpt,
        anchors_stream: WriterOpt,
    ) -> io::Result<Box<dyn super::Sink>> {
        Ok(Box::new(Self {
            combined: config.anchors.is_some() && anchors_stream.is_none(),
            links: Document::open(links_stream, format).await?,
            anchors: Document::open(anchors_stream, format).await?,
            extended: config.result_extended,
            flush: config.result_flush,
        }))
    }

    async fn sink_link(&mut self, link: &Link) -> io::Result<()> {
        if let Some(doc) = &mut self.links {
            doc.record("Link", LinkRec::new(link, self.extended), self.flush)
                .await?;
        }
        Ok(())
    }

    async fn sink_anchor(&mut self, anchor: &Anchor) -> io::Result<()> {
        let stream = if self.combined {
            &mut self.links
        } else {
            &mut self.anchors
        };
        if let Some(doc) = stream {
            doc.record("Anchor", AnchorRec::new(anchor, self.extended), self.flush)
                .await?;
        }
        Ok(())
    }

    async fn finalize(&mut self) -> io::Result<()> {
        if let Some(doc) = &mut self.links {
            doc.finish().await?;
        }
        if let Some(doc) = &mut self.anchors {
            doc.finish().await?;
        }
        Ok(())
    }
}
