//! A task as the application answers with it: the folded state and the
//! values derived from it when read.

use ports::Timestamp;
use sha2::{Digest, Sha256};
use tasks::{Tag, TaskState, DEFERRED, TO_DO};

use crate::Project;

/// The status of a task being worked on.
pub const IN_PROGRESS: &str = "In Progress";
/// The status of a finished task.
pub const DONE: &str = "Done";
/// The status of a task put away.
pub const ARCHIVED: &str = "Archived";

/// The status of a task waiting on something, which it names as its
/// trigger (its blocker): entered only with one, like Deferred.
pub const BLOCKED: &str = "Blocked";

/// The default statuses, in their display order. The set is open: a task
/// may hold any status not starting with `@`.
pub const DEFAULT_STATUSES: [&str; 6] = [IN_PROGRESS, TO_DO, BLOCKED, DEFERRED, DONE, ARCHIVED];

/// The status entered with a blocker: what a command that can block a task
/// carries as its `blocks`. The default taxonomy's until the taxonomy is
/// configured.
pub const BLOCKS: &str = BLOCKED;

/// The status a trigger defers a task to, which needs a trigger: what a
/// command that can defer a task carries as its `defers`. The default
/// taxonomy's until the taxonomy is configured (port step 8).
pub const DEFERS: &str = DEFERRED;
/// The status a task gets when none is given (and returns to, cleared of
/// the trigger it was added Deferred with): a command's `initial`. The default taxonomy's until the taxonomy is configured.
pub const INITIAL: &str = TO_DO;

/// The status class of every status that is not terminal.
pub const OPEN: &str = "@open";
/// The status class of every terminal status.
pub const TERMINAL: &str = "@terminal";
/// The status classes a status filter takes beside statuses.
pub const STATUS_CLASSES: [&str; 2] = [OPEN, TERMINAL];

/// Whether `status` is a finished one: Done or Archived. A status outside
/// the default set is not.
pub fn is_terminal(status: &str) -> bool {
    status == DONE || status == ARCHIVED
}

/// Whether a task in `status` is active: shown by a listing by default,
/// being neither terminal nor Deferred.
pub fn is_active(status: &str) -> bool {
    !is_terminal(status) && status != DEFERRED
}

/// One status, as `statuses` describes it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StatusInfo {
    pub name: String,
    /// Its place in the display order, from 0.
    pub order: usize,
    pub terminal: bool,
    /// Whether a task needs a revive trigger to enter it: Deferred.
    pub requires_trigger: bool,
}

impl StatusInfo {
    /// `name`, at `order`.
    pub fn of(name: &str, order: usize) -> StatusInfo {
        StatusInfo {
            name: name.to_string(),
            order,
            terminal: is_terminal(name),
            requires_trigger: name == DEFERRED || name == BLOCKED,
        }
    }
}

/// A task read, and the project it was read in.
#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub project: Project,
    pub task: Task,
}

/// One task, as read.
#[derive(Clone, PartialEq, Debug)]
pub struct Task {
    pub harp_id: String,
    pub text: String,
    pub status: String,
    /// Whether the status is terminal.
    pub checked: bool,
    /// The first 12 hex digits of the SHA-256 of the trimmed text.
    pub text_hash: String,
    pub trigger: String,
    pub origin_session: String,
    /// Normalized: unique, sorted by their canonical spelling (their
    /// `Display`).
    pub tags: Vec<Tag>,
    pub created_at: Timestamp,
    /// When the status last changed (the add counts).
    pub status_set_at: Timestamp,
    /// When the task last entered Deferred, while it is Deferred: none for
    /// a task that is not (the state remembers the instant after a revive;
    /// a task revived is not deferred since then).
    pub deferred_since: Option<Timestamp>,
    /// Its notes, in the order they were added (so by id).
    pub notes: Vec<Note>,
}

/// A note on a task, as read.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Note {
    /// Unique within its task, from 1, never reused.
    pub id: u32,
    pub text: String,
    /// The session that added it; empty for none.
    pub origin_session: String,
    pub created_at: Timestamp,
    /// When it was last edited; none until it is.
    pub edited_at: Option<Timestamp>,
    /// The session that last edited it; empty until it is edited, or when
    /// the edit named none.
    pub edited_session: String,
}

impl Note {
    /// The note `note` holds.
    pub fn of(note: &tasks::Note) -> Note {
        Note {
            id: note.id,
            text: note.text.clone(),
            origin_session: note.origin_session.clone(),
            created_at: note.created_at,
            edited_at: note.edited_at,
            edited_session: note.edited_session.clone(),
        }
    }
}

impl Task {
    /// The task `state` holds, if it holds one: a stream folding to no
    /// task (one with no events, or emptied since) is no task, never a
    /// blank one.
    pub(crate) fn existing(state: &TaskState) -> Option<Task> {
        (!state.harp_id.is_empty()).then(|| Task::of(state))
    }

    /// The task `state` holds.
    pub fn of(state: &TaskState) -> Task {
        Task {
            harp_id: state.harp_id.clone(),
            text: state.text.clone(),
            status: state.status.clone(),
            checked: is_terminal(&state.status),
            text_hash: text_hash(&state.text),
            trigger: state.trigger.clone(),
            origin_session: state.origin_session.clone(),
            tags: state.tags.clone(),
            created_at: state.created_at,
            status_set_at: state.status_set_at,
            deferred_since: deferred_since_of(state),
            notes: state.notes.iter().map(Note::of).collect(),
        }
    }
}

/// When the task `state` was deferred, while it is Deferred: a held trigger
/// stamps the instant for Blocked too, which is no deferral.
pub(crate) fn deferred_since_of(state: &TaskState) -> Option<Timestamp> {
    state
        .deferred_since
        .filter(|_| !state.trigger.is_empty() && state.status == DEFERS)
}

/// The first 12 hex digits of the SHA-256 of `text`, trimmed: a task's text
/// identity.
pub fn text_hash(text: &str) -> String {
    Sha256::digest(text.trim().as_bytes())
        .iter()
        .take(6)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Which of a task's tags a person is shown: tagma's display hiding
/// (SPEC §7), from the store's `tagma.hide` tags, with `tagma:*` hidden
/// unless one says otherwise. Storage, matching and JSON are never
/// touched: only what a person reads.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Shown(tagma_core::HideConfig);

impl Shown {
    /// What the hide tags among `tags` (the store's rules) show, as tagma
    /// reads them.
    pub fn of(tags: &[Tag]) -> Shown {
        let tags: Vec<tagma_core::Tag> = tags.iter().map(Tag::to_core).collect();
        Shown(tagma_core::HideConfig::from_tags(&tags))
    }

    /// Whether `tag` is shown.
    pub fn shows(&self, tag: &Tag) -> bool {
        !tagma_core::tag_hidden(&tag.to_core(), &self.0)
    }

    /// Those of `tags` shown, in their order.
    pub fn shown<'a>(&self, tags: &'a [Tag]) -> Vec<&'a Tag> {
        tags.iter().filter(|t| self.shows(t)).collect()
    }
}

/// What no hide fact shows: everything but `tagma:*`.
impl Default for Shown {
    fn default() -> Self {
        Shown::of(&[])
    }
}

#[cfg(test)]
#[path = "view.test.rs"]
mod tests;
