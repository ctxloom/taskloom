//! The registry file: its schema read and written, strictly: a key this
//! version does not know is refused, and so is a version it does not read,
//! through tidemark's YAML form: a read migrates in memory and never
//! writes, a write stamps the current version and keeps every byte it does
//! not change.

use std::path::{Path, PathBuf};

presentation::english_for!(&[
    crate::EN_US.1,
    file_lock::EN_US.1,
    tidemark_files::EN_US.1,
    tidemark::EN_US.1
]);

use file_system::{Fs, Open, Perms, Rooted};

use coded_diagnostic::Diagnostic;
use os::Mode;

use super::{
    from_lock, load, lock_within, path, save, write_atomically, Index, LOCK_WAIT, SCHEMA_VERSION,
};
use crate::RegistryError;

/// Whether the registry lock at `lock_file` comes free within the wait a
/// change allows, as it must once its guard is dropped. Not at once: flock
/// is per open file description, and a child another thread here forks
/// (git, for the worktree tests) shares every descriptor until it execs.
fn released(fs: &dyn Fs, lock_file: &Path) -> bool {
    file_lock::lock_within(fs, lock_file, LOCK_WAIT).is_ok()
}

/// The lock, waited for as a change waits.
pub(crate) fn lock(fs: &dyn Fs, path: &Path) -> Result<super::Locked, RegistryError> {
    lock_within(fs, path, LOCK_WAIT)
}

/// A filesystem of the test's own, and a directory on it.
fn at() -> (Rooted, PathBuf) {
    let fs = Rooted::temp().unwrap();
    let dir = os::fixture("/d");
    fs.create_dir_all(&dir, Mode::DIR).unwrap();
    (fs, dir)
}

/// An empty filesystem: nothing on it resolves.
fn nowhere() -> Rooted {
    Rooted::temp().unwrap()
}

fn put(fs: &dyn Fs, path: &Path, text: &str) {
    fs.write_atomic(path, text.as_bytes(), Perms::Exact(Mode::FILE))
        .unwrap();
}

/// A registry as Go's yaml.v3 writes it (its sequence items not indented),
/// one entry seen and one not.
const GO_WRITTEN: &str = "\
schema_version: 1
projects:
- project_id: jolly-mute-magma
  path: /tmp/ctxloom-smoke
  created_at: 2026-06-10T02:35:20.837009562Z
  last_seen_at: 2026-06-10T02:35:20.837009562Z
- project_id: high-tight-gulf
  path: /work/main
  created_at: 2026-06-10T02:42:33.650686047Z
";

/// The error `load` of `text` is refused with.
fn refused(text: &str) -> RegistryError {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    put(&fs, &file, text);
    load(&fs, &file).unwrap_err()
}

/// The code a tidemark-files error has: its crate's name, then `suffix`.
fn files_code(suffix: &str) -> String {
    format!("{}-{suffix}", tidemark_files::EN_US.0)
}

#[test]
fn test_the_registry_is_under_the_data_dirs_projects() {
    assert_eq!(
        path("/home/u/.ctxloom".as_ref()),
        std::path::Path::new("/home/u/.ctxloom/projects/index.yaml")
    );
}

#[test]
fn test_a_registry_go_wrote_is_read_with_each_entry() {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    put(&fs, &file, GO_WRITTEN);
    let index = load(&fs, &file).unwrap();
    assert_eq!(index.schema_version, SCHEMA_VERSION);
    assert_eq!(
        index.id_for(&fs, Path::new("/work/main")),
        Some("high-tight-gulf")
    );
    assert_eq!(
        index.id_for(&fs, Path::new("/tmp/ctxloom-smoke")),
        Some("jolly-mute-magma")
    );
    assert_eq!(index.id_for(&fs, Path::new("/elsewhere")), None);
    assert!(index.holds("high-tight-gulf"));
    assert!(!index.holds("other"));
    assert_eq!(index.projects[1].last_seen_at, "", "absent: empty");
}

// Strict for all: a key this version does not know, in an entry or at the
// root, is refused naming the key, not kept.
#[test]
fn test_a_key_this_version_does_not_know_is_refused() {
    let entry = GO_WRITTEN.replace("  path: /work/main\n", "  path: /work/main\n  note: kept\n");
    let error = refused(&entry);
    assert!(error.english().contains("note"), "{}", error.english());
    let root = format!("{GO_WRITTEN}later: field\n");
    let error = refused(&root);
    assert!(error.english().contains("later"), "{}", error.english());
}

// A version this registry does not read is refused, typed: a newer one is
// the migration's `too-new`, stamped as a word it is no version at all.
#[test]
fn test_a_newer_registry_is_refused_typed() {
    let newer = GO_WRITTEN.replace("schema_version: 1", "schema_version: 3");
    let error = refused(&newer);
    assert_eq!(error.code(), files_code("migrate"), "{error}");
    assert!(
        error
            .english()
            .contains("the document is version 3, newer than the 2 this build reads"),
        "{}",
        error.english()
    );
    let word = GO_WRITTEN.replace("schema_version: 1", "schema_version: one");
    assert_eq!(refused(&word).code(), files_code("migrate"));
}

const UNSTAMPED: &str = "\
projects:
- project_id: jolly-mute-magma
  path: /tmp/ctxloom-smoke
  created_at: 2026-06-10T02:35:20.837009562Z
  last_seen_at: 2026-06-10T02:35:20.837009562Z
- project_id: high-tight-gulf
  path: /work/main
  created_at: 2026-06-10T02:42:33.650686047Z
";

// A registry with no stamp is version 0 (tidemark's rule), and the step
// 0 -> 1 is the stamp alone: its entries are as written. A read migrates in
// memory and never writes: the file keeps its bytes and no backup is made.
#[test]
fn test_a_registry_with_no_stamp_is_version_zero_and_a_read_writes_nothing() {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    put(&fs, &file, UNSTAMPED);
    let index = load(&fs, &file).unwrap();
    assert_eq!(index.schema_version, SCHEMA_VERSION);
    assert_eq!(index.projects, load_go_written().projects, "as if stamped");
    assert_eq!(fs.read_to_string(&file).unwrap(), UNSTAMPED);
    assert!(!fs.exists(&dir.join("index.yaml.pre-0")).unwrap());
}

// 1 -> 2 is the stamp alone, the entries holding no aliases: a version-1
// file (what every taskloom before aliases wrote) is read, never refused,
// and a read writes nothing.
#[test]
fn test_a_version_one_registry_is_read_with_no_aliases_and_a_read_writes_nothing() {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    put(&fs, &file, GO_WRITTEN);
    let index = load(&fs, &file).unwrap();
    assert_eq!(index.schema_version, 2);
    assert_eq!(index.projects.len(), 2);
    assert!(index.aliases.is_empty());
    assert_eq!(fs.read_to_string(&file).unwrap(), GO_WRITTEN);
    assert!(!fs.exists(&dir.join("index.yaml.pre-1")).unwrap());
}

// A write taskloom makes anyway carries a version-1 file up to 2 and keeps
// the bytes it replaced as the version-1 backup.
#[test]
fn test_a_write_carries_a_version_one_registry_up_and_backs_it_up() {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    put(&fs, &file, GO_WRITTEN);
    let mut index = load(&fs, &file).unwrap();
    index.register("calm-otter-fox", "/new");
    save(&fs, &file, &index).unwrap();
    let text = fs.read_to_string(&file).unwrap();
    assert!(text.contains("schema_version: 2"), "{text}");
    assert_eq!(
        fs.read_to_string(&dir.join("index.yaml.pre-1")).unwrap(),
        GO_WRITTEN
    );
    assert_eq!(load(&fs, &file).unwrap(), index);
}

// An alias is a project's earlier id and the id it resolves to now: the
// table is written and read back, and an empty one leaves no key.
#[test]
fn test_the_aliases_are_written_and_read_back() {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    let mut index = Index::default();
    index.register("new-id", "/work/main");
    save(&fs, &file, &index).unwrap();
    assert!(!fs.read_to_string(&file).unwrap().contains("aliases"));
    index
        .aliases
        .insert("old-id".to_string(), "new-id".to_string());
    save(&fs, &file, &index).unwrap();
    let text = fs.read_to_string(&file).unwrap();
    assert_eq!(text.matches("aliases").count(), 1, "{text}");
    assert_eq!(load(&fs, &file).unwrap(), index);
}

#[test]
fn test_an_alias_resolves_to_its_id_and_is_held_with_no_entry() {
    let mut index = Index::default();
    index.register("other-id", "/work/other");
    index
        .aliases
        .insert("old-id".to_string(), "new-id".to_string());
    assert_eq!(index.canonical_id("old-id"), "new-id");
    assert_eq!(index.canonical_id("new-id"), "new-id");
    assert_eq!(index.canonical_id("unknown"), "unknown");
    assert!(index.holds("old-id"), "an alias is a name taken");
    assert!(index.holds("other-id"));
    assert!(!index.holds("unknown"));
}

fn load_go_written() -> Index {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    put(&fs, &file, GO_WRITTEN);
    load(&fs, &file).unwrap()
}

// A write taskloom makes anyway stamps the current version, and keeps the
// bytes it replaced beside the file as the version-0 backup.
#[test]
fn test_a_write_stamps_the_current_version_and_backs_up_version_zero() {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    put(&fs, &file, UNSTAMPED);
    let mut index = load(&fs, &file).unwrap();
    index.register("calm-otter-fox", "/new");
    save(&fs, &file, &index).unwrap();
    let text = fs.read_to_string(&file).unwrap();
    // The stamp is a key added to the document, after what it held.
    assert!(text.starts_with(UNSTAMPED), "{text}");
    assert!(text.ends_with("schema_version: 2\n"), "{text}");
    assert_eq!(
        fs.read_to_string(&dir.join("index.yaml.pre-0")).unwrap(),
        UNSTAMPED
    );
    assert_eq!(load(&fs, &file).unwrap(), index);
}

// Lossless: what a write does not change keeps its bytes, comments and
// layout included.
#[test]
fn test_a_write_keeps_every_byte_it_does_not_change() {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    let text = format!(
        "# kept\n{}",
        GO_WRITTEN.replace("schema_version: 1", "schema_version: 2")
    );
    put(&fs, &file, &text);
    let mut index = load(&fs, &file).unwrap();
    index.register("calm-otter-fox", "/new");
    save(&fs, &file, &index).unwrap();
    let written = fs.read_to_string(&file).unwrap();
    assert!(written.starts_with(&text), "{written}");
    assert!(written.contains("calm-otter-fox"), "{written}");
    assert!(
        !fs.exists(&dir.join("index.yaml.pre-2")).unwrap(),
        "current: no backup"
    );
}

#[test]
fn test_saving_keeps_what_was_read() {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    put(&fs, &file, GO_WRITTEN);
    let mut index = load(&fs, &file).unwrap();
    index.register("calm-otter-fox", "/new");
    save(&fs, &file, &index).unwrap();
    let again = load(&fs, &file).unwrap();
    assert_eq!(again, index);
    assert_eq!(again.projects.len(), 3);
    let text = fs.read_to_string(&file).unwrap();
    assert!(
        !text.contains("last_seen_at: ''"),
        "an absent time stays absent: {text}"
    );
}

#[test]
fn test_a_registered_entry_carries_its_id_path_and_when() {
    let mut index = Index::default();
    index.register("calm-otter-fox", "/new");
    let entry = &index.projects[0];
    assert_eq!(entry.project_id, "calm-otter-fox");
    assert_eq!(entry.path, "/new");
    assert_eq!(entry.created_at, entry.last_seen_at);
    let at = time::OffsetDateTime::parse(
        &entry.created_at,
        &time::format_description::well_known::Rfc3339,
    )
    .expect("RFC 3339");
    assert!((time::OffsetDateTime::now_utc() - at).whole_seconds().abs() < 60);
}

#[test]
fn test_a_new_registry_is_written_at_this_schema_version() {
    let (fs, dir) = at();
    let file = dir.join("deeper").join("index.yaml");
    save(&fs, &file, &Index::default()).unwrap();
    assert_eq!(load(&fs, &file).unwrap().schema_version, SCHEMA_VERSION);
}

#[test]
fn test_a_missing_or_blank_registry_is_empty() {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    assert_eq!(load(&fs, &file).unwrap(), Index::default());
    put(&fs, &file, "\n  \n");
    assert_eq!(load(&fs, &file).unwrap(), Index::default());
}

#[test]
fn test_a_registry_that_is_not_yaml_is_refused() {
    assert_eq!(
        refused("schema_version: 1\nprojects: [unterminated").code(),
        files_code("parse"),
        "the reader's parse failure"
    );
}

#[test]
fn test_a_registry_that_cannot_be_read_fails() {
    let (fs, dir) = at();
    // A directory where the file should be.
    assert!(matches!(load(&fs, &dir), Err(RegistryError::Io { .. })));
}

#[test]
fn test_the_lock_is_the_file_go_locks_and_excludes_another_holder() {
    use fs4::FileExt;

    let (fs, dir) = at();
    let file = dir.join("sub").join("index.yaml");
    let held = lock(&fs, &file).unwrap();
    let lock_file = dir.join("sub").join("index.yaml.lock");
    let other = fs
        .open(&lock_file, Open::Read)
        .expect("the lock file exists");
    assert!(
        FileExt::try_lock(&other).is_err(),
        "held exclusively while the guard lives"
    );
    drop(held);
    drop(other);
    assert!(released(&fs, &lock_file), "released on drop");
}

#[test]
fn test_an_entry_matches_its_path_cleaned() {
    let mut index = Index::default();
    index.register("high-tight-gulf", "/work/./main/");
    assert_eq!(
        index.id_for(&nowhere(), Path::new("/work/main")),
        Some("high-tight-gulf")
    );
}

#[test]
fn test_a_new_registry_is_created_stamped_with_its_entries_as_text() {
    // The form writes a string timestamp quoted, as it would any string that
    // another reader could take for a timestamp; the text reads back as the
    // same entries.
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    let mut index = Index::default();
    index.projects.push(super::Entry {
        project_id: "jolly-mute-magma".to_string(),
        path: "/work/tree".to_string(),
        created_at: "2026-06-10T02:35:20.837009562Z".to_string(),
        last_seen_at: "2026-06-10T02:35:20.837009562Z".to_string(),
    });
    save(&fs, &file, &index).unwrap();
    assert_eq!(
        fs.read_to_string(&file).unwrap(),
        "\
schema_version: 2
projects:
  - project_id: jolly-mute-magma
    path: /work/tree
    created_at: \"2026-06-10T02:35:20.837009562Z\"
    last_seen_at: \"2026-06-10T02:35:20.837009562Z\"
"
    );
    assert_eq!(load(&fs, &file).unwrap(), index);
    assert!(
        !fs.exists(&dir.join("index.yaml.pre-0")).unwrap(),
        "a new file has nothing to back up"
    );
}

#[test]
fn test_nothing_is_written_or_locked_at_a_relative_path() {
    // A path relative to the working directory would land wherever the
    // process runs: in a crate's source, under its tests.
    let fs = nowhere();
    let relative = Path::new("relative-registry-dir/index.yaml");
    let refused = |result: Result<(), RegistryError>| {
        assert!(
            matches!(&result, Err(RegistryError::RelativePath { path }) if path == "relative-registry-dir/index.yaml"),
            "{result:?}"
        );
    };
    refused(write_atomically(&fs, relative, b"x"));
    refused(save(&fs, relative, &Index::default()));
    refused(lock(&fs, relative).map(drop));
    assert!(!fs.exists(Path::new("relative-registry-dir")).unwrap());
}

// ------------------------------------------------------------ private to its owner
//
// The registry lives beside the project stores (`~/.ctxloom/projects`), so
// the directories it makes are its owner's alone, 0700, whatever the umask
// (owner ruling, 2026-11-12). On Windows no mode is set: the profile's ACL
// holds them, so those assertions are a named SKIP.

/// Whether this host keeps mode bits; says the named SKIP when it does not.
pub(crate) fn modes_kept(test: &str) -> bool {
    if os::host().flavor() == os::Flavor::Windows {
        println!("SKIP {test}: Windows keeps no mode bits; the profile's ACL holds the registry");
        return false;
    }
    true
}

/// `path`'s permission bits on `fs`.
pub(crate) fn mode(fs: &dyn Fs, path: &Path) -> u32 {
    fs.metadata(path)
        .unwrap()
        .mode
        .expect("a mode on unix")
        .bits()
}

#[test]
fn test_the_directories_a_save_makes_are_its_owners_alone() {
    let (fs, dir) = at();
    let file = dir.join("ctxloom").join("projects").join("index.yaml");
    save(&fs, &file, &Index::default()).unwrap();
    if !modes_kept("test_the_directories_a_save_makes_are_its_owners_alone") {
        return;
    }
    for made in [dir.join("ctxloom"), dir.join("ctxloom").join("projects")] {
        assert_eq!(mode(&fs, &made), 0o700, "{}", made.display());
    }
    assert_eq!(mode(&fs, &file), 0o600, "the registry");
}

#[test]
fn test_the_directories_the_lock_makes_are_its_owners_alone() {
    let (fs, dir) = at();
    let file = dir.join("ctxloom").join("projects").join("index.yaml");
    let held = lock(&fs, &file).unwrap();
    if !modes_kept("test_the_directories_the_lock_makes_are_its_owners_alone") {
        return;
    }
    for made in [dir.join("ctxloom"), dir.join("ctxloom").join("projects")] {
        assert_eq!(mode(&fs, &made), 0o700, "{}", made.display());
    }
    drop(held);
}

#[test]
fn test_a_lock_whose_directory_cannot_be_made_fails_naming_it() {
    let (fs, dir) = at();
    let blocker = dir.join("ctxloom");
    put(&fs, &blocker, "a file where the directory goes");
    let file = blocker.join("projects").join("index.yaml");
    let error = lock(&fs, &file).map(drop).unwrap_err();
    assert!(
        matches!(&error, RegistryError::Io { path, .. } if *path == blocker.join("projects").display().to_string()),
        "{error:?}"
    );
}

// ------------------------------------------------------------ the lock

#[test]
fn test_a_lock_held_past_the_wait_fails_saying_who_to_look_for() {
    let (fs, dir) = at();
    let file = dir.join("index.yaml");
    let held = lock(&fs, &file).unwrap();
    let refused = lock_within(&fs, &file, std::time::Duration::from_millis(30));
    let lock_path = dir.join("index.yaml.lock").display().to_string();
    assert!(matches!(
        refused.as_ref().map(drop),
        Err(RegistryError::LockTimeout { path, waited_ms: 30 }) if *path == lock_path
    ));
    drop(held);
    lock(&fs, &file).expect("free once released");
}

#[test]
fn test_a_lock_failure_keeps_the_registrys_own_codes() {
    use file_lock::LockError;
    let at = Path::new("/h/.ctxloom/projects/index.yaml.lock");
    let lock_path = || at.display().to_string();
    assert_eq!(
        from_lock(LockError::Replaced {
            path: lock_path(),
            attempts: 16
        }),
        RegistryError::LockReplaced {
            path: lock_path(),
            attempts: 16
        }
    );
    assert_eq!(
        from_lock(LockError::Io {
            path: "/h/.ctxloom/projects".to_string(),
            detail: "denied".to_string()
        }),
        RegistryError::Io {
            path: "/h/.ctxloom/projects".to_string(),
            detail: "denied".to_string()
        }
    );
}

#[test]
fn test_a_lock_file_that_is_not_a_file_is_the_locks_failure_naming_it() {
    let (fs, dir) = at();
    let lock_path = dir.join("index.yaml.lock");
    fs.create_dir_all(&lock_path, Mode::DIR).unwrap();
    let refused = lock(&fs, &dir.join("index.yaml")).map(drop);
    assert_eq!(
        refused,
        Err(RegistryError::LockFailed {
            cause: coded_diagnostic::Report::of(&file_lock::LockError::NotRegular {
                path: lock_path.display().to_string(),
            }),
        })
    );
}
