//! Why a project's store could not be opened, beyond what the store reports
//! itself. A third party's text (the OS's, through std's `io::Error`) is
//! the arg `ext_err_txt`, verbatim.

use std::fmt;

use coded_diagnostic::{code, Arg, Diagnostic};

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum StoreOpenError {
    /// The directory the database goes in could not be made.
    CreateDir { path: String, detail: String },
    /// The filesystem could not say where the database is on disk, for
    /// SQLite to open.
    Unplaced { path: String, detail: String },
    /// No runtime could be started to open the database and check it.
    NoRuntime { detail: String },
    /// The store at `path` was written before taskloom moved onto
    /// angzarr-embedded (annals-store-sql's): it is not migrated in place
    /// (the owner's ruling D2), but moved aside to `backup` and started
    /// afresh.
    PredatesEmbedded { path: String, backup: String },
    /// A store's export could not be written to its output.
    NoOutput { detail: String },
    /// The store's directory, file, log or shared memory at `path` could not
    /// be made its owner's alone (0700, 0600), so it is not opened.
    Restrict { path: String, detail: String },
    /// Another process holds the store's lock (`state.db.lock`) in a way
    /// that conflicts with this open, and did not give it up in the time
    /// this open waits (an ordinary open waits; a migration never does).
    /// `holder` is what the holder recorded of itself, if it recorded one.
    Held {
        lock: String,
        holder: Option<String>,
    },
    /// The store's lock could not be taken for a reason other than another
    /// holding it (a directory that cannot be written, a lock path that is
    /// no file).
    Lock { path: String, detail: String },
    /// The store at `path` was written by an older build, in a format this
    /// one cannot open: the older build writes its export to `export` and
    /// its fold digest to `digest`, beside it, for `store import` to carry
    /// it across. Never opened.
    NeedsExport {
        path: String,
        export: String,
        digest: String,
    },
    /// The store at `path` was written by an older build, and its export
    /// and digest are beside it: `store import` carries it across. Never
    /// opened.
    NeedsImport { path: String },
    /// The crossing would move the store at `path` aside to `backup`, and
    /// something is there already, which is never overwritten.
    BackupExists { path: String, backup: String },
    /// Line `line` of the file at `path` is not the older build's envelope
    /// of a record of the kind the crossing reads there (`kind`).
    NotAnExport {
        path: String,
        line: u64,
        kind: String,
    },
    /// A file of the crossing at `path` could not be read, moved or
    /// removed.
    Crossing { path: String, detail: String },
    /// A directory is where the store's file was: `manage migrate home`
    /// moved the list to taskloom's own directory and left this, with a
    /// note naming the new place (`note`), so that nothing starts an empty
    /// list here. Never opened, nothing made beside it.
    Moved { path: String, note: String },
    /// The store at `path` is being written by something that does not take
    /// its lock (a build before the lock), so it cannot be copied as it is
    /// committed: nothing was copied.
    InUse { path: String },
    /// The store at `path` could not be copied or its copy verified.
    Copy { path: String, detail: String },
}

/// The arg `holder` of [`StoreOpenError::Held`] where the holder left no
/// record: a key, not prose.
pub const HOLDER_UNKNOWN: &str = "unknown";

/// Its key, then each arg as ` name=value`, a value quoted where it would
/// not parse back: never English (angzarr decision 14.37), as
/// coded-diagnostic's errors display themselves.
impl fmt::Display for StoreOpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        coded_diagnostic::display(self, f)
    }
}

impl StoreOpenError {
    /// Its key: a literal, so angzarr-ports' cause can hold it.
    fn key(&self) -> &'static str {
        match self {
            StoreOpenError::CreateDir { .. } => code!("create-dir"),
            StoreOpenError::Unplaced { .. } => code!("unplaced"),
            StoreOpenError::NoRuntime { .. } => code!("no-runtime"),
            StoreOpenError::PredatesEmbedded { .. } => code!("predates-embedded"),
            StoreOpenError::NoOutput { .. } => code!("no-output"),
            StoreOpenError::Restrict { .. } => code!("restrict"),
            StoreOpenError::Held { .. } => code!("held"),
            StoreOpenError::Lock { .. } => code!("lock"),
            StoreOpenError::NeedsExport { .. } => code!("needs-export"),
            StoreOpenError::NeedsImport { .. } => code!("needs-import"),
            StoreOpenError::BackupExists { .. } => code!("backup-exists"),
            StoreOpenError::NotAnExport { .. } => code!("not-an-export"),
            StoreOpenError::Crossing { .. } => code!("crossing"),
            StoreOpenError::Moved { .. } => code!("moved"),
            StoreOpenError::InUse { .. } => code!("in-use"),
            StoreOpenError::Copy { .. } => code!("copy"),
        }
    }

    /// Its args, named by literals, so angzarr-ports' cause can hold them.
    fn named(&self) -> Vec<(&'static str, Arg)> {
        match self {
            StoreOpenError::CreateDir { path, detail }
            | StoreOpenError::Unplaced { path, detail }
            | StoreOpenError::Restrict { path, detail }
            | StoreOpenError::Lock { path, detail }
            | StoreOpenError::Crossing { path, detail }
            | StoreOpenError::Copy { path, detail } => vec![
                ("path", path.as_str().into()),
                ("ext_err_txt", detail.as_str().into()),
            ],
            StoreOpenError::NoRuntime { detail } | StoreOpenError::NoOutput { detail } => {
                vec![("ext_err_txt", detail.as_str().into())]
            }
            StoreOpenError::PredatesEmbedded { path, backup } => vec![
                ("path", path.as_str().into()),
                ("backup", backup.as_str().into()),
            ],
            StoreOpenError::NeedsExport {
                path,
                export,
                digest,
            } => vec![
                ("path", path.as_str().into()),
                ("export", export.as_str().into()),
                ("digest", digest.as_str().into()),
            ],
            StoreOpenError::NeedsImport { path } | StoreOpenError::InUse { path } => {
                vec![("path", path.as_str().into())]
            }
            StoreOpenError::Moved { path, note } => vec![
                ("path", path.as_str().into()),
                ("note", note.as_str().into()),
            ],
            StoreOpenError::BackupExists { path, backup } => vec![
                ("path", path.as_str().into()),
                ("backup", backup.as_str().into()),
            ],
            StoreOpenError::NotAnExport { path, line, kind } => vec![
                ("path", path.as_str().into()),
                ("line", (*line).into()),
                ("kind", kind.as_str().into()),
            ],
            StoreOpenError::Held { lock, holder } => vec![
                ("lock", lock.as_str().into()),
                ("holder", holder.as_deref().unwrap_or(HOLDER_UNKNOWN).into()),
            ],
        }
    }
}

impl Diagnostic for StoreOpenError {
    fn code(&self) -> &str {
        self.key()
    }

    fn args(&self) -> Vec<(&str, Arg)> {
        self.named()
    }
}

impl StoreOpenError {
    /// The error as angzarr-ports' cause, its code and args: how the
    /// angzarr-embedded store carries it in a `StoreError`.
    pub fn cause(&self) -> angzarr_ports::Cause {
        let args = self
            .named()
            .into_iter()
            .filter_map(|(name, arg)| match arg {
                Arg::Str(text) => Some((name, angzarr_ports::Arg::Str(text))),
                Arg::Uint(n) => Some((name, angzarr_ports::Arg::Uint(n))),
                _ => None,
            });
        angzarr_ports::Cause::new(self.key(), args)
    }
}

/// This crate's en-US messages, its name first: what an edge's catalog
/// embeds to render its diagnostics.
pub const EN_US: (&str, &str) = (
    env!("CARGO_PKG_NAME"),
    include_str!(concat!(env!("OUT_DIR"), "/en-US.ftl")),
);

/// One value of every error, for the catalog test.
#[cfg(any(test, feature = "test-support"))]
pub fn diagnostic_samples() -> Vec<Box<dyn Diagnostic>> {
    let path = || "/home/u/.ctxloom/projects/jolly-mute-magma".to_string();
    vec![
        Box::new(StoreOpenError::CreateDir {
            path: path(),
            detail: "permission denied".to_string(),
        }),
        Box::new(StoreOpenError::Unplaced {
            path: format!("{}/state.db", path()),
            detail: "not an absolute path: C:state.db".to_string(),
        }),
        Box::new(StoreOpenError::NoRuntime {
            detail: "too many open files".to_string(),
        }),
        Box::new(StoreOpenError::PredatesEmbedded {
            path: format!("{}/state.db", path()),
            backup: format!("{}/state.db.pre-embedded", path()),
        }),
        Box::new(StoreOpenError::NoOutput {
            detail: "broken pipe".to_string(),
        }),
        Box::new(StoreOpenError::Restrict {
            path: format!("{}/state.db-wal", path()),
            detail: "operation not permitted".to_string(),
        }),
        Box::new(StoreOpenError::Held {
            lock: format!("{}/state.db.lock", path()),
            holder: Some("4242 taskloom manage store migrate".to_string()),
        }),
        Box::new(StoreOpenError::Lock {
            path: format!("{}/state.db.lock", path()),
            detail: "permission denied".to_string(),
        }),
        Box::new(StoreOpenError::NeedsExport {
            path: format!("{}/state.db", path()),
            export: format!("{}/state.db.export.jsonl", path()),
            digest: format!("{}/state.db.digest.jsonl", path()),
        }),
        Box::new(StoreOpenError::NeedsImport {
            path: format!("{}/state.db", path()),
        }),
        Box::new(StoreOpenError::BackupExists {
            path: format!("{}/state.db", path()),
            backup: format!("{}/state.db.pre-crossing", path()),
        }),
        Box::new(StoreOpenError::NotAnExport {
            path: format!("{}/state.db.export.jsonl", path()),
            line: 3,
            kind: "taskloom.cli.v1.StoreRecord".to_string(),
        }),
        Box::new(StoreOpenError::Crossing {
            path: format!("{}/state.db.crossing", path()),
            detail: "no space left on device".to_string(),
        }),
        Box::new(StoreOpenError::Moved {
            path: format!("{}/state.db", path()),
            note: format!("{}/state.db/README.txt", path()),
        }),
        Box::new(StoreOpenError::InUse {
            path: format!("{}/state.db", path()),
        }),
        Box::new(StoreOpenError::Copy {
            path: format!("{}/state.db", path()),
            detail: "database disk image is malformed".to_string(),
        }),
    ]
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
