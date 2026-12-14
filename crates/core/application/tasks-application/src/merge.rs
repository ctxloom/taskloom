//! Merging one project's tasks into another's: `taskloom tasks import`.
//!
//! The source is a project's store, read and never written; each of its
//! task streams is judged against the target's stream of the same harp,
//! page by page, by the task each page leaves ([`TaskState`], folded after
//! every page, the instants it holds included):
//!
//! - `added`: the target has no such task; every page is replayed;
//! - `already`: the two streams leave the same task page for page;
//! - `extended`: the target's pages are a prefix of the source's; the later
//!   ones are replayed;
//! - `ahead`: the source's pages are a prefix of the target's; nothing to do;
//! - `conflict`: both have a page past what they share (or share none);
//!   nothing is written for that task;
//! - `removed`: the source's task is removed and the target never held it;
//!   nothing is written.
//!
//! A page is replayed as the command that does what it did, run at the
//! instant it was recorded ([`crate::import::At`]), so a task keeps its
//! `created_at`, `status_set_at` and `deferred_since`. Each page's command id
//! derives from the source, the harp and the page's sequence
//! ([`page_command_id`]), so a run that stopped is resumed by the next, and
//! two racing runs send each page once. The command a page maps to is read
//! from the change it made to the folded task ([`command_of`]), which every
//! event carries whole, so no event is decoded.
//!
//! The source's tags are not judged by the target's schema: a replay is not
//! a write a person made (as the Go log's import).

use std::future::Future;
use std::path::Path;

use angzarr_embedded::angzarr_ports::tombstone;
use angzarr_embedded::v1::{CommandBook, EventPage, Uuid};
use angzarr_embedded::{ids, CommandBookExt, EventStore, OnRetryable, Registry, Stream, StreamRef};
use coded_diagnostic::Report;
use kernel_runner::Runner;
use ports::{Delay, Jitter, Project, ProjectIdentity, TaskStores, Timestamp};
use tasks::{
    AddTask, EditText, RemovalReason, RemoveTask, Retag, SetStatus, TaskAggregate, TaskCommand,
    TaskRejection, TaskState,
};

use crate::import::At;
use crate::task::task_cover;
use crate::view::{BLOCKS, DEFERS, INITIAL};
use crate::{failed, AppError, DeadLetter};

/// What to merge, and whether to.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct MergeRequest {
    /// The target project, else the work root's.
    pub project: Option<String>,
    /// The source: a project id, or a path to a project's `state.db`
    /// ([`is_path`]).
    pub source: String,
    /// Make the change; without it, only report.
    pub apply: bool,
}

/// What became of one source task.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Added,
    Already,
    Extended,
    Ahead,
    Conflict,
    Removed,
}

impl Outcome {
    /// The word the report spells it as.
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Added => "added",
            Outcome::Already => "already",
            Outcome::Extended => "extended",
            Outcome::Ahead => "ahead",
            Outcome::Conflict => "conflict",
            Outcome::Removed => "removed",
        }
    }
}

/// One source task's part of a merge.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Merged {
    pub harp_id: String,
    pub outcome: Outcome,
    /// The pages replayed (or, without `apply`, to replay).
    pub events: usize,
    /// For a conflict, the fields on which the two tasks now differ.
    pub differs: Vec<&'static str>,
}

/// What a merge did, or without `apply` would do.
#[derive(Clone, PartialEq, Debug)]
pub struct Merging {
    pub source: Project,
    /// The target; `None` when the work root has no project yet and the
    /// merge only reports.
    pub target: Option<Project>,
    pub applied: bool,
    /// Each source task, by harp.
    pub tasks: Vec<Merged>,
    pub dead_letters: Vec<DeadLetter>,
}

impl Merging {
    /// The pages replayed, or to replay.
    pub fn events(&self) -> usize {
        self.tasks.iter().map(|t| t.events).sum()
    }

    /// How many tasks ended as `outcome`.
    pub fn count(&self, outcome: Outcome) -> usize {
        self.tasks.iter().filter(|t| t.outcome == outcome).count()
    }

    /// Whether a merge would write something.
    pub fn would_change(&self) -> bool {
        self.events() > 0
    }
}

/// The merge use case, as a driving adapter calls it.
pub trait MergeService {
    /// Merge the source's tasks into the target project's store; refused
    /// when the source has no store ([`AppError::ImportNoSource`]) or is the
    /// target ([`AppError::ImportSameProject`]).
    fn merge(
        &mut self,
        request: MergeRequest,
    ) -> impl Future<Output = Result<Merging, AppError>> + Send;
}

/// Whether `source` names a store file rather than a project id: it holds
/// a path separator, or ends `.db`. A project id is words and hyphens.
pub fn is_path(source: &str) -> bool {
    source.contains(['/', '\\']) || source.ends_with(".db")
}

/// The project a source names.
fn source_project<I: ProjectIdentity>(identity: &mut I, source: &str) -> Result<Project, AppError> {
    if is_path(source) {
        let store = Path::new(source).to_path_buf();
        let id = store
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or("source")
            .to_string();
        return Ok(Project {
            id,
            root: None,
            store,
            legacy_dissent: None,
        });
    }
    identity
        .for_read(Some(source))
        .map_err(AppError::Identity)?
        .ok_or_else(|| AppError::ImportNoSource {
            source: source.to_string(),
        })
}

/// A source task: its stream's pages since its last tombstone, and the
/// task each leaves.
struct SourceTask {
    harp_id: String,
    pages: Vec<EventPage>,
    states: Vec<TaskState>,
}

/// The task each prefix of `pages` leaves, folded as the kernel folds a
/// stream.
async fn folded(
    cover: &angzarr_embedded::v1::Cover,
    pages: &[EventPage],
    registry: &Registry,
) -> Result<Vec<TaskState>, AppError> {
    let mut states = Vec::with_capacity(pages.len());
    for upto in 1..=pages.len() {
        let stream = Stream::<TaskAggregate>::replay(cover.clone(), &pages[..upto], registry)
            .await
            .map_err(|e| AppError::Failed(Report::of(&e)))?;
        states.push(stream.state().state().clone());
    }
    Ok(states)
}

/// `pages` since the last tombstone: a purged stream's events are gone.
fn live(pages: Vec<EventPage>) -> Vec<EventPage> {
    let from = pages.iter().rposition(tombstone::is).map_or(0, |at| at + 1);
    pages.into_iter().skip(from).collect()
}

/// Every task stream `store` holds, folded.
async fn source_tasks<S: EventStore>(
    store: &S,
    registry: &Registry,
) -> Result<Vec<SourceTask>, AppError> {
    let mut tasks = Vec::new();
    for cover in store.covers(tasks::TASK_DOMAIN).await.map_err(failed)? {
        let at = StreamRef::try_from(&cover).map_err(failed)?;
        let slice = store.read(at, 0, None).await.map_err(failed)?;
        let pages = live(slice.pages);
        if pages.is_empty() {
            continue;
        }
        let states = folded(&cover, &pages, registry).await?;
        let harp_id = states[0].harp_id.clone();
        tasks.push(SourceTask {
            harp_id,
            pages,
            states,
        });
    }
    tasks.sort_by(|a, b| a.harp_id.cmp(&b.harp_id));
    Ok(tasks)
}

/// The fields on which two tasks differ, by name.
fn differing(a: &TaskState, b: &TaskState) -> Vec<&'static str> {
    let mut fields = Vec::new();
    if a.origin_session != b.origin_session {
        fields.push("origin_session");
    }
    if a.status != b.status {
        fields.push("status");
    }
    if a.tags != b.tags {
        fields.push("tags");
    }
    if a.text != b.text {
        fields.push("text");
    }
    if a.trigger != b.trigger {
        fields.push("trigger");
    }
    fields
}

/// What becomes of a source task whose pages leave `source` after each,
/// against the target's that leave `target`: the outcome, the page to
/// replay from, and for a conflict how the two differ.
pub(crate) fn judge(
    source: &[TaskState],
    target: &[TaskState],
) -> (Outcome, usize, Vec<&'static str>) {
    let (n, m) = (source.len(), target.len());
    if m == 0 {
        let removed = source.last().is_some_and(|s| s.removed);
        return match removed {
            true => (Outcome::Removed, n, Vec::new()),
            false => (Outcome::Added, 0, Vec::new()),
        };
    }
    let shared = source
        .iter()
        .zip(target)
        .take_while(|(s, t)| s == t)
        .count();
    match (shared == n, shared == m) {
        (true, true) => (Outcome::Already, n, Vec::new()),
        (false, true) => (Outcome::Extended, shared, Vec::new()),
        (true, false) => (Outcome::Ahead, n, Vec::new()),
        (false, false) => {
            let differs = differing(&source[n - 1], &target[m - 1]);
            (Outcome::Conflict, n, differs)
        }
    }
}

/// The command that does what the page leaving `after` did to the task
/// that was `before` (`None` for the first page).
pub(crate) fn command_of(before: Option<&TaskState>, after: &TaskState) -> TaskCommand {
    let Some(before) = before else {
        // A task holds a trigger exactly while parked (Deferred or Blocked),
        // and a parked status is always given with its trigger.
        let deferred = !after.trigger.is_empty();
        return AddTask {
            harp_id: after.harp_id.clone(),
            text: after.text.clone(),
            status: Some(after.status.clone()),
            trigger: deferred.then(|| after.trigger.clone()),
            tags: after.tags.clone(),
            origin_session: (!after.origin_session.is_empty())
                .then(|| after.origin_session.clone()),
            defers: DEFERS.to_string(),
            blocks: BLOCKS.to_string(),
            initial: match after.prior_status.is_empty() {
                true => INITIAL.to_string(),
                false => after.prior_status.clone(),
            },
        }
        .into();
    };
    if after.removed && !before.removed {
        return RemoveTask {
            reason: RemovalReason::Removed,
        }
        .into();
    }
    if after.status != before.status
        || after.trigger != before.trigger
        || after.prior_status != before.prior_status
    {
        // A task holds a trigger exactly while parked (Deferred or Blocked),
        // and a parked status is always given with its trigger.
        let deferred = !after.trigger.is_empty();
        return SetStatus {
            status: Some(after.status.clone()),
            trigger: deferred.then(|| after.trigger.clone()),
            defers: DEFERS.to_string(),
            blocks: BLOCKS.to_string(),
            initial: INITIAL.to_string(),
        }
        .into();
    }
    if after.tags != before.tags {
        return Retag {
            add: after
                .tags
                .iter()
                .filter(|t| !before.tags.contains(t))
                .cloned()
                .collect(),
            remove: before
                .tags
                .iter()
                .filter(|t| !after.tags.contains(t))
                .cloned()
                .collect(),
        }
        .into();
    }
    // A text edit, even to the text it had: the one event that changes
    // nothing it carries.
    EditText {
        text: after.text.clone(),
    }
    .into()
}

/// The instant a page is replayed at: a status's or an add's is the
/// task's own (an old event's `at` is read in preference), any other the
/// page's `recorded_at`; never earlier than the page before.
pub(crate) fn instant_of(
    page: &EventPage,
    before: Option<&TaskState>,
    after: &TaskState,
    floor: Timestamp,
) -> Timestamp {
    let recorded = page
        .meta
        .as_ref()
        .and_then(|meta| meta.recorded_at)
        .unwrap_or(after.status_set_at);
    let changed_status = before.is_none_or(|b| {
        b.status != after.status
            || b.trigger != after.trigger
            || b.prior_status != after.prior_status
    });
    let at = match changed_status {
        true => after.status_set_at,
        false => recorded,
    };
    let (seconds, nanos) = (at.seconds, at.nanos).max((floor.seconds, floor.nanos));
    Timestamp { seconds, nanos }
}

/// What a command id derived from a source page is prefixed with, so it can
/// equal no other id derived the same way.
const PAGE_ID_PREFIX: &str = "ctxloom-task-import:";

/// The command id the page `sequence` of the task `harp_id` of the project
/// `source` is imported under: a fact's id (angzarr's `external_fact_id`)
/// whose external id is the page's address.
pub fn page_command_id(source: &str, harp_id: &str, sequence: usize) -> Uuid {
    ids::external_fact_id(&format!("{PAGE_ID_PREFIX}{source}:{harp_id}:{sequence}"))
}

/// [`MergeService::merge`] over the ports.
pub(crate) async fn merge<I, S, D>(
    identity: &mut I,
    stores: &mut S,
    delay: &mut D,
    retry: OnRetryable,
    registry: &Registry,
    dead_letters: &mut Vec<DeadLetter>,
    request: MergeRequest,
) -> Result<Merging, AppError>
where
    I: ProjectIdentity,
    S: TaskStores,
    D: Delay + Jitter + Send,
{
    let source = source_project(identity, &request.source)?;
    // The source is read whole, then let go: the target opens in its place.
    let tasks = {
        let store = stores
            .open_existing(&source)
            .await
            .map_err(failed)?
            .ok_or_else(|| AppError::ImportNoSource {
                source: request.source.clone(),
            })?;
        source_tasks(store, registry).await?
    };
    let pinned = request.project.as_deref();
    let target = match request.apply {
        true => Some(identity.for_write(pinned).map_err(AppError::Identity)?),
        false => identity.for_read(pinned).map_err(AppError::Identity)?,
    };
    if let Some(target) = &target {
        if target.id == source.id || target.store == source.store {
            return Err(AppError::ImportSameProject {
                project: target.id.clone(),
            });
        }
    }
    let mut merging = Merging {
        source: source.clone(),
        target: target.clone(),
        applied: request.apply,
        tasks: Vec::new(),
        dead_letters: Vec::new(),
    };
    let held = match (&target, request.apply) {
        (Some(target), true) => Some(stores.open(target).await.map_err(failed)?),
        (Some(target), false) => stores.open_existing(target).await.map_err(failed)?,
        (None, _) => None,
    };
    for task in &tasks {
        let cover = task_cover(&task.harp_id);
        let theirs = match held {
            Some(store) => {
                let at = StreamRef::try_from(&cover).map_err(failed)?;
                let slice = store.read(at, 0, None).await.map_err(failed)?;
                let pages = live(slice.pages);
                match pages.is_empty() {
                    true => Vec::new(),
                    false => folded(&cover, &pages, registry).await?,
                }
            }
            None => Vec::new(),
        };
        let (outcome, from, differs) = judge(&task.states, &theirs);
        let replay = matches!(outcome, Outcome::Added | Outcome::Extended);
        let events = if replay { task.pages.len() - from } else { 0 };
        if replay && request.apply {
            let store = held.expect("a merge that applies has its target open");
            let mut floor = Timestamp::default();
            for sequence in from..task.pages.len() {
                let before = sequence.checked_sub(1).map(|b| &task.states[b]);
                let after = &task.states[sequence];
                let at = instant_of(&task.pages[sequence], before, after, floor);
                floor = at;
                let command = command_of(before, after);
                let id = page_command_id(&source.id, &task.harp_id, sequence);
                let mut clock = At(at);
                let mut runner = Runner {
                    registry,
                    clock: &mut clock,
                    delay: &mut *delay,
                    retry,
                    dead_letters: &mut *dead_letters,
                };
                let book = CommandBook::command_of(cover.clone(), &command);
                runner
                    .run::<TaskAggregate, TaskRejection, _>(store, book, &id)
                    .await??;
            }
        }
        merging.tasks.push(Merged {
            harp_id: task.harp_id.clone(),
            outcome,
            events,
            differs,
        });
    }
    merging.dead_letters = std::mem::take(dead_letters);
    Ok(merging)
}

#[cfg(test)]
#[path = "merge.test.rs"]
mod tests;
