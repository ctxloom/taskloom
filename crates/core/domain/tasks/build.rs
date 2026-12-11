//! The tasks domain, generated into `OUT_DIR` from the protos by
//! angzarr-build: the markup domain layer (domain types, wire conversions,
//! each aggregate's interface trait), the adapters (each aggregate's kernel
//! traits, delegating to its interface), the descriptors and `register`.
//! Generated code is never committed. And the crate's catalogs, written to
//! OUT_DIR under its package name.

const PROTOS: &[&str] = &[
    "ctxloom/tasks/v1/tasks.proto",
    "ctxloom/tasks/v1/schema.proto",
];

/// Each package's domain layer, as `lib.rs` includes it.
const DOMAIN: &[(&str, &str)] = &[
    ("ctxloom.tasks.v1", "crate::domain"),
    ("tagma.v1", "crate::tagma_layer"),
];

fn main() -> Result<(), angzarr_build::BuildError> {
    coded_diagnostic::build::catalogs();
    let includes =
        angzarr_build::Includes::embedded(&["../../../../proto", tagma_proto::PROTO_INCLUDE]);
    angzarr_build::markup_domain_with(
        PROTOS,
        &includes,
        &[
            ("ctxloom.tasks.v1", "::tasks_proto::v1"),
            ("tagma.v1", "::tasks_proto::tagma::v1"),
        ],
        DOMAIN,
    )?;
    angzarr_build::adapters_with(PROTOS, &includes, &[], DOMAIN)?;
    angzarr_build::descriptors(PROTOS, &includes, &[])?;
    angzarr_build::register_with(PROTOS, &includes, &[], DOMAIN)
}
