//! The wiring's contract: how the binary (one service per command), a
//! server (one per call, on threads and spawned futures) and ctxloom
//! build the use cases from it, over a home and
//! project on a filesystem of the test's own (`Rooted`), never a real one.

use std::ffi::OsString;
use std::fs::File;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

presentation::english_for!(&[crate::EN_US.1]);

use coded_diagnostic::Diagnostic;
use file_system::{CwdError, Entry, Meta, Open, Perms, Rooted};
use os::Mode;
use tasks_application::{
    ImportRequest, ImportService, ListQuery, NewTask, PermitChange, PermitService, Reach,
    TaskService, WatchRequest, WatchService,
};

use super::*;

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime")
        .block_on(future)
}

/// The home, on the test's filesystem (each of these is spelled from the
/// host's top by [`os::fixture`]).
const HOME: &str = "/home/u";

/// The project directory, on the test's filesystem.
const PROJECT: &str = "/project";

/// What the host says of a file that is not there (os error 2).
fn no_such_file() -> &'static str {
    match os::host().flavor() {
        os::Flavor::Unix => "No such file or directory (os error 2)",
        os::Flavor::Windows => "The system cannot find the file specified. (os error 2)",
    }
}

/// An isolated home and project directory: `/home/u` and `/project` on a
/// filesystem of the test's own, removed when this is dropped.
struct Dirs {
    owner: Rooted,
}

impl Dirs {
    fn new() -> Dirs {
        let owner = Rooted::temp().unwrap();
        for dir in [HOME, PROJECT] {
            owner.create_dir_all(&os::fixture(dir), Mode::DIR).unwrap();
        }
        Dirs { owner }
    }

    /// The test's filesystem, working in `dir` (the interim rule: a
    /// filesystem given works in the builder's working directory).
    fn fs_in(&self, dir: &str) -> Arc<dyn Fs> {
        Arc::new(Rooted::new(self.owner.root(), &os::fixture(dir)).unwrap())
    }

    /// The wiring in `dir`, under the home, on the test's filesystem, and
    /// nothing else.
    fn builder_in(&self, dir: &str) -> Builder {
        Builder::on(self.fs_in(dir)).home(os::fixture(HOME))
    }

    /// The wiring in the project directory.
    fn taskloom(&self) -> Taskloom {
        self.builder_in(PROJECT).build().unwrap()
    }

    /// `bytes` written at `path` on the test's filesystem, its directory
    /// made, with `mode`.
    fn write(&self, path: &str, bytes: &[u8], mode: Mode) {
        let path = &os::fixture(path);
        self.owner
            .create_dir_all(path.parent().unwrap(), Mode::DIR)
            .unwrap();
        self.owner
            .write_atomic(path, bytes, Perms::Exact(mode))
            .unwrap();
    }
}

/// A filesystem that records every call made on it, then makes it on
/// `inner`.
#[derive(Debug)]
struct Recording {
    inner: Rooted,
    calls: Mutex<Vec<String>>,
}

impl Recording {
    fn new(inner: Rooted) -> Recording {
        Recording {
            inner,
            calls: Mutex::new(Vec::new()),
        }
    }

    fn record(&self, call: &str, path: &Path) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{call} {}", path.display()));
    }

    /// Every call made so far, in order.
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl Fs for Recording {
    // Not recorded: it asks the OS nothing, and is what the filesystem was
    // made with.
    fn cwd(&self) -> Result<&Path, CwdError> {
        self.inner.cwd()
    }

    // Not recorded: the host's syscalls, not a filesystem call.
    fn os(&self) -> &dyn os::Os {
        self.inner.os()
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.record("read", path);
        self.inner.read(path)
    }

    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        self.record("read_to_string", path);
        self.inner.read_to_string(path)
    }

    fn write_atomic(&self, path: &Path, bytes: &[u8], perms: Perms) -> io::Result<()> {
        self.record("write_atomic", path);
        self.inner.write_atomic(path, bytes, perms)
    }

    fn open(&self, path: &Path, how: Open) -> io::Result<File> {
        self.record("open", path);
        self.inner.open(path, how)
    }

    fn create_dir_all(&self, path: &Path, mode: Mode) -> io::Result<()> {
        self.record("create_dir_all", path);
        self.inner.create_dir_all(path, mode)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        self.record("remove_file", path);
        self.inner.remove_file(path)
    }

    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        self.record("remove_dir", path);
        self.inner.remove_dir(path)
    }

    fn remove_dir_all(&self, path: &Path) -> io::Result<()> {
        self.record("remove_dir_all", path);
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.record("rename", from);
        self.inner.rename(from, to)
    }

    fn set_permissions(&self, path: &Path, mode: Mode) -> io::Result<()> {
        self.record("set_permissions", path);
        self.inner.set_permissions(path, mode)
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<Entry>> {
        self.record("read_dir", path);
        self.inner.read_dir(path)
    }

    fn metadata(&self, path: &Path) -> io::Result<Meta> {
        self.record("metadata", path);
        self.inner.metadata(path)
    }

    fn symlink_metadata(&self, path: &Path) -> io::Result<Meta> {
        self.record("symlink_metadata", path);
        self.inner.symlink_metadata(path)
    }

    fn exists(&self, path: &Path) -> io::Result<bool> {
        self.record("exists", path);
        self.inner.exists(path)
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        self.record("canonicalize", path);
        self.inner.canonicalize(path)
    }

    fn symlink_dir(&self, target: &Path, link: &Path) -> io::Result<()> {
        self.record("symlink_dir", link);
        self.inner.symlink_dir(target, link)
    }

    fn read_link(&self, link: &Path) -> io::Result<PathBuf> {
        self.record("read_link", link);
        self.inner.read_link(link)
    }

    fn make_temp_dir(&self, parent: &Path, prefix: &str) -> io::Result<PathBuf> {
        self.record("make_temp_dir", parent);
        self.inner.make_temp_dir(parent, prefix)
    }

    fn real_path(&self, path: &Path) -> io::Result<PathBuf> {
        self.record("real_path", path);
        self.inner.real_path(path)
    }

    fn same_file(&self, file: &File, path: &Path) -> io::Result<bool> {
        self.record("same_file", path);
        self.inner.same_file(file, path)
    }
}

fn new_task(text: &str) -> NewTask {
    NewTask {
        text: text.to_string(),
        ..NewTask::default()
    }
}

fn texts(listing: &tasks_application::Listing) -> Vec<String> {
    let mut texts: Vec<String> = listing.tasks().map(|t| t.text.clone()).collect();
    texts.sort();
    texts
}

// The binary's path: one service per command, each resolving the project
// the working directory is, so two commands share a store.
#[test]
fn test_a_task_added_by_one_service_is_listed_by_the_next() {
    let dirs = Dirs::new();
    let taskloom = dirs.taskloom();
    let written = block_on(taskloom.tasks().add(new_task("Ship it"))).unwrap();
    let listing = block_on(taskloom.tasks().list(ListQuery::default())).unwrap();
    assert_eq!(texts(&listing), ["Ship it"]);
    assert_eq!(listing.reach, Reach::Project(written.project));
}

/// The log and the index beside the store at `store` (`-wal`, `-shm`) that
/// are there: none once its last connection has closed.
fn beside(dirs: &Dirs, store: &Path) -> Vec<&'static str> {
    ["-wal", "-shm"]
        .into_iter()
        .filter(|suffix| {
            let mut name = store.as_os_str().to_owned();
            name.push(suffix);
            dirs.owner.exists(Path::new(&name)).unwrap()
        })
        .collect()
}

// Ruling 131: a use case holding a store is closed when the frontend is
// done with it, and the file is whole the moment the close returns, looked
// at with no wait (dropped, the close would be the driver thread's, which
// an exiting process never lets run).
#[test]
fn test_the_tasks_use_cases_close_their_store_leaving_the_file_whole() {
    let dirs = Dirs::new();
    let mut tasks = dirs.taskloom().tasks();
    let store = block_on(tasks.add(new_task("Ship it")))
        .unwrap()
        .project
        .store;
    assert_eq!(beside(&dirs, &store), ["-wal", "-shm"], "held open");
    block_on(tasks.close()).unwrap();
    assert_eq!(beside(&dirs, &store), Vec::<&str>::new());
}

#[test]
fn test_the_plans_use_cases_close_the_store_their_tasks_hold() {
    let dirs = Dirs::new();
    let mut plans = dirs.taskloom().plans(None);
    let store = block_on(plans.tasks.service.add(new_task("Plan it")))
        .unwrap()
        .project
        .store;
    assert_eq!(beside(&dirs, &store), ["-wal", "-shm"], "held open");
    block_on(plans.close()).unwrap();
    assert_eq!(beside(&dirs, &store), Vec::<&str>::new());
}

#[test]
fn test_the_importer_closes_the_store_it_imported_into() {
    let dirs = Dirs::new();
    dirs.write(
        "/home/u/.taskloom/tasks/jolly-mute-magma.jsonl",
        concat!(
            r#"{"op":"add","task":"brisk-heron","text":"Write the tour","status":"To Do","#,
            r#""session":"calm-otter","ts":"2026-03-01T10:00:00.123456789Z"}"#,
            "\n"
        )
        .as_bytes(),
        Mode::FILE,
    );
    let mut importer = dirs.taskloom().importer();
    let report = block_on(importer.import(ImportRequest::default())).unwrap();
    assert!(report.complete(), "{report:?}");
    let store = os::fixture("/home/u/.taskloom/projects/jolly-mute-magma/state.db");
    assert_eq!(beside(&dirs, &store), ["-wal", "-shm"], "held open");
    block_on(importer.close()).unwrap();
    assert_eq!(beside(&dirs, &store), Vec::<&str>::new());
}

// A watch on one service sees what another service wrote.
#[test]
fn test_a_watch_sees_what_another_service_writes() {
    // One runtime for every call: a watch's one connection never connects
    // again once its runtime is gone (angzarr-store-sqlite-connection-lost),
    // as `block_on`'s runtime per call would end it.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    fn run<F: Future>(runtime: &tokio::runtime::Runtime, future: F) -> F::Output {
        runtime.block_on(future)
    }
    macro_rules! block_on {
        ($future:expr) => {
            run(&runtime, $future)
        };
    }
    let dirs = Dirs::new();
    let taskloom = dirs.taskloom();
    let mut watcher = taskloom.tasks();
    assert!(
        block_on!(watcher.watch(WatchRequest::default()))
            .unwrap()
            .is_none(),
        "no project yet: a watch binds none"
    );
    block_on!(taskloom.tasks().add(new_task("first"))).unwrap();
    let mut watch = block_on!(watcher.watch(WatchRequest::default()))
        .unwrap()
        .expect("the project the add minted");
    assert!(!block_on!(watcher.poll(&mut watch)).unwrap(), "nothing yet");
    block_on!(taskloom.tasks().add(new_task("second"))).unwrap();
    assert!(block_on!(watcher.poll(&mut watch)).unwrap(), "the add seen");
    assert!(!block_on!(watcher.poll(&mut watch)).unwrap(), "once");
}

// CTXLOOM_PROJECT_ID, given to the builder, beats the working directory's
// project, as it does in the binary.
#[test]
fn test_a_pinned_project_beats_the_working_directorys() {
    let dirs = Dirs::new();
    let there = block_on(dirs.taskloom().tasks().add(new_task("there")))
        .unwrap()
        .project;
    dirs.owner
        .create_dir_all(&os::fixture("/elsewhere"), Mode::DIR)
        .unwrap();
    let pinned = dirs
        .builder_in("/elsewhere")
        .project_id(there.id.clone())
        .build()
        .unwrap();
    let written = block_on(pinned.tasks().add(new_task("pinned"))).unwrap();
    assert_eq!(written.project.id, there.id);
}

/// A task tagged `triage:level=7`, out of the default schema's range
/// (1-5), added on `taskloom`.
fn add_level_seven(
    taskloom: &Taskloom,
) -> Result<tasks_application::Written, tasks_application::AppError> {
    block_on(taskloom.tasks().add(NewTask {
        tags: vec!["triage:level=7".to_string()],
        ..new_task("Ship it")
    }))
}

// The variables given are the configuration's environment layer: one
// still setting the tag rules, which moved into the store, is refused.
#[test]
fn test_the_configuration_reads_the_variables_given() {
    let dirs = Dirs::new();
    let error = add_level_seven(&dirs.taskloom()).unwrap_err();
    assert!(
        error.to_string().contains("out-of-range"),
        "the seeded range, 1-5: {error}"
    );
    let wide = dirs
        .builder_in(PROJECT)
        .vars(vec![(
            "TASKLOOM_CONFIG_TAG_SCHEMA".into(),
            r#"tagma.range:"triage:level"="1,9""#.into(),
        )])
        .build()
        .unwrap();
    assert_eq!(add_level_seven(&wide).unwrap_err().code(), key_moved());
}

// The `--config-set` overrides, bound once at composition, are the
// configuration's last layer: one setting the tag rules is refused.
#[test]
fn test_the_configuration_applies_the_overrides_given() {
    let dirs = Dirs::new();
    let wide = dirs
        .builder_in(PROJECT)
        .config_set(vec![
            r#"tag_schema=tagma.range:"triage:level"="1,9""#.to_string()
        ])
        .build()
        .unwrap();
    assert_eq!(add_level_seven(&wide).unwrap_err().code(), key_moved());
}

// Building the tasks use cases does no I/O: no work root is searched for
// and no project resolved until a call needs one, so `version` and
// `loadout` touch nothing.
#[test]
fn test_building_the_tasks_use_cases_touches_no_file() {
    let dirs = Dirs::new();
    let recording = Arc::new(Recording::new(
        Rooted::new(dirs.owner.root(), &os::fixture(PROJECT)).unwrap(),
    ));
    let fs: Arc<dyn Fs> = Arc::clone(&recording) as Arc<dyn Fs>;
    let taskloom = Builder::on(fs).home(os::fixture(HOME)).build().unwrap();
    let _tasks = taskloom.tasks();
    assert_eq!(recording.calls(), Vec::<String>::new());
}

// Import only on request, over the home's JSONL task logs, into the stores
// the tasks use cases read.
#[test]
fn test_the_importer_reads_the_homes_logs_into_the_stores_tasks_reads() {
    let dirs = Dirs::new();
    dirs.write(
        "/home/u/.taskloom/tasks/jolly-mute-magma.jsonl",
        concat!(
            r#"{"op":"add","task":"brisk-heron","text":"Write the tour","status":"To Do","#,
            r#""session":"calm-otter","ts":"2026-03-01T10:00:00.123456789Z"}"#,
            "\n"
        )
        .as_bytes(),
        Mode::FILE,
    );
    let taskloom = dirs.taskloom();
    let report = block_on(taskloom.importer().import(ImportRequest::default())).unwrap();
    assert!(report.complete(), "{report:?}");
    let listing = block_on(taskloom.tasks().list(ListQuery {
        project: Some("jolly-mute-magma".to_string()),
        ..ListQuery::default()
    }))
    .unwrap();
    assert_eq!(texts(&listing), ["Write the tour"]);
}

// The project use cases run over the same registry and stores.
#[test]
fn test_projects_shows_the_project_an_add_minted() {
    let dirs = Dirs::new();
    let taskloom = dirs.taskloom();
    let written = block_on(taskloom.tasks().add(new_task("Ship it"))).unwrap();
    let shown = taskloom.projects().show(None).unwrap();
    assert_eq!(shown.store, Some(written.project.store));
}

// A write puts the project's id in `.ctxloom/project`, and a read follows it.
#[test]
fn test_the_project_id_is_written_to_and_read_from_the_ctxloom_project_marker() {
    let dirs = Dirs::new();
    let taskloom = dirs.taskloom();
    let written = block_on(taskloom.tasks().add(new_task("Ship it"))).unwrap();
    let marker = os::fixture(PROJECT).join(".ctxloom").join("project");
    assert_eq!(
        dirs.owner.read_to_string(&marker).unwrap(),
        format!("{}\n", written.project.id)
    );
    assert!(!dirs
        .owner
        .exists(&os::fixture(PROJECT).join(".project-id"))
        .unwrap());
    let again = block_on(taskloom.tasks().add(new_task("And again"))).unwrap();
    assert_eq!(
        again.project.id, written.project.id,
        "the marker is read back"
    );
}

// The filesystem given is the one the wiring holds.
#[test]
fn test_the_filesystem_given_is_the_one_the_wiring_holds() {
    let dirs = Dirs::new();
    let given = dirs.fs_in(PROJECT);
    let taskloom = Builder::on(Arc::clone(&given))
        .home(os::fixture(HOME))
        .build()
        .unwrap();
    assert!(Arc::ptr_eq(taskloom.fs(), &given));
    assert!(
        Arc::ptr_eq(taskloom.clone().fs(), &given),
        "a clone shares it"
    );
}

// With no filesystem given, the real one, which refuses a working
// directory that is not absolute: a diagnostic of this crate's, which the
// catalog renders.
#[test]
fn test_a_relative_working_directory_is_refused_as_a_catalogued_diagnostic() {
    let refused = Builder::new("relative").build().unwrap_err();
    assert_eq!(
        refused,
        BuildError::RelativeCwd {
            cwd: "relative".to_string()
        }
    );
    assert!(
        matches!(refused, BuildError::RelativeCwd { .. }),
        "{refused:?}"
    );
    assert_eq!(
        catalog(&[]).unwrap().render(&refused).unwrap(),
        "the working directory is not an absolute path: relative"
    );
}

// A working directory that cannot be read (it was deleted) fails only
// what needs it: the wiring is built, `import` runs, and
// resolving the working directory's project is refused with the
// catalogued error. The filesystem holds that it has none.
#[test]
fn test_an_unreadable_working_directory_fails_only_what_needs_it() {
    let dirs = Dirs::new();
    dirs.write(
        "/home/u/.taskloom/tasks/jolly-mute-magma.jsonl",
        concat!(
            r#"{"op":"add","task":"brisk-heron","text":"Write the tour","status":"To Do","#,
            r#""session":"calm-otter","ts":"2026-03-01T10:00:00.123456789Z"}"#,
            "\n"
        )
        .as_bytes(),
        Mode::FILE,
    );
    let gone = io::Error::from_raw_os_error(2);
    let fs: Arc<dyn Fs> = Arc::new(Rooted::without_cwd(dirs.owner.root(), gone).unwrap());
    let taskloom = Builder::on(fs)
        .home(os::fixture(HOME))
        .build()
        .expect("built with no working directory");
    let report = block_on(taskloom.importer().import(ImportRequest::default())).unwrap();
    assert!(report.complete(), "{report:?}");
    let refused = block_on(taskloom.tasks().list(ListQuery::default())).unwrap_err();
    assert_eq!(refused.code(), no_cwd());
    assert_eq!(
        catalog(&[]).unwrap().render(&refused).unwrap(),
        format!("the working directory cannot be read: {}", no_such_file())
    );
}

// The configuration reads the UTF-8 variables; one that is not is
// skipped, not refused, and the rest still read.
#[test]
fn test_the_configuration_skips_a_variable_that_is_not_utf8() {
    let dirs = Dirs::new();
    let wide = dirs
        .builder_in(PROJECT)
        .vars(vec![
            ("TASKLOOM_CONFIG_NOT_UTF8".into(), os::not_unicode("")),
            (
                "TASKLOOM_CONFIG_TAG_SCHEMA".into(),
                r#"tagma.range:"triage:level"="1,9""#.into(),
            ),
        ])
        .build()
        .unwrap();
    assert_eq!(
        add_level_seven(&wide).unwrap_err().code(),
        key_moved(),
        "the rest still read"
    );
}

/// Every diagnostic the wiring can raise: its own, the runtime's, the use
/// cases', and every driven and platform adapter's.
fn wired_samples() -> Vec<Box<dyn Diagnostic>> {
    [
        crate::diagnostic_samples(),
        angzarr_embedded::diagnostic_samples(),
        tasks_application::diagnostic_samples(),
        tag_rules::diagnostic_samples(),
        project_application::diagnostic_samples(),
        project_registry::diagnostic_samples(),
        task_store_sqlite::diagnostic_samples(),
        jsonl_task_log::diagnostic_samples(),
        tasks_config::diagnostic_samples(),
        duration_text::diagnostic_samples(),
        file_lock::diagnostic_samples(),
        file_system::diagnostic_samples(),
        plans_application::diagnostic_samples(),
        plan_files::diagnostic_samples(),
        angzarr_store_transfer::diagnostic_samples(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[test]
fn test_the_catalog_renders_every_diagnostic_the_wiring_can_raise() {
    let catalog = catalog(&[]).unwrap();
    for sample in wired_samples() {
        assert!(
            catalog.render(&*sample).is_ok(),
            "{} has no message",
            sample.code()
        );
    }
}

// The catalogs move with the runtime: the wiring's holds
// angzarr-embedded's, the angzarr-ports errors it forwards, and
// angzarr-store-sqlite's, so every key the runtime and its store raise
// renders: the store's causes nested in angzarr-ports' errors, and its
// damage report.

/// angzarr-ports' args as coded-diagnostic's report holds them.
fn ported(
    code: &'static str,
    args: Vec<(&'static str, angzarr_ports::Arg)>,
) -> coded_diagnostic::Report {
    args.into_iter().fold(
        coded_diagnostic::Report::new(code),
        |report, (name, arg)| match arg {
            angzarr_ports::Arg::Uint(n) => report.arg(name, n),
            angzarr_ports::Arg::Str(s) => report.arg(name, s),
            angzarr_ports::Arg::Cause(cause) => report.arg(
                name,
                coded_diagnostic::Arg::nested(&ported(cause.code, cause.args)),
            ),
        },
    )
}

#[test]
fn test_the_catalog_renders_every_key_angzarr_embedded_and_its_store_raise() {
    let catalog = catalog(&[]).unwrap();
    let runtime = angzarr_embedded::diagnostic_samples();
    let store = angzarr_embedded::angzarr_store_sqlite::causes()
        .into_iter()
        .map(|cause| ported(cause.code, cause.args));
    let damage = angzarr_embedded::angzarr_store_sqlite::damage_sample();
    let damage = ported(damage.code(), damage.args());
    let mut unrendered: Vec<String> = runtime
        .iter()
        .map(|d| coded_diagnostic::Report::of(&**d))
        .chain(store.chain([damage]))
        .filter_map(|d| {
            catalog
                .render(&d)
                .err()
                .map(|e| format!("{}: {e:?}", d.code()))
        })
        .collect();
    unrendered.dedup();
    assert!(unrendered.is_empty(), "no message: {unrendered:#?}");
}

// A frontend's own messages are its to add; the wiring knows none.
#[test]
fn test_a_frontend_adds_its_own_messages_to_the_catalog() {
    let samples = project_cli::diagnostic_samples();
    let bare = catalog(&[]).unwrap();
    assert!(samples.iter().all(|s| bare.render(&**s).is_err()));
    let with_cli = catalog(&[project_cli::EN_US]).unwrap();
    for sample in &samples {
        assert!(with_cli.render(&**sample).is_ok(), "{}", sample.code());
    }
}

// A root given to the builder, is the work root: its config is the
// one read, wherever the working directory is.
#[test]
fn test_a_root_given_is_the_work_root_the_configuration_reads() {
    let dirs = Dirs::new();
    dirs.write(
        "/project/.taskloom/config.yaml",
        b"schema_version: 1\ntag_schema:\n  - 'tagma.range:\"triage:level\"=\"1,9\"'\n",
        Mode::FILE,
    );
    dirs.owner
        .create_dir_all(&os::fixture("/elsewhere"), Mode::DIR)
        .unwrap();
    let elsewhere = add_level_seven(&dirs.builder_in("/elsewhere").build().unwrap());
    assert!(
        elsewhere.unwrap_err().to_string().contains("out-of-range"),
        "elsewhere's work root has no config: the store's rules hold"
    );
    let rooted = dirs
        .builder_in("/elsewhere")
        .root(os::fixture(PROJECT))
        .build()
        .unwrap();
    assert_eq!(
        add_level_seven(&rooted).unwrap_err().code(),
        key_moved(),
        "the root's config read, and its moved key refused"
    );
}

// What the process gives: HOME and CTXLOOM_PROJECT_ID from
// its variables (CTXLOOM_ROOT is ctxloom's and is never read), which are kept as given; and a working directory that
// cannot be read is a filesystem that says so, not a refusal.
#[test]
fn test_the_process_is_read_from_its_variables_and_working_directory() {
    let vars: Vec<(OsString, OsString)> = vec![
        (
            os::host().flavor().home_var().into(),
            os::fixture("/h").into(),
        ),
        ("CTXLOOM_ROOT".into(), os::fixture("/r").into()),
        ("CTXLOOM_PROJECT_ID".into(), "jolly-mute-magma".into()),
        ("PATH".into(), os::fixture("/bin").into()),
    ];
    let builder = Builder::from_env(Ok(os::fixture(PROJECT)), vars.clone(), no_account());
    assert_eq!(builder.home, Some(os::fixture("/h")));
    assert_eq!(builder.root, None, "CTXLOOM_ROOT is ctxloom's, never read");
    assert_eq!(builder.project_id.as_deref(), Some("jolly-mute-magma"));
    assert_eq!(builder.vars, vars);
    let taskloom = builder.build().unwrap();
    assert_eq!(taskloom.fs().cwd(), Ok(os::fixture(PROJECT).as_path()));
    let gone = Builder::from_env(
        Err(io::Error::from_raw_os_error(2)),
        Vec::new(),
        no_account(),
    )
    .build()
    .unwrap();
    assert_eq!(
        gone.fs().cwd(),
        Err(CwdError {
            reason: no_such_file().to_string()
        })
    );
}

fn no_account() -> io::Result<PathBuf> {
    Err(io::Error::from_raw_os_error(2))
}

/// The wiring the builder makes for these variables.
fn wired(vars: &[(&str, &str)], account: io::Result<PathBuf>) -> Taskloom {
    let vars = vars
        .iter()
        .map(|(n, v)| (OsString::from(n), OsString::from(v)))
        .collect();
    Builder::from_env(Ok(os::fixture(PROJECT)), vars, account)
        .build()
        .unwrap()
}

/// The data directory the builder resolves for these variables.
fn data_dir_of(vars: &[(&str, &str)], account: io::Result<PathBuf>) -> Option<PathBuf> {
    wired(vars, account).env.data_dir
}

#[test]
fn test_the_data_directory_is_taskloom_home_over_home() {
    let home = os::host().flavor().home_var();
    let got = data_dir_of(
        &[(HOME_VARIABLE, "/data/dir"), (home, "/sessions/x/home")],
        Ok(os::fixture("/home/u")),
    );
    assert_eq!(got, Some(PathBuf::from("/data/dir")));
}

#[test]
fn test_with_no_taskloom_home_the_data_directory_is_taskloom_under_home_though_the_account_differs()
{
    let home = os::host().flavor().home_var();
    let got = data_dir_of(&[(home, "/h")], Ok(os::fixture("/home/u")));
    assert_eq!(got, Some(PathBuf::from("/h/.taskloom")));
}

#[test]
fn test_taskloom_home_at_the_default_and_no_variable_at_all_find_the_same_files() {
    let home = os::host().flavor().home_var();
    let account = || Ok(os::fixture("/home/u"));
    let default = os::fixture("/h/.taskloom");
    let none = wired(&[(home, "/h")], account());
    let named = wired(
        &[(HOME_VARIABLE, default.to_str().unwrap()), (home, "/h")],
        account(),
    );
    assert_eq!(none.env.data_dir, named.env.data_dir, "the data");
    assert_eq!(none.env.home, named.env.home, "the settings' home");
    assert_eq!(
        none.env.data_dir.as_deref(),
        Some(PathBuf::from("/h/.taskloom").as_path())
    );
    assert_eq!(
        none.env
            .home
            .map(|h| h.join(".taskloom").join("config.yaml")),
        Some(PathBuf::from("/h/.taskloom/config.yaml")),
        "the settings file is where it was"
    );
}

#[test]
fn test_the_config_home_is_the_parent_of_taskloom_home_though_home_was_moved() {
    let home = os::host().flavor().home_var();
    let builder = Builder::from_env(
        Ok(os::fixture(PROJECT)),
        vec![
            (HOME_VARIABLE.into(), os::fixture("/u/.taskloom").into()),
            (home.into(), os::fixture("/sessions/x/home").into()),
        ],
        no_account(),
    );
    assert_eq!(builder.home, Some(os::fixture("/u")));
}

#[test]
fn test_an_empty_taskloom_home_is_unset() {
    let home = os::host().flavor().home_var();
    let got = data_dir_of(&[(HOME_VARIABLE, ""), (home, "/h")], no_account());
    assert_eq!(got, Some(PathBuf::from("/h/.taskloom")));
}

#[test]
fn test_the_account_is_the_fallback_only_where_home_is_unset() {
    let got = data_dir_of(&[], Ok(os::fixture("/home/u")));
    assert_eq!(got, Some(os::fixture("/home/u").join(".taskloom")));
    assert_eq!(data_dir_of(&[], no_account()), None);
}

// The older data directory, where `manage migrate home` looks by default,
// is `.ctxloom` under HOME (else the account's), whatever TASKLOOM_HOME says:
// a TASKLOOM_HOME still at the older place is then the same directory, which
// the move refuses, and is never mistaken for the new one.
#[test]
fn test_the_older_directory_is_ctxloom_under_home_whatever_taskloom_home_says() {
    let home = os::host().flavor().home_var();
    let older =
        |vars: &[(&str, &str)], account| wired(vars, account).older_dir().map(Path::to_path_buf);
    assert_eq!(
        older(&[(home, "/h")], Ok(os::fixture("/home/u"))),
        Some(PathBuf::from("/h/.ctxloom"))
    );
    assert_eq!(
        older(
            &[(HOME_VARIABLE, "/data/.taskloom"), (home, "/h")],
            no_account()
        ),
        Some(PathBuf::from("/h/.ctxloom")),
        "a relocated TASKLOOM_HOME does not move it"
    );
    assert_eq!(
        older(&[], Ok(os::fixture("/home/u"))),
        Some(os::fixture("/home/u").join(".ctxloom")),
        "the account's where HOME is unset"
    );
    assert_eq!(older(&[], no_account()), None);
}

// Tag permits, wired: `permit` declares them in the project's store, and
// no config file is written; a tag no permit admits is refused, from the
// store's first write (F6) until it is permitted.
#[test]
fn test_a_projects_permits_refuse_a_tag_until_it_is_permitted() {
    let dirs = Dirs::new();
    let taskloom = dirs.taskloom();
    let task = || NewTask {
        tags: vec!["repo:cli".to_string()],
        ..new_task("Ship it")
    };
    let permit = |permit: &str| {
        block_on(taskloom.tasks().permit(PermitChange {
            permit: permit.to_string(),
            ..Default::default()
        }))
        .unwrap()
    };
    assert!(permit("urgent").changed);
    let error = block_on(taskloom.tasks().add(task())).unwrap_err();
    assert_eq!(error.code(), tag_rules());
    assert!(error.to_string().contains("not-permitted"), "{error}");
    assert!(permit("repo:cli").changed);
    assert!(
        dirs.owner
            .read_to_string(&os::fixture("/project/.taskloom/config.yaml"))
            .is_err(),
        "no config file written"
    );
    block_on(taskloom.tasks().add(task())).unwrap();
}

/// taskloom's proposed tag permits (tag-vocabulary.proposal.md, section 5,
/// adapted to the rulings): a fixture, not this repository's live config.
const TASKLOOM_PERMITS: &[u8] = include_bytes!("../fixtures/taskloom-tag-permits.yaml");

// Tag permits end to end, under taskloom's own proposed vocabulary, moved
// into the store by `schema import-config`: an invented area (the agent's
// `area:host-hardening`, the problem permits exist to fix) is refused; a
// declared area is admitted, beside a closed namespace's key, a factual
// flag from the closed triage: list, an open namespace's key, and the
// seeded rules' targets (blind-gate among them), none of which the
// fixture lists. The read-only list says what the store says, and the
// file no longer holds the permits.
#[test]
fn test_taskloom_s_proposed_permits_refuse_an_invented_area_and_admit_a_declared_one() {
    let dirs = Dirs::new();
    dirs.write(
        "/project/.taskloom/config.yaml",
        TASKLOOM_PERMITS,
        Mode::FILE,
    );
    let taskloom = dirs.taskloom();
    let imported = block_on(taskloom.tasks().import_config()).unwrap();
    assert!(imported.changed);
    let tagged = |tags: &[&str]| NewTask {
        tags: tags.iter().map(|t| t.to_string()).collect(),
        ..new_task("Harden the host")
    };
    let error = block_on(taskloom.tasks().add(tagged(&["area:host-hardening"]))).unwrap_err();
    assert_eq!(error.code(), tag_rules());
    assert!(
        catalog(&[])
            .unwrap()
            .message(&error)
            .contains("not-permitted area:host-hardening"),
        "{error}"
    );
    let written = block_on(taskloom.tasks().add(tagged(&[
        "area:platform",
        "platform:windows",
        "triage:security",
        "relates:crispy-woof",
        "triage:kind=defect",
        "triage:level=2",
        "triage:blind-gate=ci",
    ])))
    .unwrap();
    assert_eq!(written.task.tags.len(), 7);
    let listed = block_on(taskloom.tasks().permits()).unwrap();
    assert!(listed.patterns.contains(&"area:platform".to_string()));
    assert!(listed
        .schema_targets
        .contains(&"triage:blind-gate".to_string()));
    let file = dirs
        .owner
        .read_to_string(&os::fixture("/project/.taskloom/config.yaml"))
        .unwrap();
    assert!(!file.contains("tag_permits"), "{file}");
}

/// tasks-config's refusal of a key that moved into the store: its code.
fn key_moved() -> String {
    let moved = tasks_config::ConfigError::KeyMoved {
        source: String::new(),
        key: String::new(),
    };
    moved.code().to_string()
}

/// project-registry's refusal of a working directory it cannot read: its
/// code.
fn no_cwd() -> String {
    let unread = project_registry::RegistryError::NoWorkingDirectory {
        detail: String::new(),
    };
    unread.code().to_string()
}

/// tasks-application's refusal of a write the store's tag rules refuse: its
/// code.
fn tag_rules() -> String {
    let refused = tasks_application::RulesRefusal {
        findings: String::new(),
    };
    refused.code().to_string()
}

// `store export` and `fold-digest` expand what the stores keep by name
// (store-export-import.plan.md, D3 (a)): the app's descriptor sets, with
// angzarr's, name every payload and state a store holds, and join one
// pool.
#[test]
fn test_the_descriptor_sets_name_every_type_the_stores_keep() {
    let pool = angzarr_store_transfer::descriptor_pool(crate::DESCRIPTOR_SETS)
        .expect("the sets join one pool");
    for name in [
        "ctxloom.tasks.v1.TaskAdded",
        "ctxloom.tasks.v1.StatusChanged",
        "ctxloom.tasks.v1.TextEdited",
        "ctxloom.tasks.v1.Retagged",
        "ctxloom.tasks.v1.TaskRemoved",
        "ctxloom.tasks.v1.NoteAdded",
        "ctxloom.tasks.v1.NoteEdited",
        "ctxloom.tasks.v1.NoteRemoved",
        "ctxloom.tasks.v1.SchemaRetagged",
        "ctxloom.tasks.v1.TaskState",
        "ctxloom.tasks.v1.Note",
        "ctxloom.tasks.v1.SchemaState",
        "tagma.v1.Tag",
        "io.angzarr.v1.EventPage",
    ] {
        assert!(pool.get_message_by_name(name).is_some(), "{name}");
    }
}
