//! Why a store command did not complete.

use std::fmt;

use angzarr_store_transfer::ExportError;
use cli_support::{Exit, ExitClass};
use coded_diagnostic::{code, Arg, Diagnostic};
use project_application::ProjectError;
use tasks_application::AppError;

#[derive(Clone, PartialEq, Debug)]
pub enum CliError {
    /// The export failed: the project use case's diagnostic.
    Project(ProjectError),
    /// The tasks' digest failed: its use case's diagnostic.
    Tasks(AppError),
    /// A digest line could not be written: the transfer's diagnostic.
    Digest(ExportError),
    /// The answer could not be written out.
    Output { detail: String },
}

/// The use case's own exit for what it answered; a failure (32) where a
/// digest line or the answer could not be written.
impl ExitClass for CliError {
    fn exit(&self) -> Exit {
        match self {
            CliError::Project(error) => error.exit(),
            CliError::Tasks(error) => error.exit(),
            CliError::Digest(_) | CliError::Output { .. } => Exit::FAILED,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        coded_diagnostic::display(self, f)
    }
}

impl Diagnostic for CliError {
    fn code(&self) -> &str {
        match self {
            CliError::Project(error) => error.code(),
            CliError::Tasks(error) => error.code(),
            CliError::Digest(error) => error.code(),
            CliError::Output { .. } => code!("output"),
        }
    }

    fn args(&self) -> Vec<(&str, Arg)> {
        match self {
            CliError::Project(error) => error.args(),
            CliError::Tasks(error) => error.args(),
            CliError::Digest(error) => error.args(),
            CliError::Output { detail } => vec![("ext_err_txt", detail.as_str().into())],
        }
    }
}

/// This crate's en-US messages, its name first: what an edge's catalog
/// embeds to render its diagnostics.
pub const EN_US: (&str, &str) = (
    env!("CARGO_PKG_NAME"),
    include_str!(concat!(env!("OUT_DIR"), "/en-US.ftl")),
);

/// One value of every diagnostic this crate defines (not the wrappers),
/// for the catalog test.
#[cfg(any(test, feature = "test-support"))]
pub fn diagnostic_samples() -> Vec<Box<dyn Diagnostic>> {
    vec![Box::new(CliError::Output {
        detail: "broken pipe".to_string(),
    })]
}

#[cfg(test)]
#[path = "error.test.rs"]
mod tests;
