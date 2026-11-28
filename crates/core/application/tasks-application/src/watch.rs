//! Watching a project's tasks. A poll asks the store for its change token
//! ([`WatchedStores`]), which reads no stream, and answers whether it
//! moved. The token names the store's handle, so a store opened again is
//! always a change. Where the project has no store, a poll is the store's
//! look for one (for SQLite, at the filesystem).
//!
//! The token moves for any commit to the store, so it says only that a
//! scan is worth making. The scan ([`WatchService::after`]) reads each
//! task stream from where a cursor says the watcher is on it and answers
//! what is new: an event, with the task as the event leaves it, or the
//! word that a purge closed the stream past the watcher's position
//! ([`Found::Expired`]). The cursor is the
//! owner's ruling of 2026-11-03, which reverses D7's cut (2026-10-30: no
//! cursor): one position PER STREAM, since nothing numbers across
//! streams ([`Positions`]); the watch keeps none itself, the caller
//! holds them and hands them back.

use std::collections::BTreeMap;
use std::future::Future;

use angzarr_embedded::angzarr_ports::tombstone;
use angzarr_embedded::v1::event_page::Body;
use angzarr_embedded::v1::{Cover, EventPage};
use angzarr_embedded::{Domain, PageContext, Payload, ReadStore, ReadUnit, StreamRef};
use coded_diagnostic::Report;
use ports::{HeldToken, Project, ProjectIdentity, WatchedStores};
use tasks::{TaskAggregate, TaskEvent, TASK_DOMAIN};
use uuid::Uuid;

use crate::{failed, AppError, Note, Task};

/// Which project to watch: `project` pins one, overriding resolution.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct WatchRequest {
    pub project: Option<String>,
}

/// A project being watched, and its store's token as of the last poll.
pub struct Watch {
    pub project: Project,
    /// The store's token at the last poll; none before it had a store.
    token: Option<HeldToken>,
    /// Whether a poll has looked for the store yet.
    looked: bool,
}

/// A task stream: its edition (none: main) and its root. The order is the
/// store's listing order.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct StreamKey {
    pub edition: Option<String>,
    pub root: Uuid,
}

impl StreamKey {
    fn of(stream: &StreamRef<'_>) -> StreamKey {
        StreamKey {
            edition: stream.edition.map(str::to_string),
            root: stream.root,
        }
    }
}

/// Where a watcher is on each task stream: the next sequence it has yet to
/// see. A stream with no entry is read from its start.
pub type Positions = BTreeMap<StreamKey, u64>;

/// A task as an event left it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Seen {
    pub harp_id: String,
    pub text: String,
    pub status: String,
    /// Each tag in its canonical spelling, sorted.
    pub tags: Vec<String>,
    /// Whether this event (or an earlier one) removed the task.
    pub removed: bool,
    /// Every note the task holds, in the order they were added.
    pub notes: Vec<Note>,
}

/// What a scan found new.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Found {
    /// The event at `sequence` of `stream`, and the task as it leaves it.
    Event {
        stream: StreamKey,
        sequence: u64,
        task: Seen,
    },
    /// A purge closed `stream` at or past the watcher's position: the
    /// events it had not seen below the tombstone are deleted. The watcher
    /// continues at `resumed_at`, the sequence after the tombstone, and
    /// what follows for it in the scan is what was written after it. (A
    /// position beyond the stream's head, never a purge's doing, is told
    /// the same with `resumed_at` 0: the stream is read from its start.)
    Expired { stream: StreamKey, resumed_at: u64 },
}

impl Watch {
    /// Whether the last poll looked for the project's store and found
    /// none: a watch of such a project names one never written to. A
    /// watch that has not polled yet lacks nothing.
    pub fn lacks_store(&self) -> bool {
        self.looked && self.token.is_none()
    }

    /// A watch of `project` whose store a poll looked for and did not
    /// find: what a fake [`WatchService`] hands out for a project never
    /// written to.
    pub fn without_store(project: Project) -> Watch {
        Watch {
            project,
            token: None,
            looked: true,
        }
    }

    /// A watch of `project` that has seen no token yet: what a fake
    /// [`WatchService`] hands out. Its first poll that finds a store is a
    /// change.
    pub fn of(project: Project) -> Watch {
        Watch {
            project,
            token: None,
            looked: false,
        }
    }
}

/// Watching, as a driving adapter calls it. The futures are `Send`, as
/// [`crate::TaskService`]'s are.
pub trait WatchService {
    /// Start watching the project `request` names, as its store is now;
    /// `None` when the work root has no project yet. Resolving never
    /// mints: a watch binds no project.
    fn watch(
        &mut self,
        request: WatchRequest,
    ) -> impl Future<Output = Result<Option<Watch>, AppError>> + Send;

    /// Whether `watch`'s store has changed (its change token moved) since
    /// the last poll, or since the watch began. No stream is read; while
    /// the project has no store, nothing has changed.
    fn poll(&mut self, watch: &mut Watch) -> impl Future<Output = Result<bool, AppError>> + Send;

    /// Where every task stream of the project's store ends now.
    fn heads(&mut self, watch: &Watch) -> impl Future<Output = Result<Positions, AppError>> + Send;

    /// What is new on the task streams since `positions`, in one moment of
    /// the store: per stream in sequence order, the streams in the
    /// store's order; no order across streams is promised.
    fn after(
        &mut self,
        watch: &Watch,
        positions: &Positions,
    ) -> impl Future<Output = Result<Vec<Found>, AppError>> + Send;
}

/// Watching over the two ports it needs: the project's resolution and its
/// store's change token. Borrowed from the service for one call.
pub(crate) struct Watching<'s, I, S> {
    pub identity: &'s mut I,
    pub stores: &'s mut S,
}

impl<I: ProjectIdentity, S: WatchedStores> Watching<'_, I, S> {
    /// [`WatchService::watch`].
    pub(crate) async fn watch(&mut self, request: WatchRequest) -> Result<Option<Watch>, AppError> {
        let Some(project) = self
            .identity
            .for_read(request.project.as_deref())
            .map_err(AppError::Identity)?
        else {
            return Ok(None);
        };
        let mut watch = Watch::of(project);
        self.poll(&mut watch).await?;
        Ok(Some(watch))
    }

    /// [`WatchService::poll`].
    pub(crate) async fn poll(&mut self, watch: &mut Watch) -> Result<bool, AppError> {
        watch.looked = true;
        let Some(token) = self
            .stores
            .change_token(&watch.project)
            .await
            .map_err(failed)?
        else {
            return Ok(false);
        };
        let moved = watch.token != Some(token);
        watch.token = Some(token);
        Ok(moved)
    }
}

impl<I, S: WatchedStores> Watching<'_, I, S> {
    /// [`WatchService::heads`].
    pub(crate) async fn heads(&mut self, watch: &Watch) -> Result<Positions, AppError> {
        let Some(store) = self
            .stores
            .open_existing(&watch.project)
            .await
            .map_err(failed)?
        else {
            return Ok(Positions::new());
        };
        let mut reads = store.begin_read().await.map_err(failed)?;
        let mut heads = Positions::new();
        for cover in reads.covers(TASK_DOMAIN).await.map_err(failed)? {
            let stream = StreamRef::try_from(&cover).map_err(failed)?;
            let head = reads.head(stream).await.map_err(failed)?;
            heads.insert(StreamKey::of(&stream), head.next_sequence);
        }
        Ok(heads)
    }

    /// [`WatchService::after`].
    pub(crate) async fn after(
        &mut self,
        watch: &Watch,
        positions: &Positions,
    ) -> Result<Vec<Found>, AppError> {
        let Some(store) = self
            .stores
            .open_existing(&watch.project)
            .await
            .map_err(failed)?
        else {
            return Ok(Vec::new());
        };
        let mut reads = store.begin_read().await.map_err(failed)?;
        let mut found = Vec::new();
        for cover in reads.covers(TASK_DOMAIN).await.map_err(failed)? {
            let stream = StreamRef::try_from(&cover).map_err(failed)?;
            let key = StreamKey::of(&stream);
            let mut from = positions.get(&key).copied().unwrap_or(0);
            let mut slice = reads.read(stream, from, None).await.map_err(failed)?;
            let mut expired = false;
            if slice.next_sequence < from {
                // A position beyond the head, which a purge never causes
                // (sequences do not restart): a cursor of another store.
                // The stream is read from its start.
                found.push(Found::Expired {
                    stream: key.clone(),
                    resumed_at: 0,
                });
                (from, expired) = (0, true);
                slice = reads.read(stream, 0, None).await.map_err(failed)?;
            }
            // The stream restarts at its last tombstone: what the watcher
            // had not seen below it is gone, and the task is the default
            // again there.
            let closed = slice.pages.iter().rposition(tombstone::is);
            let (mut task, new, from) = match closed {
                Some(at) => {
                    if !expired {
                        found.push(Found::Expired {
                            stream: key.clone(),
                            resumed_at: slice.pages[at].sequence + 1,
                        });
                    }
                    (TaskAggregate::default(), &slice.pages[at + 1..], 0)
                }
                None => (TaskAggregate::default(), &slice.pages[..], from),
            };
            if new.is_empty() {
                continue;
            }
            // The task as it stood before the first new event.
            if from > 0 {
                let before = reads.read(stream, 0, Some(from)).await.map_err(failed)?;
                for page in &before.pages {
                    fold(&mut task, &cover, page)?;
                }
            }
            for page in new {
                fold(&mut task, &cover, page)?;
                found.push(Found::Event {
                    stream: key.clone(),
                    sequence: page.sequence,
                    task: seen(&task),
                });
            }
        }
        Ok(found)
    }
}

/// `page` folded into `task`.
fn fold(task: &mut TaskAggregate, cover: &Cover, page: &EventPage) -> Result<(), AppError> {
    if tombstone::is(page) {
        *task = TaskAggregate::default();
        return Ok(());
    }
    let Some(Body::Event(payload)) = page.body.clone() else {
        return Ok(());
    };
    let event = TaskEvent::from_any(&payload).map_err(|e| AppError::Failed(Report::of(&e)))?;
    let at = PageContext {
        cover: Some(cover),
        sequence: page.sequence,
        meta: page.meta.as_ref(),
    };
    TaskAggregate::apply(task, &event, &at);
    Ok(())
}

/// The task `aggregate` holds, as a watcher is told of it.
fn seen(aggregate: &TaskAggregate) -> Seen {
    let state = aggregate.state();
    let task = Task::of(state);
    Seen {
        harp_id: task.harp_id,
        text: task.text,
        status: task.status,
        tags: task.tags.iter().map(ToString::to_string).collect(),
        removed: state.removed,
        // red: task notes (used-elite): the task's notes, whole.
        notes: Vec::new(),
    }
}

#[cfg(test)]
#[path = "watch.test.rs"]
mod tests;
