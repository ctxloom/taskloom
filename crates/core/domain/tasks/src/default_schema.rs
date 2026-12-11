//! The schema aggregate's implementation of the generated interface
//! ([`crate::domain::Schema`]): thin handlers over [`declared`] and
//! [`apply_schema`]. The generated adapter (`crate::adapters::Schema`,
//! [`crate::schema::SchemaAggregate`]) carries the markup and calls it.

use crate::domain::{Context, Declare, DeclareEmits, DeclareRefuses, Failed, PageContext};
use crate::refusal::refuse;
use crate::schema::{apply_schema, declared, SchemaRejection, SchemaState};
use crate::SchemaRetagged;

/// The schema aggregate's implementation: the store's rules, folded from
/// its stream. No snapshot: a declare is a person's, so the stream stays
/// short.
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
}
