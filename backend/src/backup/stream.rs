//! Restoring a backup a row at a time, without reading its data into
//! memory whole. Since 0.8.0 a backup writes its tables one after another,
//! in the order they go back (each after the tables it points to), so the
//! rows can go into the database as they are read.
//!
//! The data is read twice. The first time ([`scan`]) checks it all, as
//! [`super::restore::check`] checks a backup read whole, and keeps only
//! counts, which columns each table has, the saved secrets and the files
//! the rows name. The second time ([`insert`]) puts the rows in. A backup
//! whose tables aren't in that order (one made before 0.8.0), or that
//! needs a table worked out from others (from before dryers had their own
//! list, or before spools could have several NFC tags), is read whole
//! instead: [`scan`] says so with [`NotStreamable`].

use super::{
    DATA_FILE, FORMAT, SavedSecret, TABLES, Table, VERSION, from_json, photo_name_ok,
    restore::{RETIRED, RETIRED_COLUMNS, Unlocked, insert_rows, open_zip},
};
use crate::db::{Arg, Tx};
use anyhow::{Context, Result, anyhow, bail};
use chrono::{DateTime, Utc};
use serde::de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    io::{BufReader, Read},
    path::Path,
};

/// How many rows go to the database at a time.
const BATCH: usize = 500;

/// What [`scan`] stops with for a backup to be read whole instead.
#[derive(Debug)]
pub(super) struct NotStreamable;

impl fmt::Display for NotStreamable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("this backup is read whole")
    }
}

impl std::error::Error for NotStreamable {}

/// What one reading of the data hears, in the order the file has it.
trait Sink {
    /// The backup's own fields, before its tables.
    fn header(&mut self, created_at: DateTime<Utc>) -> Result<()>;
    fn table(&mut self, name: &str) -> Result<()>;
    fn row(&mut self, row: Map<String, Value>) -> Result<()>;
    fn secrets(&mut self, secrets: Vec<SavedSecret>) -> Result<()>;
}

/// Reads `rollcall.json` from `reader`, telling `sink` of each part.
fn read<R: Read, S: Sink>(reader: R, sink: &mut S) -> Result<()> {
    let mut failed = None;
    let mut de =
        serde_json::Deserializer::from_reader(BufReader::with_capacity(256 * 1024, reader));
    let read = de::Deserializer::deserialize_map(
        &mut de,
        Top {
            sink,
            failed: &mut failed,
        },
    )
    .and_then(|()| de.end());
    match (read, failed) {
        (_, Some(e)) => Err(e),
        (Err(e), None) => Err(e).context("reading the backup's data"),
        (Ok(()), None) => Ok(()),
    }
}

/// A sink's error, kept to give back in full, and the stop it makes.
fn stop<E: de::Error>(failed: &mut Option<anyhow::Error>, e: anyhow::Error) -> E {
    *failed = Some(e);
    E::custom("stopped")
}

struct Top<'a, S> {
    sink: &'a mut S,
    failed: &'a mut Option<anyhow::Error>,
}

impl<'de, S: Sink> Visitor<'de> for Top<'_, S> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a Rollcall backup")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        let (mut format, mut version, mut created_at) = (None::<String>, None::<u32>, None);
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "format" => format = Some(map.next_value()?),
                "version" => version = Some(map.next_value()?),
                "created_at" => created_at = Some(map.next_value()?),
                "tables" => {
                    // A backup's own fields come first, so it's checked to
                    // be one this version restores before its rows are
                    // read. One written in name order (before 0.8.0) has
                    // some after: it's read whole, and checked then.
                    let (Some(format), Some(version), Some(at)) = (&format, version, created_at)
                    else {
                        return Err(stop(self.failed, NotStreamable.into()));
                    };
                    if format != FORMAT {
                        return Err(stop(self.failed, anyhow!("this isn't a Rollcall backup")));
                    }
                    if version > VERSION {
                        return Err(stop(
                            self.failed,
                            anyhow!(
                                "this backup is from a newer version of Rollcall; update Rollcall first"
                            ),
                        ));
                    }
                    self.sink.header(at).map_err(|e| stop(self.failed, e))?;
                    map.next_value_seed(Tables {
                        sink: &mut *self.sink,
                        failed: &mut *self.failed,
                    })?;
                }
                "secrets" => {
                    let secrets: Vec<SavedSecret> = map.next_value()?;
                    self.sink
                        .secrets(secrets)
                        .map_err(|e| stop(self.failed, e))?;
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(())
    }
}

struct Tables<'a, S> {
    sink: &'a mut S,
    failed: &'a mut Option<anyhow::Error>,
}

impl<'de, S: Sink> DeserializeSeed<'de> for Tables<'_, S> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de, S: Sink> Visitor<'de> for Tables<'_, S> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("the backup's tables")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(name) = map.next_key::<String>()? {
            self.sink.table(&name).map_err(|e| stop(self.failed, e))?;
            map.next_value_seed(Rows {
                sink: &mut *self.sink,
                failed: &mut *self.failed,
            })?;
        }
        Ok(())
    }
}

struct Rows<'a, S> {
    sink: &'a mut S,
    failed: &'a mut Option<anyhow::Error>,
}

impl<'de, S: Sink> DeserializeSeed<'de> for Rows<'_, S> {
    type Value = ();

    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de, S: Sink> Visitor<'de> for Rows<'_, S> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a table's rows")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while let Some(row) = seq.next_element::<Map<String, Value>>()? {
            self.sink.row(row).map_err(|e| stop(self.failed, e))?;
        }
        Ok(())
    }
}

/// The data of a backup to stream, as checked by [`scan`].
#[derive(Debug, Default)]
pub(super) struct Scan {
    pub created_at: DateTime<Utc>,
    /// Every table in the file, in its order, and how many rows it has.
    pub tables: Vec<(String, usize)>,
    /// The columns each table's rows have, in the table's own order.
    pub columns: HashMap<&'static str, Vec<&'static str>>,
    pub secrets: Vec<SavedSecret>,
    /// The photos (`photos/…`) and model files (`models/…`) the rows name.
    pub files: Vec<String>,
}

impl Scan {
    /// How many rows the file has of `table`.
    pub fn count(&self, table: &str) -> usize {
        self.tables
            .iter()
            .filter(|(t, _)| t == table)
            .map(|(_, n)| n)
            .sum()
    }

    fn has(&self, table: &str) -> bool {
        self.tables.iter().any(|(t, _)| t == table)
    }
}

/// The first reading: checks every table and row as a restore would,
/// keeping no rows.
struct Scanner {
    scan: Scan,
    /// The table being read (none for one this version no longer has), and
    /// its place in [`TABLES`].
    current: Option<(&'static Table, usize)>,
    /// The place in [`TABLES`] of the last table read.
    last: usize,
    present: HashMap<&'static str, HashSet<&'static str>>,
}

impl Sink for Scanner {
    fn header(&mut self, created_at: DateTime<Utc>) -> Result<()> {
        self.scan.created_at = created_at;
        Ok(())
    }

    fn table(&mut self, name: &str) -> Result<()> {
        self.scan.tables.push((name.to_string(), 0));
        let Some(at) = TABLES.iter().position(|t| t.name == name) else {
            if RETIRED.contains(&name) {
                self.current = None;
                return Ok(());
            }
            bail!(
                "this backup has a table this version of Rollcall doesn't know ({name}); update Rollcall first"
            );
        };
        // Out of the order the tables go back in: read it whole.
        if at < self.last {
            return Err(NotStreamable.into());
        }
        self.last = at;
        self.current = Some((&TABLES[at], at));
        Ok(())
    }

    fn row(&mut self, mut row: Map<String, Value>) -> Result<()> {
        let count = &mut self.scan.tables.last_mut().expect("a table").1;
        *count += 1;
        let n = *count;
        let Some((t, _)) = self.current else {
            return Ok(());
        };
        if t.name == "notification_channels"
            && let Some(secret) = older_channel_url(&mut row)
        {
            self.scan.secrets.push(secret);
        }
        let present = self.present.entry(t.name).or_default();
        for (col, value) in &row {
            if RETIRED_COLUMNS.contains(&(t.name, col.as_str())) {
                continue;
            }
            let Some((c, kind)) = t.columns.iter().find(|(c, _)| c == col) else {
                bail!(
                    "this backup has a column this version of Rollcall doesn't know ({}.{col}); update Rollcall first",
                    t.name
                );
            };
            from_json(*kind, value).with_context(|| format!("{} row {n}, {c}", t.name))?;
            present.insert(c);
        }
        self.files_of(t.name, &row)
    }

    fn secrets(&mut self, secrets: Vec<SavedSecret>) -> Result<()> {
        self.scan.secrets.extend(secrets);
        Ok(())
    }
}

impl Scanner {
    /// Checks the names of the files a row names, and notes them.
    fn files_of(&mut self, table: &str, row: &Map<String, Value>) -> Result<()> {
        let text = |k: &str| row.get(k).and_then(Value::as_str);
        match table {
            "photos" => {
                let name = text("file_name").unwrap_or("");
                if !photo_name_ok(name) {
                    bail!("this backup has a photo with an unexpected file name ({name})");
                }
                self.scan.files.push(format!("photos/{name}"));
            }
            "model_files" => {
                let name = text("file_name").unwrap_or("");
                let upload = text("source") == Some("upload");
                let ok = if upload {
                    photo_name_ok(name)
                } else {
                    crate::model_files::safe_relative(name).is_some()
                };
                if !ok {
                    bail!("this backup has a model file with an unexpected name ({name})");
                }
                if upload {
                    self.scan.files.push(format!("models/{name}"));
                }
            }
            "models" => {
                if let Some(name) = text("thumbnail") {
                    if !photo_name_ok(name) {
                        bail!("this backup has a model picture with an unexpected name ({name})");
                    }
                    self.scan.files.push(format!("models/{name}"));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// A notification channel's address in its row, as a backup from before
/// it was a saved secret has it: taken out, as a secret to put back.
pub(super) fn older_channel_url(row: &mut Map<String, Value>) -> Option<SavedSecret> {
    let url = row.remove("url");
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .and_then(|id| id.parse().ok());
    match (url, id) {
        (Some(Value::String(url)), Some(id)) => Some(SavedSecret {
            table: "notification_channels".into(),
            column: "url".into(),
            row: Some(id),
            value: url,
        }),
        _ => None,
    }
}

/// Reads and checks the backup's data a row at a time (see the module's
/// notes). [`NotStreamable`] when it's to be read whole instead.
pub(super) fn scan(path: &Path, unlocked: &Unlocked) -> Result<Scan> {
    let mut zip = open_zip(path, unlocked)?;
    let entry = zip
        .by_name(DATA_FILE)
        .map_err(|_| anyhow!("this isn't a Rollcall backup (no {DATA_FILE})"))?;
    scan_from(entry)
}

fn scan_from<R: Read>(reader: R) -> Result<Scan> {
    let mut scanner = Scanner {
        scan: Scan::default(),
        current: None,
        last: 0,
        present: HashMap::new(),
    };
    read(reader, &mut scanner)?;
    let Scanner {
        mut scan, present, ..
    } = scanner;
    // Tables worked out from others: read whole.
    if !scan.has("spool_tags") || (scan.has("drying_sessions") && !scan.has("dryers")) {
        return Err(NotStreamable.into());
    }
    if scan.count("users") == 0 {
        bail!("this backup has no accounts");
    }
    for t in TABLES {
        let have = present.get(t.name);
        let cols = t
            .columns
            .iter()
            .map(|(c, _)| *c)
            .filter(|c| have.is_some_and(|h| h.contains(c)))
            .collect();
        scan.columns.insert(t.name, cols);
    }
    Ok(scan)
}

/// One lot of rows to put in.
struct Batch {
    table: &'static Table,
    /// The number of its first row in the table, from 1.
    first: usize,
    rows: Vec<Vec<Arg>>,
}

/// The second reading: turns the rows into values, a batch at a time.
struct Loader<'a, F> {
    columns: &'a HashMap<&'static str, Vec<&'static str>>,
    current: Option<&'static Table>,
    batch: Vec<Vec<Arg>>,
    first: usize,
    send: F,
}

impl<F: FnMut(Batch) -> Result<()>> Loader<'_, F> {
    fn flush(&mut self) -> Result<()> {
        if let Some(table) = self.current
            && !self.batch.is_empty()
        {
            let rows = std::mem::take(&mut self.batch);
            let first = self.first;
            self.first += rows.len();
            (self.send)(Batch { table, first, rows })?;
        }
        Ok(())
    }
}

impl<F: FnMut(Batch) -> Result<()>> Sink for Loader<'_, F> {
    fn header(&mut self, _: DateTime<Utc>) -> Result<()> {
        Ok(())
    }

    fn table(&mut self, name: &str) -> Result<()> {
        self.flush()?;
        self.current = TABLES.iter().find(|t| t.name == name);
        self.first = 1;
        Ok(())
    }

    fn row(&mut self, mut row: Map<String, Value>) -> Result<()> {
        let Some(t) = self.current else {
            return Ok(());
        };
        if t.name == "notification_channels" {
            row.remove("url");
        }
        let n = self.first + self.batch.len();
        let values = self.columns[t.name]
            .iter()
            .map(|c| {
                let kind = t.columns.iter().find(|(k, _)| k == c).expect("a column").1;
                from_json(kind, row.get(*c).unwrap_or(&Value::Null))
                    .with_context(|| format!("{} row {n}, {c}", t.name))
            })
            .collect::<Result<Vec<_>>>()?;
        self.batch.push(values);
        if self.batch.len() >= BATCH {
            self.flush()?;
        }
        Ok(())
    }

    fn secrets(&mut self, _: Vec<SavedSecret>) -> Result<()> {
        self.flush()
    }
}

/// Reads the rows from `reader` into batches for `send`.
fn load_from<R: Read>(
    reader: R,
    columns: &HashMap<&'static str, Vec<&'static str>>,
    send: impl FnMut(Batch) -> Result<()>,
) -> Result<()> {
    let mut loader = Loader {
        columns,
        current: None,
        batch: Vec::new(),
        first: 1,
        send,
    };
    read(reader, &mut loader)?;
    loader.flush()
}

/// Puts the rows of the backup [`scan`] read into the emptied tables, as
/// they're read again. The reading happens on its own thread, a few
/// batches ahead of the database.
pub(super) async fn insert(
    tx: &mut Tx,
    path: &Path,
    unlocked: &Unlocked,
    scan: &Scan,
) -> Result<()> {
    let (send, mut batches) = tokio::sync::mpsc::channel::<Batch>(4);
    let (path, unlocked, columns) = (path.to_path_buf(), unlocked.clone(), scan.columns.clone());
    let reading = tokio::task::spawn_blocking(move || -> Result<()> {
        let mut zip = open_zip(&path, &unlocked)?;
        let entry = zip
            .by_name(DATA_FILE)
            .map_err(|_| anyhow!("this isn't a Rollcall backup (no {DATA_FILE})"))?;
        load_from(entry, &columns, |batch| {
            // The database side stopped: its error is the one to give.
            send.blocking_send(batch)
                .map_err(|_| anyhow!("the restore stopped"))
        })
    });
    let mut written = Ok(());
    while let Some(b) = batches.recv().await {
        let cols = &scan.columns[b.table.name];
        if let Err(e) = insert_rows(tx, b.table, cols, &b.rows, b.first).await {
            written = Err(e);
            break;
        }
    }
    drop(batches);
    let read = reading.await.map_err(anyhow::Error::from)?;
    written?;
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backup(tables: &[(&str, &str)]) -> String {
        let tables: Vec<String> = tables
            .iter()
            .map(|(name, rows)| format!("\"{name}\":{rows}"))
            .collect();
        format!(
            r#"{{"format":"{FORMAT}","version":{VERSION},"created_at":"2026-12-01T00:00:00Z","database":"sqlite","tables":{{{}}}}}"#,
            tables.join(",")
        )
    }

    const USER: &str = r#"[{"id":"00000000-0000-0000-0000-000000000001","username":"a"}]"#;

    #[test]
    fn tables_in_their_order_stream() {
        let scan = scan_from(backup(&[("users", USER), ("spool_tags", "[]")]).as_bytes()).unwrap();
        assert_eq!(scan.count("users"), 1);
        assert_eq!(scan.columns["users"], vec!["id", "username"]);
        assert!(scan.columns["spools"].is_empty());
    }

    #[test]
    fn tables_out_of_order_are_read_whole() {
        let e = scan_from(backup(&[("spool_tags", "[]"), ("users", USER)]).as_bytes()).unwrap_err();
        assert!(e.is::<NotStreamable>(), "{e:#}");
    }

    #[test]
    fn tables_worked_out_from_others_are_read_whole() {
        // Before spools could have several NFC tags.
        let e = scan_from(backup(&[("users", USER)]).as_bytes()).unwrap_err();
        assert!(e.is::<NotStreamable>(), "{e:#}");
    }

    #[test]
    fn a_newer_backup_is_refused_before_its_rows() {
        let text = backup(&[("users", USER), ("spool_tags", "[]")]).replace(
            &format!("\"version\":{VERSION}"),
            &format!("\"version\":{}", VERSION + 1),
        );
        let e = scan_from(text.as_bytes()).unwrap_err();
        assert!(e.to_string().contains("newer version"), "{e:#}");
    }

    #[test]
    fn an_unknown_column_is_refused() {
        let users = r#"[{"id":"00000000-0000-0000-0000-000000000001","username":"a","shoe":1}]"#;
        let e =
            scan_from(backup(&[("users", users), ("spool_tags", "[]")]).as_bytes()).unwrap_err();
        assert!(e.to_string().contains("(users.shoe)"), "{e:#}");
    }

    #[test]
    fn rows_come_in_batches_with_their_numbers() {
        let users: Vec<String> = (1..=BATCH + 2)
            .map(|i| format!(r#"{{"id":"00000000-0000-0000-0000-{i:012}","username":"u{i}"}}"#))
            .collect();
        let users = format!("[{}]", users.join(","));
        let text = backup(&[("users", &users), ("spool_tags", "[]")]);
        let scan = scan_from(text.as_bytes()).unwrap();
        let mut got = Vec::new();
        load_from(text.as_bytes(), &scan.columns, |b| {
            got.push((b.table.name, b.first, b.rows.len()));
            Ok(())
        })
        .unwrap();
        assert_eq!(got, vec![("users", 1, BATCH), ("users", BATCH + 1, 2)]);
    }
}
