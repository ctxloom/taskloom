//! The tasks domain's prost types, generated into `OUT_DIR` with angzarr's
//! settings. Generated code is never committed. `tasks.proto` imports
//! tagma's `Tag`, found in tagma-proto's include directory.

fn main() -> Result<(), angzarr_build::BuildError> {
    angzarr_build::wire(
        &[
            "ctxloom/tasks/v1/tasks.proto",
            "ctxloom/tasks/v1/schema.proto",
        ],
        &angzarr_build::Includes::embedded(&["../../../../proto", tagma_proto::PROTO_INCLUDE]),
    )
}
