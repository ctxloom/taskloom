//! The crossing ([`StoreCrossing`]): a store an older build wrote, in a
//! format this build cannot open, carried to this build's format. The
//! older build writes its export and fold digest beside its store
//! (`state.db.export.jsonl`, `state.db.digest.jsonl`: its
//! `manage store export` and `manage store fold-digest` on stdout, an
//! envelope a line); the import checks the export whole, lands it in a
//! fresh store beside the old one (`state.db.crossing`), and the swap moves
//! the old store aside whole (`state.db.pre-crossing`, never overwritten)
//! and the fresh one into its place. Nothing writes to the old store.

use std::io;
use std::path::{Path, PathBuf};

use angzarr_embedded::angzarr_store_sqlite::connect::{self, Settings};
use angzarr_embedded::angzarr_store_sqlite::SqliteStore;
use angzarr_store_transfer::{compare_digests, descriptor_pool, write_digest, Digested};
use coded_diagnostic::Report;
use file_system::Fs;
use ports::{Compared, FoldedStream, Imported, Standing, StoreCrossing};
use serde_json::Value;

use crate::{ported, real, release, report, restrict, sibling, stand, SqliteStores};
use crate::{StoreOpenError, COMPANIONS};

/// Beside a store, the older build's export of it, by the suffix on the
/// store's file name.
pub(crate) const EXPORT: &str = ".export.jsonl";

/// Beside a store, the older build's fold digest of it.
pub(crate) const DIGEST: &str = ".digest.jsonl";

/// Where the swap moves the old store.
const BACKUP: &str = ".pre-crossing";

/// The envelope type of each line of the older build's export, and of its
/// digest.
const EXPORT_TYPE: &str = "taskloom.cli.v1.StoreRecord";
const DIGEST_TYPE: &str = "taskloom.cli.v1.FoldDigest";

impl StoreCrossing for SqliteStores {
    async fn standing(&mut self, store: &Path) -> Result<Standing, Report> {
        let real = real(&*self.fs, store).map_err(|e| ported(&e.cause()))?;
        stand(&*self.fs, &real, store)
            .await
            .map_err(|e| ported(&e.cause()))
    }

    async fn import(
        &mut self,
        export: &Path,
        into: &Path,
        descriptors: &[&[u8]],
    ) -> Result<Imported, Report> {
        self.discard(into).await?;
        let records = unwrapped(&*self.fs, export, EXPORT_TYPE)?;
        let pool = descriptor_pool(descriptors).map_err(|e| Report::of(&e))?;
        // Checked whole before the fresh store is made: a refused export
        // leaves nothing beside the old store.
        let loaded =
            angzarr_store_transfer::check(records.as_slice(), &pool).map_err(|e| Report::of(&e))?;
        let real_into = real(&*self.fs, into).map_err(|e| ported(&e.cause()))?;
        let store = SqliteStore::over(
            connect::to_write(&real_into, &Settings::default())
                .await
                .map_err(|e| report(&e))?,
        );
        let landed = angzarr_store_transfer::import(&store, &pool, records.as_slice()).await;
        let closed = store.close().await;
        let landed = match (landed, closed) {
            (Ok(landed), Ok(())) => landed,
            (Err(e), _) => {
                self.discard(into).await?;
                return Err(Report::of(&e));
            }
            (Ok(_), Err(e)) => {
                self.discard(into).await?;
                return Err(report(&e));
            }
        };
        restrict(&*self.fs, into).map_err(|e| ported(&e.cause()))?;
        Ok(Imported {
            from: landed.from,
            records: loaded.rows.len() as u64,
        })
    }

    async fn compare(
        &mut self,
        digest: &Path,
        from: u32,
        folded: &[FoldedStream],
        descriptors: &[&[u8]],
    ) -> Result<Compared, Report> {
        let old = unwrapped(&*self.fs, digest, DIGEST_TYPE)?;
        let pool = descriptor_pool(descriptors).map_err(|e| Report::of(&e))?;
        let streams: Vec<Digested> = folded
            .iter()
            .map(|stream| Digested {
                cover: stream.cover.clone(),
                head: stream.head,
                state: stream.state.clone(),
            })
            .collect();
        let mut new = Vec::new();
        write_digest(&streams, &pool, &mut new).map_err(|e| Report::of(&e))?;
        let verdict = compare_digests(old.as_slice(), from, new.as_slice(), &pool)
            .map_err(|e| Report::of(&e))?;
        Ok(Compared {
            equal: verdict.equal,
            not_compared: verdict.not_compared,
            differ: verdict.differ,
        })
    }

    async fn swap(&mut self, store: &Path, crossed: &Path) -> Result<PathBuf, Report> {
        self.let_go(&[store, crossed]).await?;
        let fs = &*self.fs;
        let backup = sibling(store, BACKUP);
        fs.rename_noreplace(store, &backup)
            .map_err(|e| match e.kind() {
                io::ErrorKind::AlreadyExists => ported(
                    &StoreOpenError::BackupExists {
                        path: store.display().to_string(),
                        backup: backup.display().to_string(),
                    }
                    .cause(),
                ),
                _ => failed(store, &e),
            })?;
        for suffix in COMPANIONS {
            moved(fs, &sibling(store, suffix), &sibling(&backup, suffix))?;
        }
        fs.rename(crossed, store).map_err(|e| failed(crossed, &e))?;
        for suffix in COMPANIONS {
            moved(fs, &sibling(crossed, suffix), &sibling(store, suffix))?;
        }
        Ok(backup)
    }

    async fn discard(&mut self, crossed: &Path) -> Result<(), Report> {
        self.let_go(&[crossed]).await?;
        let fs = &*self.fs;
        let companions = COMPANIONS.iter().map(|suffix| sibling(crossed, suffix));
        for path in std::iter::once(crossed.to_path_buf()).chain(companions) {
            match fs.remove_file(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                removed => removed.map_err(|e| failed(&path, &e))?,
            }
        }
        Ok(())
    }
}

impl SqliteStores {
    /// The store held, closed first if it is any of `paths`: a file the
    /// crossing moves or removes is open nowhere in this process.
    async fn let_go(&mut self, paths: &[&Path]) -> Result<(), Report> {
        if let Some(held) = self.held.take() {
            if paths.contains(&held.path.as_path()) {
                release(held).await.map_err(|e| report(&e))?;
            } else {
                self.held = Some(held);
            }
        }
        Ok(())
    }
}

/// The file `from` moved to `to`, if there is one.
fn moved(fs: &dyn Fs, from: &Path, to: &Path) -> Result<(), Report> {
    match fs.rename(from, to) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        renamed => renamed.map_err(|e| failed(from, &e)),
    }
}

/// The older build's file at `path`, an envelope of `kind` a line, as the
/// bare lines the transfer reads: each envelope's value. Refused
/// ([`StoreOpenError::NotAnExport`]): a line that is no such envelope, or
/// one that carries an error.
fn unwrapped(fs: &dyn Fs, path: &Path, kind: &str) -> Result<Vec<u8>, Report> {
    let bytes = fs.read(path).map_err(|e| failed(path, &e))?;
    let mut lines = Vec::with_capacity(bytes.len());
    for (at, line) in bytes.split(|b| *b == b'\n').enumerate() {
        if line.is_empty() {
            continue;
        }
        let not_one = || {
            ported(
                &StoreOpenError::NotAnExport {
                    path: path.display().to_string(),
                    line: at as u64 + 1,
                    kind: kind.to_string(),
                }
                .cause(),
            )
        };
        let envelope: Value = serde_json::from_slice(line).map_err(|_| not_one())?;
        let value = envelope.get("value").filter(|v| !v.is_null());
        let value = match (&envelope["type"], &envelope["error"], value) {
            (Value::String(type_), Value::Null, Some(value)) if type_ == kind => value,
            _ => return Err(not_one()),
        };
        serde_json::to_writer(&mut lines, value).map_err(|_| not_one())?;
        lines.push(b'\n');
    }
    Ok(lines)
}

/// A crossing file at `path` that could not be read, moved or removed.
fn failed(path: &Path, error: &io::Error) -> Report {
    ported(
        &StoreOpenError::Crossing {
            path: path.display().to_string(),
            detail: error.to_string(),
        }
        .cause(),
    )
}
