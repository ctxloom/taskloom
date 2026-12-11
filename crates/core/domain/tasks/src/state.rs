//! The task, folded from its events, and its wire form.

use angzarr_embedded::{Timestamp, WireError};

use crate::{Note, Tag};

/// The tasks domain's name: every task stream's `Cover.domain`.
pub const TASK_DOMAIN: &str = "tasks";

/// The task, folded from its events. Derived values (whether the status is
/// terminal, the text hash, a priority) are computed when read, never
/// stored.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskState {
    pub harp_id: String,
    pub text: String,
    pub status: String,
    pub trigger: String,
    pub origin_session: String,
    pub tags: Vec<Tag>,
    pub created_at: Timestamp,
    pub status_set_at: Timestamp,
    pub deferred_since: Option<Timestamp>,
    pub removed: bool,
    pub prior_status: String,
    /// In the order they were added, so by id.
    pub notes: Vec<Note>,
    /// The id the last note added was given; 0 before any was.
    pub last_note_id: u32,
}

impl From<TaskState> for tasks_proto::v1::TaskState {
    fn from(value: TaskState) -> Self {
        tasks_proto::v1::TaskState {
            harp_id: value.harp_id,
            text: value.text,
            status: value.status,
            trigger: value.trigger,
            origin_session: value.origin_session,
            tags: value
                .tags
                .into_iter()
                .map(tasks_proto::v1::Tag::from)
                .collect(),
            created_at: Some(value.created_at),
            status_set_at: Some(value.status_set_at),
            deferred_since: value.deferred_since,
            removed: value.removed,
            prior_status: value.prior_status,
            notes: value
                .notes
                .into_iter()
                .map(tasks_proto::v1::Note::from)
                .collect(),
            last_note_id: value.last_note_id,
        }
    }
}

impl TryFrom<tasks_proto::v1::TaskState> for TaskState {
    type Error = WireError;

    fn try_from(value: tasks_proto::v1::TaskState) -> Result<Self, WireError> {
        let missing = |field| WireError::Missing {
            message: "ctxloom.tasks.v1.TaskState",
            field,
        };
        Ok(TaskState {
            harp_id: value.harp_id,
            text: value.text,
            status: value.status,
            trigger: value.trigger,
            origin_session: value.origin_session,
            tags: value
                .tags
                .into_iter()
                .map(Tag::try_from)
                .collect::<Result<Vec<_>, _>>()?,
            created_at: value.created_at.ok_or_else(|| missing("created_at"))?,
            status_set_at: value
                .status_set_at
                .ok_or_else(|| missing("status_set_at"))?,
            deferred_since: value.deferred_since,
            removed: value.removed,
            prior_status: value.prior_status,
            notes: value
                .notes
                .into_iter()
                .map(Note::try_from)
                .collect::<Result<Vec<_>, _>>()?,
            last_note_id: value.last_note_id,
        })
    }
}

/// The anchor a snapshot holds: every field of the task.
impl From<TaskState> for crate::generated::TaskState {
    fn from(value: TaskState) -> Self {
        crate::generated::TaskState {
            harp_id: value.harp_id,
            text: value.text,
            status: value.status,
            trigger: value.trigger,
            origin_session: value.origin_session,
            tags: value.tags,
            created_at: value.created_at,
            status_set_at: value.status_set_at,
            deferred_since: value.deferred_since,
            removed: value.removed,
            prior_status: value.prior_status,
            notes: value.notes,
            last_note_id: value.last_note_id,
        }
    }
}

impl From<crate::generated::TaskState> for TaskState {
    fn from(value: crate::generated::TaskState) -> Self {
        TaskState {
            harp_id: value.harp_id,
            text: value.text,
            status: value.status,
            trigger: value.trigger,
            origin_session: value.origin_session,
            tags: value.tags,
            created_at: value.created_at,
            status_set_at: value.status_set_at,
            deferred_since: value.deferred_since,
            removed: value.removed,
            prior_status: value.prior_status,
            notes: value.notes,
            last_note_id: value.last_note_id,
        }
    }
}
