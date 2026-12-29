// SPDX-FileCopyrightText: 2026 泠霫
//
// SPDX-License-Identifier: AGPL-3.0-or-later

use async_std::io::{self, WriteExt};
use async_trait::async_trait;
use serde::Serialize;
use serde_json::{Map, Value};

use super::{Anchor, AnchorRec, Config, Link, LinkRec, Type, Writer, WriterOpt};

pub struct Sink {
    links: Option<Document>,
    anchors: Option<Document>,
    shared: bool,
    extended: bool,
    flush: bool,
}

struct Document {
    writer: Writer,
    html: bool,
    table: Option<&'static str>,
}

fn turtle(
    row: &mut impl std::io::Write,
    kind: &str,
    fields: &Map<String, Value>,
) -> io::Result<()> {
    write!(row, "[] a mle:{kind}")?;
    for (key, value) in fields {
        // The records contain only strings, integers, booleans and optional
        // fragments. Their JSON literal syntax is also valid Turtle.
        if !value.is_null() {
            write!(row, " ;\n    mle:{key} {value}")?;
        }
    }
    writeln!(row, " .")
}

fn html_row(
    row: &mut impl std::io::Write,
    table: &mut Option<&'static str>,
    kind: &'static str,
    fields: &Map<String, Value>,
) -> io::Result<()> {
    if *table != Some(kind) {
        if table.replace(kind).is_some() {
            writeln!(row, "</tbody></table>")?;
        }
        write!(row, "<table><caption>{kind}s</caption><thead><tr>")?;
        for key in fields.keys() {
            write!(row, "<th scope=\"col\">{key}</th>")?;
        }
        writeln!(row, "</tr></thead><tbody>")?;
    }
    write!(row, "<tr>")?;
    for value in fields.values() {
        write!(row, "<td>")?;
        match value {
            Value::Null => {}
            Value::String(text) => {
                // Even link targets are plain text, never markup or active URLs.
                let escaped = text
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                write!(row, "{escaped}")?;
            }
            _ => write!(row, "{value}")?,
        }
        write!(row, "</td>")?;
    }
    writeln!(row, "</tr>")
}

impl Document {
    async fn open(format: Type, stream: WriterOpt) -> io::Result<Option<Self>> {
        let Some(mut writer) = stream else {
            return Ok(None);
        };
        let html = matches!(format, Type::Html);
        if html {
            writer
                .write_all(
                    b"<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
                <title>mle results</title></head><body>\n<h1>mle results</h1>\n",
                )
                .await?;
        } else {
            writer
                .write_all(b"@prefix mle: <https://github.com/hoijui/mle#> .\n")
                .await?;
        }
        Ok(Some(Self {
            writer,
            html,
            table: None,
        }))
    }

    async fn record(
        &mut self,
        kind: &'static str,
        record: impl Serialize,
        flush: bool,
    ) -> io::Result<()> {
        let value = serde_json::to_value(record)?;
        let fields = value
            .as_object()
            .ok_or_else(|| io::Error::other("Expected a record"))?;
        let mut row = Vec::new();
        if self.html {
            html_row(&mut row, &mut self.table, kind, fields)?;
        } else {
            turtle(&mut row, kind, fields)?;
        }
        self.writer.write_all(&row).await?;
        if flush {
            self.writer.flush().await?;
        }
        Ok(())
    }

    async fn close(&mut self) -> io::Result<()> {
        if self.html {
            if self.table.is_some() {
                self.writer.write_all(b"</tbody></table>\n").await?;
            }
            self.writer.write_all(b"</body></html>\n").await?;
        }
        self.writer.flush().await
    }
}

#[async_trait]
impl super::Sink for Sink {
    async fn init(
        format: Type,
        config: &Config,
        links: WriterOpt,
        anchors: WriterOpt,
    ) -> io::Result<Box<dyn super::Sink>> {
        Ok(Box::new(Self {
            links: Document::open(format, links).await?,
            anchors: Document::open(format, anchors).await?,
            shared: config.links == config.anchors,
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
        let dest = if self.shared {
            &mut self.links
        } else {
            &mut self.anchors
        };
        if let Some(doc) = dest {
            doc.record("Anchor", AnchorRec::new(anchor, self.extended), self.flush)
                .await?;
        }
        Ok(())
    }

    async fn finalize(&mut self) -> io::Result<()> {
        for doc in self.links.iter_mut().chain(&mut self.anchors) {
            doc.close().await?;
        }
        Ok(())
    }
}
