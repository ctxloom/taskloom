//! The task aggregate's implementation of the generated interface
//! ([`crate::domain::Task`]): thin handlers over the rules in `lib.rs`. The
//! generated adapter (`crate::adapters::Task`, [`crate::TaskAggregate`])
//! carries the markup and calls it.
//!
//! One task is one aggregate: its stream's root is derived from its harp
//! id (`AddTask.harp_id` is the command's `(root)` field).
//!
//! - the implementation holds the folded [`TaskState`], read by
//!   [`DefaultTask::state`];
//! - each handler reads `ctx.command`, the router's whole `CommandContext`
//!   (whether the stream has history), and never a clock;
//! - a status change, a retag and a note's edit that changes nothing
//!   records nothing (its emits enum's `none()`);
//! - every refusal is a typed refusal message of the protos, listed in the
//!   command's `refuses`; the rules raise a [`crate::TaskRejection`], a key
//!   (`code!(...)`, under the crate's name) and its args, never English,
//!   which the application reads back from the refusal's type. A stream
//!   with history refuses an add ([`crate::TaskRejection::TaskExists`]), by
//!   the router's `had_prior_events`;
//! - one `apply_` per event, assigning what the event carries, an add's and
//!   a status change's instant, and when it deferred the task, its page's
//!   `recorded_at` (or an old event's `at` and `deferred_since`): at decide
//!   time the kernel hands the decision's own events the metadata it stamps
//!   them with, so the task decided is the task replayed;
//! - the snapshot is the whole folded task: its anchor holds every field, so
//!   a restored task is the task a replay folds, and a store's fold digest
//!   carries it.

use crate::domain::{
    AddNote, AddNoteEmits, AddNoteRefuses, AddTask, AddTaskEmits, AddTaskRefuses, Context,
    EditNote, EditNoteEmits, EditNoteRefuses, EditText, EditTextEmits, EditTextRefuses, Failed,
    PageContext, RemoveNote, RemoveNoteEmits, RemoveNoteRefuses, RemoveTask, RemoveTaskEmits,
    RemoveTaskRefuses, Report, Retag, RetagEmits, RetagRefuses, SetStatus, SetStatusEmits,
    SetStatusRefuses,
};
use crate::refusal::refuse;
use crate::{
    note_added, note_edited, note_removed, retagged, status_changed, task_added, task_removed,
    text_edited, NoteAdded, NoteEdited, NoteRemoved, Retagged, StatusChanged, TaskAdded, TaskEvent,
    TaskRejection, TaskRemoved, TaskState, TextEdited,
};

/// The task aggregate's implementation: one task, folded from its stream.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DefaultTask {
    task: TaskState,
}

impl DefaultTask {
    /// The folded task.
    pub fn state(&self) -> &TaskState {
        &self.task
    }
}

/// `event`, folded into the task at its page's `recorded_at`
/// ([`crate::apply`]). Every page the kernel hands an applier is stamped,
/// the decision's own events' included; one with no metadata is folded at
/// the epoch.
fn fold(state: &mut DefaultTask, event: impl Into<TaskEvent>, page: &PageContext<'_>) {
    let recorded_at = page.meta.and_then(|meta| meta.recorded_at);
    crate::apply(
        &mut state.task,
        &event.into(),
        recorded_at.unwrap_or_default(),
    );
}

impl crate::domain::Task for DefaultTask {
    /// Create the task, in the stream its harp id derives: refused on a
    /// stream with history (the harp id is taken), recorded at the
    /// command's instant.
    fn add_task(
        &self,
        cmd: &AddTask,
        ctx: &Context,
    ) -> Result<AddTaskEmits<Self>, Failed<AddTaskRefuses>> {
        let taken = ctx.command.had_prior_events;
        task_added(&self.task, taken, cmd).map(Into::into).map_err(|rejection| {
            refuse!(
                TaskRejection,
                rejection,
                AddTaskRefuses,
                [TaskExists{harp_id} => TaskExists, HarpIdRequired => HarpIdRequired, TextRequired => TextRequired, Unresolved{field} => Unresolved, Blank{field} => Blank, StatusReserved{status} => StatusReserved, TriggerWithStatus{status, defers} => TriggerWithStatus, TriggerRequired => TriggerRequired, BlockerRequired => BlockerRequired]
            )
        })
    }

    /// Change the status, the trigger, or both; nothing when it changes
    /// nothing.
    fn set_status(
        &self,
        cmd: &SetStatus,
        _ctx: &Context,
    ) -> Result<SetStatusEmits<Self>, Failed<SetStatusRefuses>> {
        status_changed(&self.task, cmd)
            .map(|changed| changed.map_or_else(SetStatusEmits::none, Into::into))
            .map_err(|rejection| {
                refuse!(
                    TaskRejection,
                    rejection,
                    SetStatusRefuses,
                    [NoTask => NoTask, Removed{harp_id} => Removed, Unresolved{field} => Unresolved, Blank{field} => Blank, StatusReserved{status} => StatusReserved, StatusRequired => StatusRequired, TriggerWithStatus{status, defers} => TriggerWithStatus, TriggerRequired => TriggerRequired, BlockerRequired => BlockerRequired]
                )
            })
    }

    /// Replace the text whole.
    fn edit_text(
        &self,
        cmd: &EditText,
        _ctx: &Context,
    ) -> Result<EditTextEmits<Self>, Failed<EditTextRefuses>> {
        text_edited(&self.task, cmd)
            .map(Into::into)
            .map_err(|rejection| {
                refuse!(
                    TaskRejection,
                    rejection,
                    EditTextRefuses,
                    [NoTask => NoTask, Removed{harp_id} => Removed, TextRequired => TextRequired]
                )
            })
    }

    /// Add and remove tags; nothing when the tags held do not change.
    fn retag(&self, cmd: &Retag, _ctx: &Context) -> Result<RetagEmits<Self>, Failed<RetagRefuses>> {
        retagged(&self.task, cmd)
            .map(|changed| changed.map_or_else(RetagEmits::none, Into::into))
            .map_err(|rejection| {
                refuse!(
                    TaskRejection,
                    rejection,
                    RetagRefuses,
                    [NoTask => NoTask, Removed{harp_id} => Removed, TagRequired => TagRequired]
                )
            })
    }

    /// Remove the task, keeping its stream and its harp id.
    fn remove_task(
        &self,
        cmd: &RemoveTask,
        _ctx: &Context,
    ) -> Result<RemoveTaskEmits<Self>, Failed<RemoveTaskRefuses>> {
        task_removed(&self.task, cmd)
            .map(Into::into)
            .map_err(|rejection| {
                refuse!(
                    TaskRejection,
                    rejection,
                    RemoveTaskRefuses,
                    [NoTask => NoTask, Removed{harp_id} => Removed]
                )
            })
    }

    /// Add a note, given the task's next id.
    fn add_note(
        &self,
        cmd: &AddNote,
        _ctx: &Context,
    ) -> Result<AddNoteEmits<Self>, Failed<AddNoteRefuses>> {
        note_added(&self.task, cmd).map(Into::into).map_err(|rejection| {
            refuse!(
                TaskRejection,
                rejection,
                AddNoteRefuses,
                [NoTask => NoTask, Removed{harp_id} => Removed, TextRequired => TextRequired, Blank{field} => Blank]
            )
        })
    }

    /// Replace a note's text whole, recording who edited it; nothing when
    /// the text is the note's own.
    fn edit_note(
        &self,
        cmd: &EditNote,
        _ctx: &Context,
    ) -> Result<EditNoteEmits<Self>, Failed<EditNoteRefuses>> {
        note_edited(&self.task, cmd)
            .map(|changed| changed.map_or_else(EditNoteEmits::none, Into::into))
            .map_err(|rejection| {
                refuse!(
                    TaskRejection,
                    rejection,
                    EditNoteRefuses,
                    [NoTask => NoTask, Removed{harp_id} => Removed, NoNote{id} => NoNote, TextRequired => TextRequired, Blank{field} => Blank]
                )
            })
    }

    /// Remove a note; its id is not given again.
    fn remove_note(
        &self,
        cmd: &RemoveNote,
        _ctx: &Context,
    ) -> Result<RemoveNoteEmits<Self>, Failed<RemoveNoteRefuses>> {
        note_removed(&self.task, cmd)
            .map(Into::into)
            .map_err(|rejection| {
                refuse!(
                    TaskRejection,
                    rejection,
                    RemoveNoteRefuses,
                    [NoTask => NoTask, Removed{harp_id} => Removed, NoNote{id} => NoNote]
                )
            })
    }

    fn apply_task_added(state: &mut Self, event: &TaskAdded, page: &PageContext<'_>) {
        fold(state, event.clone(), page);
    }

    fn apply_status_changed(state: &mut Self, event: &StatusChanged, page: &PageContext<'_>) {
        fold(state, event.clone(), page);
    }

    fn apply_text_edited(state: &mut Self, event: &TextEdited, page: &PageContext<'_>) {
        fold(state, event.clone(), page);
    }

    fn apply_retagged(state: &mut Self, event: &Retagged, page: &PageContext<'_>) {
        fold(state, event.clone(), page);
    }

    fn apply_task_removed(state: &mut Self, event: &TaskRemoved, page: &PageContext<'_>) {
        fold(state, event.clone(), page);
    }

    fn apply_note_added(state: &mut Self, event: &NoteAdded, page: &PageContext<'_>) {
        fold(state, event.clone(), page);
    }

    fn apply_note_edited(state: &mut Self, event: &NoteEdited, page: &PageContext<'_>) {
        fold(state, event.clone(), page);
    }

    fn apply_note_removed(state: &mut Self, event: &NoteRemoved, page: &PageContext<'_>) {
        fold(state, event.clone(), page);
    }

    fn snapshot(&self) -> Option<crate::domain::TaskState> {
        Some(self.task.clone().into())
    }

    fn restore(&mut self, anchor: crate::domain::TaskState) -> Result<(), Report> {
        self.task = anchor.into();
        Ok(())
    }
}

#[cfg(test)]
#[path = "default_task.test.rs"]
mod tests;
