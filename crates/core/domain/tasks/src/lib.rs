//! The tasks domain. One task is one aggregate: its stream's root is derived
//! from its harp id, so a harp id is unique because a stream is, and a
//! removed task's stream keeps its harp reserved; a prune removes a task
//! and then purges its stream, which frees the harp.
//!
//! The domain types, their wire conversions, their `DomainMessage` impls
//! and the [`TaskCommand`] and [`TaskEvent`] payloads (the generated
//! `TaskStateCommand` and `TaskStateEvent`) are generated from
//! `proto/ctxloom/tasks/v1/tasks.proto` (angzarr-build's markup layer);
//! [`TaskState`] and the rules are this crate's, and [`TaskAggregate`] is
//! the aggregate angzarr-embedded runs, on those payloads.

#[allow(dead_code)]
mod generated {
    include!(concat!(env!("OUT_DIR"), "/ctxloom.tasks.v1.domain.rs"));
}
/// tagma's package, whose `Tag` the tasks messages hold: its domain layer is
/// included beside the tasks', where the generated code reaches it (the
/// build script's domain paths).
#[allow(dead_code, unused_imports)]
mod tagma_layer {
    include!(concat!(env!("OUT_DIR"), "/tagma.v1.domain.rs"));
}
mod aggregate;
mod refusal;
mod rejection;
pub mod schema;
mod state;

use std::collections::BTreeMap;
use std::fmt;

use angzarr_embedded::Timestamp;

/// The task aggregate's commands, one variant per command type.
pub type TaskCommand = TaskStateCommand;
/// The task aggregate's events, one variant per event type.
pub type TaskEvent = TaskStateEvent;

pub use aggregate::TaskAggregate;
pub use generated::*;
pub use refusal::NotOurs;
#[cfg(any(test, feature = "test-support"))]
pub use rejection::diagnostic_samples;
pub use rejection::{TaskRejection, EN_US};
pub use state::{TaskState, TASK_DOMAIN};
pub use tagma_layer::Tag;

/// The default taxonomy's initial status: the one a task gets when none is
/// given. Decide never reads it: a command carries its own (`initial`).
pub const TO_DO: &str = "To Do";
/// The default taxonomy's deferring status, whose tasks wait on a revive
/// trigger. Decide never reads it: a command carries its own (`defers`).
pub const DEFERRED: &str = "Deferred";
/// The prefix reserved for status classes (`@open`); no status starts with it.
pub const STATUS_CLASS_SIGIL: char = '@';

/// Fold `event`, recorded at `recorded_at` (its page's
/// `EventMeta.recorded_at`), into `state`: what the aggregate's appliers
/// do, one place. An add's or a status change's instant is `recorded_at`,
/// or the `at` an event written before the owner's ruling (2026-11-01)
/// carries, read in preference; new events carry none. So is the task's
/// `deferred_since` (rulings R4 and 25, 2026-11-01): an add or a status
/// change that leaves the task deferred (holding a trigger, which a task
/// does exactly while Deferred) defers it at its instant; any other
/// change keeps the one the task holds, and any other add leaves it never
/// deferred. An old event's own is read in preference.
/// Pure: the same state, event and instant always give the same result.
pub(crate) fn apply(state: &mut TaskState, event: &TaskEvent, recorded_at: Timestamp) {
    match event {
        TaskEvent::TaskAdded(added) => {
            let at = added.at.unwrap_or(recorded_at);
            state.harp_id = added.harp_id.clone();
            state.text = added.text.clone();
            state.status = added.status.clone();
            state.trigger = added.trigger.clone();
            state.tags = added.tags.clone();
            state.origin_session = added.origin_session.clone();
            state.created_at = at;
            state.status_set_at = at;
            state.deferred_since = deferred_since(added.deferred_since, &added.trigger, at, None);
            state.prior_status = added.prior_status.clone();
        }
        TaskEvent::StatusChanged(changed) => {
            state.status = changed.status.clone();
            state.trigger = changed.trigger.clone();
            let at = changed.at.unwrap_or(recorded_at);
            state.status_set_at = at;
            state.deferred_since = deferred_since(
                changed.deferred_since,
                &changed.trigger,
                at,
                state.deferred_since,
            );
            state.prior_status = changed.prior_status.clone();
        }
        TaskEvent::TextEdited(edited) => state.text = edited.text.clone(),
        TaskEvent::Retagged(retagged) => state.tags = retagged.tags.clone(),
        TaskEvent::TaskRemoved(_) => state.removed = true,
        TaskEvent::NoteAdded(added) => {
            state.notes.push(Note {
                id: added.id,
                text: added.text.clone(),
                origin_session: added.origin_session.clone(),
                created_at: recorded_at,
                edited_at: None,
                edited_session: String::new(),
            });
            state.last_note_id = added.id;
        }
        TaskEvent::NoteEdited(edited) => {
            if let Some(note) = state.notes.iter_mut().find(|note| note.id == edited.id) {
                note.text = edited.text.clone();
                note.edited_at = Some(recorded_at);
                note.edited_session = edited.session.clone();
            }
        }
        TaskEvent::NoteRemoved(removed) => state.notes.retain(|note| note.id != removed.id),
    }
}

/// The task's `deferred_since` after an event at `at` that leaves it
/// holding `trigger`: the one an event written before the rulings carries
/// (`written`), else `at` when the trigger defers the task, else the one it
/// `held` (an add holds none).
fn deferred_since(
    written: Option<Timestamp>,
    trigger: &str,
    at: Timestamp,
    held: Option<Timestamp>,
) -> Option<Timestamp> {
    match (written, trigger.is_empty()) {
        (Some(old), _) => Some(old),
        (None, false) => Some(at),
        (None, true) => held,
    }
}

/// What an add to the task `held` records: refused when the stream is
/// `taken` (its harp id is). It copies no instant: its own, and the task's
/// `deferred_since` when it is added deferred, are its `recorded_at`
/// ([`apply`]). That the add's harp id is the one
/// its stream derives from is the aggregate's `rooted_by`.
fn task_added(held: &TaskState, taken: bool, add: &AddTask) -> Result<TaskAdded, TaskRejection> {
    if taken {
        return Err(TaskRejection::TaskExists {
            harp_id: held.harp_id.clone(),
        });
    }
    let harp_id = add.harp_id.trim();
    if harp_id.is_empty() {
        return Err(TaskRejection::HarpIdRequired);
    }
    let Added {
        text,
        status,
        trigger,
        origin_session,
        prior_status,
    } = added(add)?;
    Ok(TaskAdded {
        harp_id: harp_id.to_string(),
        text,
        status,
        trigger,
        tags: normalized(&add.tags).into_values().collect(),
        origin_session,
        at: None,
        deferred_since: None,
        prior_status,
    })
}

/// What a status change to the task `held` records: `None` when it
/// changes nothing. It copies no instant: its own, and the task's
/// `deferred_since` when it defers the task, are its `recorded_at`
/// ([`apply`]).
fn status_changed(
    held: &TaskState,
    set: &SetStatus,
) -> Result<Option<StatusChanged>, TaskRejection> {
    let held = live(held)?;
    let Some(after) = moved(held, &changed(set)?)? else {
        return Ok(None);
    };
    Ok(Some(StatusChanged {
        status: after.status,
        trigger: after.trigger,
        at: None,
        deferred_since: None,
        prior_status: after.prior_status,
    }))
}

/// What an edit of the task `held` records.
fn text_edited(held: &TaskState, edit: &EditText) -> Result<TextEdited, TaskRejection> {
    live(held)?;
    Ok(TextEdited {
        text: required_text(&edit.text)?,
    })
}

/// What a retag of the task `held` records: `None` when its tags do not
/// change.
fn retagged(held: &TaskState, retag: &Retag) -> Result<Option<Retagged>, TaskRejection> {
    let held = normalized(&live(held)?.tags);
    retagging(retag)?;
    let mut after = held.clone();
    after.extend(normalized(&retag.add));
    for spelled in normalized(&retag.remove).keys() {
        after.remove(spelled);
    }
    Ok((after != held).then(|| Retagged {
        tags: after.into_values().collect(),
    }))
}

/// What a removal of the task `held` records.
fn task_removed(held: &TaskState, remove: &RemoveTask) -> Result<TaskRemoved, TaskRejection> {
    live(held)?;
    Ok(TaskRemoved {
        reason: remove.reason,
    })
}

/// What adding a note to the task `held` records: the note's text and
/// origin session trimmed, and the id after the last one the task gave
/// (`last_note_id` + 1), so the first note is 1 and no id is given twice.
/// Refused for no task, a removed task, text that is empty once trimmed,
/// or an origin session given blank. Its instant is its `recorded_at`
/// ([`apply`]).
fn note_added(held: &TaskState, add: &AddNote) -> Result<NoteAdded, TaskRejection> {
    let held = live(held)?;
    let NewNote {
        text,
        origin_session,
    } = new_note(add)?;
    Ok(NoteAdded {
        id: held.last_note_id + 1,
        text,
        origin_session,
    })
}

/// What editing a note of the task `held` records: the note's id, its text
/// trimmed and the editing session trimmed (empty when none is given);
/// `None` when the text is the note's own, which changes nothing. Refused
/// for no task, a removed task, a note it does not hold
/// ([`TaskRejection::NoNote`]), text that is empty once trimmed, or a
/// session given blank, whether or not the text changes. Its instant, the
/// note's `edited_at`, is its `recorded_at` ([`apply`]).
fn note_edited(held: &TaskState, edit: &EditNote) -> Result<Option<NoteEdited>, TaskRejection> {
    let note = held_note(live(held)?, edit.id)?;
    let NoteEditing { text, session } = note_editing(edit)?;
    let changed = text != note.text;
    Ok(changed.then_some(NoteEdited {
        id: edit.id,
        text,
        session,
    }))
}

/// What removing a note of the task `held` records. Refused for no task, a
/// removed task, or a note it does not hold ([`TaskRejection::NoNote`]).
fn note_removed(held: &TaskState, remove: &RemoveNote) -> Result<NoteRemoved, TaskRejection> {
    held_note(live(held)?, remove.id)?;
    Ok(NoteRemoved { id: remove.id })
}

/// The note `id` of the task `held`, refused when it holds none.
fn held_note(held: &TaskState, id: u32) -> Result<&Note, TaskRejection> {
    held.notes
        .iter()
        .find(|note| note.id == id)
        .ok_or(TaskRejection::NoNote { id })
}

/// What a note's add records of its own fields.
struct NewNote {
    text: String,
    origin_session: String,
}

/// An add's text and origin session trimmed. Refused without text, or with
/// an origin session given blank.
fn new_note(add: &AddNote) -> Result<NewNote, TaskRejection> {
    let text = required_text(&add.text)?;
    let origin_session = present(add.origin_session.as_deref(), "origin_session")?;
    Ok(NewNote {
        text,
        origin_session: origin_session.unwrap_or_default(),
    })
}

/// What a note's edit records of its own fields.
struct NoteEditing {
    text: String,
    session: String,
}

/// An edit's text and session trimmed. Refused without text, or with a
/// session given blank.
fn note_editing(edit: &EditNote) -> Result<NoteEditing, TaskRejection> {
    let text = required_text(&edit.text)?;
    let session = present(edit.session.as_deref(), "session")?;
    Ok(NoteEditing {
        text,
        session: session.unwrap_or_default(),
    })
}

/// Whether `command` keeps the rules decide holds it to by what it carries
/// alone, whatever its stream holds: an add's text, status, trigger, origin
/// session and statuses (not its harp id, which is its stream's address),
/// a status change's status, trigger and statuses, an edit's text, a
/// retag's having a tag, and a note's text and session. Decide holds every
/// command to these same rules, through the same functions; a caller runs
/// them first so that a command they refuse is refused before anything is
/// bound, created or written for it.
pub fn check(command: &TaskCommand) -> Result<(), TaskRejection> {
    match command {
        TaskCommand::AddTask(add) => added(add).map(drop),
        TaskCommand::SetStatus(set) => changed(set).map(drop),
        TaskCommand::EditText(edit) => required_text(&edit.text).map(drop),
        TaskCommand::Retag(retag) => retagging(retag),
        TaskCommand::RemoveTask(_) => Ok(()),
        TaskCommand::AddNote(add) => new_note(add).map(drop),
        TaskCommand::EditNote(edit) => note_editing(edit).map(drop),
        TaskCommand::RemoveNote(_) => Ok(()),
    }
}

/// What an add records of its own fields.
struct Added {
    text: String,
    status: String,
    trigger: String,
    origin_session: String,
    prior_status: String,
}

/// An add's text trimmed; its status (`initial` when it gives none, and
/// `defers` when it gives only a trigger); its trigger and origin session
/// trimmed; and, added `defers`, `initial` to return to. Refused without
/// text, with a field given blank, without its statuses, with a reserved
/// status, `defers` with no trigger, or a trigger with another status.
fn added(add: &AddTask) -> Result<Added, TaskRejection> {
    let text = required_text(&add.text)?;
    let statuses = statuses(&add.defers, &add.blocks, &add.initial)?;
    let status = valid_status(add.status.as_deref())?;
    let trigger = present(add.trigger.as_deref(), "trigger")?;
    let origin_session = present(add.origin_session.as_deref(), "origin_session")?;
    let status = match (status, &trigger) {
        (None, Some(_)) => statuses.defers.to_string(),
        (None, None) => statuses.initial.to_string(),
        (Some(status), _) => status,
    };
    let parked = statuses.parks(&status);
    if trigger.is_some() && !parked {
        return Err(statuses.trigger_with(status));
    }
    if parked && trigger.is_none() {
        return Err(statuses.required(&status));
    }
    Ok(Added {
        text,
        status,
        trigger: trigger.unwrap_or_default(),
        origin_session: origin_session.unwrap_or_default(),
        prior_status: match parked {
            true => statuses.initial.to_string(),
            false => String::new(),
        },
    })
}

/// The statuses a command carries, which rule what it does: `defers`, the
/// status a trigger defers a task to, which needs a trigger; `blocks`, the
/// status entered with a blocker, which needs one too; and `initial`, a
/// task's status when none is given.
struct Statuses<'a> {
    defers: &'a str,
    blocks: &'a str,
    initial: &'a str,
}

impl Statuses<'_> {
    /// Whether `status` is one a task holds a trigger exactly while in:
    /// `defers` or `blocks`.
    fn parks(&self, status: &str) -> bool {
        status == self.defers || status == self.blocks
    }

    /// The refusal of entering `status`, a parking one, with no trigger.
    fn required(&self, status: &str) -> TaskRejection {
        match status == self.blocks {
            true => TaskRejection::BlockerRequired,
            false => TaskRejection::TriggerRequired,
        }
    }

    /// The refusal of a trigger given with `status`, which is not `defers`.
    fn trigger_with(&self, status: String) -> TaskRejection {
        TaskRejection::TriggerWithStatus {
            status,
            defers: self.defers.to_string(),
        }
    }
}

/// A command's `defers` and `initial`, trimmed: refused when either is
/// empty, since decide names no status to fall back on.
fn statuses<'a>(
    defers: &'a str,
    blocks: &'a str,
    initial: &'a str,
) -> Result<Statuses<'a>, TaskRejection> {
    let resolved = |status: &'a str, field: &str| match status.trim() {
        "" => Err(TaskRejection::Unresolved {
            field: field.to_string(),
        }),
        status => Ok(status),
    };
    Ok(Statuses {
        defers: resolved(defers, "defers")?,
        blocks: resolved(blocks, "blocks")?,
        initial: resolved(initial, "initial")?,
    })
}

/// What a status change asks for of the trigger.
enum Trigger {
    /// Left out: the one held is kept while the task stays deferred.
    Kept,
    /// Given empty: the one held is cleared.
    Cleared,
    /// Given: the task is deferred on it.
    Set(String),
}

/// What a status change asks for: its status (if it gives one), its
/// trigger, and its statuses.
struct Change<'a> {
    status: Option<String>,
    trigger: Trigger,
    statuses: Statuses<'a>,
}

/// What `set` asks for, checked by what it carries alone. Refused with a
/// field given blank, without its statuses, giving neither a status nor a
/// trigger, with a reserved status, a trigger with a status other than
/// `defers`, or a clearing with `defers`.
fn changed(set: &SetStatus) -> Result<Change<'_>, TaskRejection> {
    let statuses = statuses(&set.defers, &set.blocks, &set.initial)?;
    let status = valid_status(set.status.as_deref())?;
    let trigger = match set.trigger.as_deref() {
        None => Trigger::Kept,
        Some("") => Trigger::Cleared,
        Some(given) => Trigger::Set(present(Some(given), "trigger")?.unwrap_or_default()),
    };
    match (&status, &trigger) {
        (None, Trigger::Kept) => return Err(TaskRejection::StatusRequired),
        (Some(status), Trigger::Set(_)) if !statuses.parks(status) => {
            return Err(statuses.trigger_with(status.clone()))
        }
        (Some(status), Trigger::Cleared) if statuses.parks(status) => {
            return Err(statuses.required(status))
        }
        _ => {}
    }
    Ok(Change {
        status,
        trigger,
        statuses,
    })
}

/// What a status change leaves the task holding.
struct Moved {
    status: String,
    trigger: String,
    prior_status: String,
}

/// What `change` makes of the task `held`: `None` when it changes nothing
/// (a trigger cleared that the task does not hold). Refused when it defers
/// the task with no trigger, given or held.
fn moved(held: &TaskState, change: &Change<'_>) -> Result<Option<Moved>, TaskRejection> {
    let statuses = &change.statuses;
    let was_parked = statuses.parks(&held.status);
    // The status a task parked now returns to: the one it was parked
    // from, kept while it stays parked (in either parking status).
    let to_return_to = || match was_parked {
        true => held.prior_status.clone(),
        false => held.status.clone(),
    };
    let parking = |status: &str, trigger: String| Moved {
        status: status.to_string(),
        trigger,
        prior_status: to_return_to(),
    };
    let after = match (&change.status, &change.trigger) {
        // A trigger alone on a parked task replaces the one held and keeps
        // the status; on any other task it defers it.
        (None, Trigger::Set(trigger)) if was_parked => parking(&held.status, trigger.clone()),
        (None, Trigger::Set(trigger)) => parking(statuses.defers, trigger.clone()),
        (Some(status), Trigger::Set(trigger)) => parking(status, trigger.clone()),
        (None, Trigger::Cleared) if held.trigger.is_empty() => return Ok(None),
        // A task holds a trigger only while parked, so clearing one it
        // holds returns it to the status it was parked from.
        (status, Trigger::Cleared) => Moved {
            status: status.clone().unwrap_or_else(|| held.prior_status.clone()),
            trigger: String::new(),
            prior_status: String::new(),
        },
        // The trigger held belongs to the status that was entered with it:
        // it is kept for the same status, never carried to the other.
        (Some(status), Trigger::Kept) if statuses.parks(status) => {
            match held.status == *status && !held.trigger.is_empty() {
                true => parking(status, held.trigger.clone()),
                false => return Err(statuses.required(status)),
            }
        }
        (Some(status), Trigger::Kept) => Moved {
            status: status.clone(),
            trigger: String::new(),
            prior_status: String::new(),
        },
        (None, Trigger::Kept) => unreachable!("a change giving nothing is refused (changed)"),
    };
    Ok(Some(after))
}

/// `value` trimmed, `None` when it is left out, refused when it is given
/// blank: a value given is never read as one left out. `field` names it.
fn present(value: Option<&str>, field: &str) -> Result<Option<String>, TaskRejection> {
    match value.map(str::trim) {
        None => Ok(None),
        Some("") => Err(TaskRejection::Blank {
            field: field.to_string(),
        }),
        Some(trimmed) => Ok(Some(trimmed.to_string())),
    }
}

/// Refused when a retag adds and removes nothing.
fn retagging(retag: &Retag) -> Result<(), TaskRejection> {
    match retag.add.is_empty() && retag.remove.is_empty() {
        true => Err(TaskRejection::TagRequired),
        false => Ok(()),
    }
}

/// The task, if the stream holds one that is not removed.
fn live(state: &TaskState) -> Result<&TaskState, TaskRejection> {
    if state.harp_id.is_empty() {
        return Err(TaskRejection::NoTask);
    }
    if state.removed {
        return Err(TaskRejection::Removed {
            harp_id: state.harp_id.clone(),
        });
    }
    Ok(state)
}

fn required_text(text: &str) -> Result<String, TaskRejection> {
    match text.trim() {
        "" => Err(TaskRejection::TextRequired),
        trimmed => Ok(trimmed.to_string()),
    }
}

/// The trimmed status, `None` when it is left out, refused when it is given
/// blank or claims the status-class sigil.
fn valid_status(status: Option<&str>) -> Result<Option<String>, TaskRejection> {
    match present(status, "status")? {
        Some(s) if s.starts_with(STATUS_CLASS_SIGIL) => {
            Err(TaskRejection::StatusReserved { status: s })
        }
        status => Ok(status),
    }
}

/// Tags deduplicated, by their canonical spelling (a tag's spelling is
/// unique to it), in the order of that spelling.
fn normalized(tags: &[Tag]) -> BTreeMap<String, Tag> {
    tags.iter().map(|t| (t.to_string(), t.clone())).collect()
}

/// A tag is tagma's: the generated domain type carries the same three
/// components as [`tagma_core::Tag`], and converts to it and back whole.
impl From<tagma_core::Tag> for Tag {
    fn from(tag: tagma_core::Tag) -> Self {
        Tag {
            namespace: tag.namespace,
            key: tag.key,
            value: tag.value,
        }
    }
}

impl From<Tag> for tagma_core::Tag {
    fn from(tag: Tag) -> Self {
        tagma_core::Tag {
            namespace: tag.namespace,
            key: tag.key,
            value: tag.value,
        }
    }
}

impl Tag {
    /// `tag`'s components as a [`tagma_core::Tag`].
    pub fn to_core(&self) -> tagma_core::Tag {
        self.clone().into()
    }

    /// The `namespace:key` (or bare `key`) the tag's facts are declared
    /// against, and a formula's placeholder names.
    pub fn target(&self) -> String {
        match &self.namespace {
            Some(namespace) => format!("{namespace}:{}", self.key),
            None => self.key.clone(),
        }
    }
}

/// The canonical spelling (tagma's `Display`): each component bare where it
/// can be, quoted where it must.
impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.to_core().fmt(f)
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
