//! The schema aggregate's implementation of the generated interface
//! ([`crate::domain::Schema`]): thin handlers over [`declared`] and
//! [`apply_schema`]. The generated adapter (`crate::adapters::Schema`,
//! [`crate::schema::SchemaAggregate`]) carries the markup and calls it.

use crate::domain::{Context, Declare, DeclareEmits, DeclareRefuses, Failed, PageContext, Report};
use crate::refusal::refuse;
use crate::schema::{apply_schema, declared, SchemaRejection, SchemaState};
use crate::SchemaRetagged;

/// The schema aggregate's implementation: the store's rules, folded from
/// its stream, snapshotted whole (its anchor holds every field), so a
/// store's fold digest carries it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DefaultSchema {
    schema: SchemaState,
}

impl DefaultSchema {
    /// The folded rules.
    pub fn state(&self) -> &SchemaState {
        &self.schema
    }
}

impl crate::domain::Schema for DefaultSchema {
    /// Add and remove schema tags; nothing when the rules do not change.
    fn declare(
        &self,
        cmd: &Declare,
        _ctx: &Context,
    ) -> Result<DeclareEmits<Self>, Failed<DeclareRefuses>> {
        declared(&self.schema, cmd)
            .map(|changed| changed.map_or_else(DeclareEmits::none, Into::into))
            .map_err(|rejection| {
                refuse!(
                    SchemaRejection,
                    rejection,
                    DeclareRefuses,
                    [TagRequired => SchemaTagRequired, NotConfig{tag} => SchemaNotConfig]
                )
            })
    }

    fn apply_schema_retagged(state: &mut Self, event: &SchemaRetagged, _page: &PageContext<'_>) {
        apply_schema(&mut state.schema, event);
    }

    fn snapshot(&self) -> Option<crate::domain::SchemaState> {
        Some(self.schema.clone().into())
    }

    fn restore(&mut self, anchor: crate::domain::SchemaState) -> Result<(), Report> {
        self.schema = anchor.into();
        Ok(())
    }
}
