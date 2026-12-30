//! Acceptance: `taskloom tasks watch`, the real binary in a temporary home: its
//! priming line at once, a line for a task another process adds, one JSON
//! document a line, and a clean exit at SIGINT or SIGTERM (on Windows, at
//! a Ctrl-Break sent to its process group). Each watch runs
//! with stdin from /dev/null, as the VS Code extension starts it, and a
//! closed stdin never stops it; a test that ends with it still running
//! kills it (its own child, by pid), and one whose stop a mutant broke is
//! killed by the mutation gate, which kills whatever its run leaves. The
//! test waits on
//! the stream's lines (each wait bounded, so a stream that never answers
//! fails rather than hangs), never on a sleep. Then the stream in
//! process, its ticks injected, over a prune's halves.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use serde_json::Value;

use super::{binary, disk, one_document, Env, Isolated};

/// How long a line may take before the stream is judged not to answer.
const PATIENCE: Duration = Duration::from_secs(30);

/// A running `taskloom tasks watch`, killed if a test ends with it still running.
pub(super) struct Watching {
    child: Option<Child>,
    lines: Receiver<String>,
}

impl Watching {
    pub(super) fn start(env: &Env, args: &[&str]) -> Watching {
        let mut command = Command::new(binary());
        // A process group of its own on Windows, so a Ctrl-Break sent to
        // it (`ctrl_break`) reaches the watch alone.
        let mut child = os::own_group(&mut command)
            .args(["tasks", "watch"])
            .args(args)
            .isolated(env.home.path())
            .working_in(env.project.path())
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            // As the VS Code extension spawns it: stdin is /dev/null, closed
            // from the start.
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("taskloom tasks watch starts");
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Watching {
            child: Some(child),
            lines,
        }
    }

    /// The stream's next line.
    pub(super) fn line(&self) -> String {
        self.lines
            .recv_timeout(PATIENCE)
            .unwrap_or_else(|e| panic!("no line from watch: {e}"))
    }

    /// The stream's next line if one comes within `within`.
    pub(super) fn try_line(&self, within: Duration) -> Option<String> {
        self.lines.recv_timeout(within).ok()
    }

    /// Send `signal` and wait for the process to end; whatever it wrote
    /// after the lines already read must be nothing. Its status, on unix.
    ///
    /// Windows has no signal to send one process: there the process is
    /// killed, its status says nothing of a clean end, and `None` says so.
    /// (Its clean stop at a Ctrl-Break sent to its group is
    /// `ctrl_break`'s.)
    pub(super) fn stop(mut self, signal: &str) -> Option<ExitStatus> {
        let mut child = self.child.take().unwrap();
        if os::host().flavor() != os::Flavor::Unix {
            child.kill().expect("watch is killed");
            let status = child.wait().expect("watch ends");
            self.finish(status);
            return None;
        }
        let sent = Command::new("kill")
            .args([&format!("-{signal}"), &child.id().to_string()])
            .status()
            .expect("kill runs");
        assert!(sent.success(), "kill -{signal}");
        let status = child.wait().expect("watch ends");
        Some(self.finish(status))
    }

    /// Send a Ctrl-Break to the process's group (Windows) and wait for it
    /// to end; whatever it wrote after the lines already read must be
    /// nothing. Its status.
    fn ctrl_break(mut self) -> ExitStatus {
        let mut child = self.child.take().unwrap();
        os::ctrl_break(&child).expect("a Ctrl-Break is sent");
        let status = child.wait().expect("watch ends");
        self.finish(status)
    }

    /// Whether the process is still running.
    pub(super) fn alive(&mut self) -> bool {
        let child = self.child.as_mut().unwrap();
        child.try_wait().expect("the watch's status").is_none()
    }

    /// `status`, once nothing more was written.
    fn finish(&self, status: ExitStatus) -> ExitStatus {
        match self.lines.recv_timeout(PATIENCE) {
            Err(RecvTimeoutError::Disconnected) => {}
            other => panic!("watch wrote more, or its stdout stayed open: {other:?}"),
        }
        status
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The stream's priming line, for `project` (owner-authorised with slice D
/// approval 2026-11-03: it was `{"event":"changed","kind":"tasks",
/// "project":...}`, now the versioned `primed` line carrying a cursor,
/// whose resumed forms `watch_cursor.test.rs` holds).
fn primed(line: &str, project: &str) -> Value {
    let mut line = one_document(line);
    let cursor = line["cursor"].take();
    assert!(cursor.as_str().is_some_and(|c| !c.is_empty()), "{line}");
    assert_eq!(
        line,
        serde_json::json!({"event": "primed", "kind": "tasks", "project": project, "cursor": null})
    );
    cursor
}

/// A change line for the task `text`, for `project`: the event, its stream
/// and sequence, the task as it is, and a cursor (owner-authorised with
/// slice D approval 2026-11-03; the line was the same as the priming one,
/// naming no task).
fn changed(line: &str, project: &str, text: &str) -> Value {
    let line = one_document(line);
    assert_eq!(line["event"], "changed", "{line}");
    assert_eq!(line["project"], project, "{line}");
    assert_eq!(line["sequence"], 0, "{line}");
    assert_eq!(line["task"]["text"], text, "{line}");
    assert!(line["cursor"].as_str().is_some_and(|c| !c.is_empty()));
    line
}

#[test]
fn test_watch_writes_a_line_at_once_and_one_for_a_task_another_process_adds() {
    let env = Env::new("watch-harp");
    env.seed("Before");
    let shown = env.run(&["manage", "project", "show", "--format", "json"]);
    let project = one_document(&shown.stdout)["project_id"]
        .as_str()
        .expect("the project")
        .to_string();

    let watching = Watching::start(&env, &[]);
    // A subscriber renders the current state from the first line, so it
    // comes before any change; one JSON document a line.
    primed(&watching.line(), &project);

    let added = env.run(&["tasks", "add", "After"]);
    assert!(added.ok, "{}", added.said());
    changed(&watching.line(), &project, "After");

    if let Some(status) = watching.stop("INT") {
        assert!(status.success(), "SIGINT is a clean end: {status}");
    }
}

#[test]
fn test_watch_ends_cleanly_at_sigterm_and_watches_a_pinned_project() {
    let env = Env::new("watch-term-harp");
    env.seed("Seed");
    let shown = env.run(&["manage", "project", "show", "--format", "json"]);
    let project = one_document(&shown.stdout)["project_id"]
        .as_str()
        .unwrap()
        .to_string();
    // Owner-authorised with slice D approval 2026-11-03: the watch ran from
    // a home that had never heard of the project, and the old watch wrote
    // its priming line for it all the same (the bug slice D reverses: an
    // unknown project exits 1). It now runs in the same home, from another
    // work tree, which is what pinning a project is for.
    let Env {
        home,
        project: here,
        ..
    } = env;
    let elsewhere = Env {
        home,
        project: super::Temp::new(),
        session: "watch-term-elsewhere",
    };
    let watching = Watching::start(&elsewhere, &["--project", &project, "--format", "json"]);
    primed(&watching.line(), &project);
    if let Some(status) = watching.stop("TERM") {
        assert!(status.success(), "SIGTERM is a clean end: {status}");
    }
    drop(here);
}

/// Go's watch stops at os.Interrupt and SIGTERM, which on Windows are
/// Ctrl-C and Ctrl-Break, and a console's close, logoff and shutdown. A
/// Ctrl-Break is the one another process can send (to a process group):
/// the watch stops at it cleanly rather than being ended by the default
/// handler. Windows alone: unix has no console events.
#[test]
fn test_watch_ends_cleanly_at_a_ctrl_break_on_windows() {
    if os::host().flavor() != os::Flavor::Windows {
        return;
    }
    let env = Env::new("watch-break-harp");
    env.seed("Seed");
    let watching = Watching::start(&env, &[]);
    assert_eq!(one_document(&watching.line())["event"], "primed");
    let status = watching.ctrl_break();
    assert!(status.success(), "a Ctrl-Break is a clean end: {status}");
}

#[test]
fn test_watch_where_there_is_no_project_says_so_and_binds_none() {
    let env = Env::new("watch-none-harp");
    let ran = env.run(&["tasks", "watch", "--format", "text"]);
    assert!(!ran.ok);
    assert!(!ran.answered());
    assert_eq!(
        ran.said(),
        "taskloom: no project here yet; add a task first (taskloom tasks add \"<task text>\")\n"
    );
    assert!(
        !disk::exists(env.home.path().join(".taskloom")),
        "a watch binds no project and creates nothing"
    );

    let ran = env.run(&["tasks", "watch", "--format", "json"]);
    assert!(!ran.ok);
    assert!(!ran.answered(), "an error leaves stdout empty");
    assert_eq!(ran.error()["code"], super::codes::watch_no_project());
}

#[test]
fn test_watch_with_stdin_from_dev_null_stays_up_and_answers_each_change() {
    // The VS Code extension spawns `taskloom tasks watch` with stdin ignored: a
    // watch that ended at a closed stdin wrote one line and exited, and
    // its tasks never updated live.
    let env = Env::new("watch-devnull-harp");
    env.seed("Seed");
    let mut watching = Watching::start(&env, &[]);
    assert_eq!(one_document(&watching.line())["event"], "primed");

    let added = env.run(&["tasks", "add", "Another"]);
    assert!(added.ok, "{}", added.said());
    assert_eq!(one_document(&watching.line())["event"], "changed");
    assert!(watching.alive(), "a closed stdin does not end the watch");

    if let Some(status) = watching.stop("TERM") {
        assert!(status.success(), "SIGTERM is a clean end: {status}");
    }
}

// A note-only change (no text, status or tag moved) is a line too, carrying
// every note the task holds after it.
#[test]
fn test_watch_writes_a_line_with_the_tasks_notes_for_a_note_only_change() {
    let env = Env::new("watch-note-harp");
    let harp = env.seed("Noted")["harp_id"]
        .as_str()
        .expect("harp_id")
        .to_string();
    let watching = Watching::start(&env, &[]);
    assert_eq!(one_document(&watching.line())["event"], "primed");

    let noted = env.run(&["tasks", "note", "add", &harp, "Checked the lock file"]);
    assert!(noted.ok, "{}", noted.said());
    let line = one_document(&watching.line());
    assert_eq!(line["event"], "changed", "{line}");
    assert_eq!(line["harp_id"], harp.as_str(), "{line}");
    assert_eq!(line["sequence"], 1, "{line}");
    let notes = &line["task"]["notes"];
    assert_eq!(notes[0]["id"], 1, "{line}");
    assert_eq!(notes[0]["text"], "Checked the lock file", "{line}");
    assert_eq!(notes[0]["origin_session"], "watch-note-harp", "{line}");

    if let Some(status) = watching.stop("INT") {
        assert!(status.success(), "SIGINT is a clean end: {status}");
    }
}

// ------------------------------------------------- in process, tick by tick

/// The stream in process, over the binary's own store and use cases, its
/// ticks injected: each tick first does one step to the database through
/// a handle of its own (another process's), then the stream polls, so
/// what lands between which polls is chosen, not raced for. A burst's line
/// is written at its first quiet tick.
mod ticked {
    use std::collections::VecDeque;
    use std::future::poll_fn;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::task::Poll;

    use angzarr_embedded::angzarr_store_sqlite::connect;
    use angzarr_embedded::angzarr_store_sqlite::SqliteStore;
    use angzarr_embedded::v1::event_meta::Causation;
    #[cfg(feature = "purge")]
    use angzarr_embedded::v1::CommandBook;
    use angzarr_embedded::v1::{Cover, EventMeta, EventPage, Sequence, Uuid};
    #[cfg(feature = "purge")]
    use angzarr_embedded::{ids, CommandBookExt, Kernel, Payload, Purge, Sampled};
    use angzarr_embedded::{Any, EventStore, StreamRef, Timestamp, Write};
    use harp_names::HarpNames;
    use ports::{Project, ProjectIdentity};
    use system::System;
    use task_store_sqlite::SqliteStores;
    #[cfg(feature = "purge")]
    use tasks::{AddTask, RemovalReason, RemoveTask, TaskAggregate, TaskCommand, TASK_DOMAIN};
    use tasks_application::{ListQuery, NewTask, Service, TaskService};
    use tasks_watch::{Settings, Ticks};

    /// The one project, wherever the call is from.
    struct Here(Project);

    impl ProjectIdentity for Here {
        fn for_write(&mut self, _: Option<&str>) -> Result<Project, coded_diagnostic::Report> {
            Ok(self.0.clone())
        }
        fn for_read(
            &mut self,
            _: Option<&str>,
        ) -> Result<Option<Project>, coded_diagnostic::Report> {
            Ok(Some(self.0.clone()))
        }
        fn every_project(&mut self) -> Result<Vec<Project>, coded_diagnostic::Report> {
            Ok(vec![self.0.clone()])
        }
        fn rootless_directory(&mut self) -> Result<Option<String>, coded_diagnostic::Report> {
            Ok(None)
        }
    }

    type Real = Service<Here, SqliteStores, HarpNames, System, System>;

    fn service(project: &Project) -> Real {
        Service::new(
            Here(project.clone()),
            SqliteStores::new(crate::tests::os()),
            HarpNames,
            System,
            System,
        )
    }

    /// What another process does before a tick's poll.
    #[derive(Clone, Debug)]
    enum Step {
        /// Nothing: a quiet tick.
        Quiet,
        /// A prune's removal of the task, without its purge.
        #[cfg(feature = "purge")]
        Prune(String),
        /// A prune's purge of the task's stream, after its removal.
        #[cfg(feature = "purge")]
        Purge(String),
        /// A prune whole: its removal, then its purge.
        #[cfg(feature = "purge")]
        Pruned(String),
        /// A prune whole, then a task minted on the freed harp with this
        /// text: the harp's stream started again.
        #[cfg(feature = "purge")]
        Reminted(String, String),
        /// A commit outside the task domain: the store's token moves, and
        /// no task changes.
        Elsewhere,
    }

    #[cfg(feature = "purge")]
    fn task_stream(harp: &str) -> Cover {
        Cover {
            aggregate: TASK_DOMAIN.to_string(),
            root: ids::compute_root(TASK_DOMAIN, harp).ok(),
            edition: None,
        }
    }

    #[cfg(feature = "purge")]
    /// Run `command` on `harp`'s stream in `store`, as command `id`.
    async fn command(store: &SqliteStore, harp: &str, command: TaskCommand, id: u8) {
        let book = CommandBook::command(task_stream(harp), command.to_any());
        let registry = tasks_application::registry();
        let sampled = Sampled {
            now: Timestamp::default(),
            command_id: Uuid::from_bytes([id; 16]),
        };
        Kernel::new(&registry)
            .on_retryable(kernel_runner::KERNEL_RETRY)
            .handle::<TaskAggregate, _>(store, book, &sampled)
            .await
            .unwrap_or_else(|failure| panic!("{failure:?}"))
            .accepted()
            .expect("the command accepted");
    }

    impl Step {
        async fn apply(self, store: &SqliteStore, elsewhere: &mut u64) {
            match self {
                Step::Quiet => {}
                #[cfg(feature = "purge")]
                Step::Prune(harp) => {
                    let removal = RemoveTask {
                        reason: RemovalReason::Pruned,
                    };
                    command(store, &harp, removal.into(), 0xee).await;
                }
                #[cfg(feature = "purge")]
                Step::Reminted(harp, text) => {
                    Box::pin(Step::Pruned(harp.clone()).apply(store, elsewhere)).await;
                    let add = AddTask {
                        harp_id: harp.clone(),
                        text,
                        status: None,
                        trigger: None,
                        tags: Vec::new(),
                        origin_session: None,
                        defers: tasks::DEFERRED.to_string(),
                        blocks: "Blocked".to_string(),
                        initial: tasks::TO_DO.to_string(),
                    };
                    command(store, &harp, add.into(), 0xdd).await;
                }
                #[cfg(feature = "purge")]
                Step::Pruned(harp) => {
                    Box::pin(Step::Prune(harp.clone()).apply(store, elsewhere)).await;
                    Box::pin(Step::Purge(harp).apply(store, elsewhere)).await;
                }
                #[cfg(feature = "purge")]
                Step::Purge(harp) => {
                    let stream = task_stream(&harp);
                    let stream = StreamRef::try_from(&stream).unwrap();
                    let head = store.head(stream).await.unwrap();
                    let deleted = store.purge(stream, head.next_sequence).await.unwrap();
                    assert!(deleted > 0, "the stream was there to purge");
                }
                Step::Elsewhere => {
                    let other = Cover {
                        aggregate: "elsewhere".to_string(),
                        root: Some(Uuid::from_bytes([7; 16])),
                        edition: None,
                    };
                    let id = Uuid::from_bytes([*elsewhere as u8 + 1; 16]);
                    let page = EventPage {
                        body: Some(angzarr_embedded::v1::event_page::Body::Event(Any {
                            type_url: "/elsewhere.v1.Event".to_string(),
                            value: Default::default(),
                        })),
                        meta: Some(EventMeta {
                            causation: Some(Causation::Command(
                                angzarr_embedded::v1::CommandCause {
                                    command_id: Some(id.clone()),
                                    provenance: None,
                                },
                            )),
                            correlation_id: Some(id),
                            recorded_at: Some(Timestamp::default()),
                            rules_version: "v1".to_string(),
                        }),
                        sequence: Some(Sequence::at(*elsewhere)),
                    };
                    let stream = StreamRef::try_from(&other).unwrap();
                    store
                        .write(Write::append("tasks", stream, *elsewhere, &[page]))
                        .await
                        .unwrap();
                    *elsewhere += 1;
                }
            }
        }
    }

    /// One step before each tick; once they run out, the stream is told
    /// to stop.
    struct Scripted {
        steps: VecDeque<Step>,
        other: SqliteStore,
        elsewhere: u64,
        done: Arc<AtomicBool>,
    }

    impl Ticks for Scripted {
        async fn tick(&mut self) {
            match self.steps.pop_front() {
                Some(step) => step.apply(&self.other, &mut self.elsewhere).await,
                None => {
                    self.done.store(true, Ordering::SeqCst);
                    poll_fn(|cx| {
                        cx.waker().wake_by_ref();
                        Poll::<()>::Pending
                    })
                    .await;
                }
            }
        }
    }

    /// The lines the stream writes over `steps`, for a project holding
    /// one task (`harp`) at the start; and the project's tasks after.
    fn watched(steps: impl Fn(&str) -> Vec<Step>) -> (usize, Vec<String>) {
        let dir = crate::tests::Temp::new();
        let project = Project {
            id: "jolly-mute-magma".to_string(),
            root: Some(dir.path().display().to_string()),
            store: dir.path().join("state.db"),
            legacy_dissent: None,
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut seeding = service(&project);
            let new = |text: &str| NewTask {
                text: text.to_string(),
                ..NewTask::default()
            };
            let harp = seeding.add(new("Pruned")).await.unwrap().task.harp_id;
            seeding.add(new("Kept")).await.unwrap();

            let done = Arc::new(AtomicBool::new(false));
            let mut ticks = Scripted {
                steps: steps(&harp).into(),
                other: SqliteStore::over(
                    connect::to_write(&project.store, &connect::Settings::default())
                        .await
                        .unwrap(),
                ),
                elsewhere: 0,
                done: Arc::clone(&done),
            };
            let stop = poll_fn(|_| {
                if done.load(Ordering::SeqCst) {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                }
            });
            let settings = Settings {
                format: presentation::Format::Json,
                project: None,
                since: None,
                heartbeat: None,
                prog: "taskloom",
            };
            let catalog = super::super::super::catalog().unwrap();
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let mut watching = service(&project);
            let code = tasks_watch::run(
                &mut watching,
                &settings,
                &mut ticks,
                stop,
                &catalog,
                &mut out,
                &mut err,
            )
            .await;
            assert_eq!(code.code(false), 0, "{}", String::from_utf8_lossy(&err));
            let lines = String::from_utf8(out).unwrap().lines().count();

            let listing = service(&project)
                .list(ListQuery {
                    all: true,
                    ..ListQuery::default()
                })
                .await
                .unwrap();
            let texts = listing.rows.iter().map(|r| r.task.text.clone()).collect();
            (lines, texts)
        })
    }

    #[cfg(feature = "purge")]
    #[test]
    fn test_a_prune_between_two_polls_is_one_line() {
        let (lines, tasks) = watched(|harp| vec![Step::Pruned(harp.to_string()), Step::Quiet]);
        assert_eq!(lines, 2, "the first line, and the prune's");
        assert_eq!(tasks, ["Kept"]);
    }

    #[cfg(feature = "purge")]
    #[test]
    fn test_a_poll_between_a_prunes_removal_and_its_purge_is_a_line_for_each() {
        // The purge moves the store's token though no task changes: a
        // line of its own (the owner's ruling on D7, 2026-10-30).
        let (lines, tasks) = watched(|harp| {
            vec![
                Step::Prune(harp.to_string()),
                Step::Quiet,
                Step::Purge(harp.to_string()),
                Step::Quiet,
            ]
        });
        assert_eq!(lines, 3, "the first line, the removal's, the purge's");
        assert_eq!(tasks, ["Kept"]);
    }

    #[test]
    fn test_quiet_ticks_write_nothing() {
        let (lines, tasks) = watched(|_| vec![Step::Quiet, Step::Quiet, Step::Quiet]);
        assert_eq!(lines, 1, "only the first");
        assert_eq!(tasks, ["Pruned", "Kept"]);
    }

    #[test]
    fn test_a_commit_no_task_sees_is_no_line() {
        // Owner-authorised with slice D approval 2026-11-03: it was a line
        // each (D7: no cursor, so any commit moved the token and was a
        // change to re-query on). Lines are now per task event: the token
        // moved, no task stream did, nothing is written.
        let (lines, tasks) = watched(|_| vec![Step::Elsewhere, Step::Quiet]);
        assert_eq!(lines, 1, "only the priming line");
        assert_eq!(tasks, ["Pruned", "Kept"]);
    }

    #[cfg(feature = "purge")]
    #[test]
    fn test_a_prune_and_a_mint_on_its_harp_as_long_as_before_is_seen_by_the_cursor() {
        // The harp freed and minted again unseen: the purge's tombstone is
        // an event the cursor's stream holds past its position, so the
        // stream is told expired and the new task is its next change, even
        // when the new stream is as long as the old (the limit of a
        // next-sequence cursor on a restarting stream is gone: sequences
        // never restart).
        let (lines, tasks) = watched(|harp| {
            vec![
                Step::Reminted(harp.to_string(), "Again".to_string()),
                Step::Quiet,
            ]
        });
        assert_eq!(lines, 3, "the priming line, the expiry, the new task");
        let mut tasks = tasks;
        tasks.sort();
        assert_eq!(tasks, ["Again", "Kept"]);
    }
}
