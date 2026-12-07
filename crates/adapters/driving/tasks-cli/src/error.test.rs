//! The errors' English, the wrapper's delegation, and the catalog.

use coded_diagnostic::{code, Arg, Diagnostic};
use tasks_application::AppError;

presentation::english_for!(&[crate::EN_US.1]);

use super::{diagnostic_samples, CliError};

fn arg_names(d: &dyn Diagnostic) -> Vec<&str> {
    d.args().into_iter().map(|(name, _)| name).collect()
}

#[test]
fn test_a_use_case_error_is_its_own_diagnostic() {
    let app = AppError::HarpsExhausted { attempts: 100 };
    let error = CliError::App(app.clone());
    assert_eq!(error.code(), app.code());
    assert_eq!(error.to_string(), app.to_string());
    assert_eq!(arg_names(&error), ["attempts"]);
}

#[test]
fn test_an_output_failure_says_what_failed() {
    let error = CliError::Output {
        detail: "broken pipe".to_string(),
    };
    assert_eq!(error.english(), "cannot write the output: broken pipe");
    assert!(matches!(&error.args()[..], [("ext_err_txt", Arg::Str(d))] if d == "broken pipe"));
}

#[test]
fn test_an_incomplete_import_says_what_it_left() {
    let error = CliError::Incomplete {
        stopped: 1,
        lost: 2,
    };
    assert_eq!(
        error.english(),
        "not everything was imported: 1 projects stopped, 2 records not imported"
    );
    assert!(matches!(
        &error.args()[..],
        [("stopped", Arg::Uint(1)), ("lost", Arg::Uint(2))]
    ));
}

#[test]
fn test_every_error_has_a_catalog_message_with_exactly_its_args() {
    use fluent_syntax::ast::{Entry, Expression, InlineExpression, PatternElement};

    let ftl = crate::EN_US.1;
    let resource = fluent_syntax::parser::parse(ftl).expect("the catalog parses");
    let samples = diagnostic_samples();
    let mut catalog: Vec<&str> = resource
        .body
        .iter()
        .filter_map(|e| match e {
            Entry::Message(m) => Some(m.id.name),
            _ => None,
        })
        .collect();
    catalog.sort_unstable();
    let mut sampled: Vec<&str> = samples.iter().map(|s| s.code()).collect();
    sampled.sort_unstable();
    assert_eq!(catalog, sampled, "catalog messages and samples");
    for sample in samples {
        // Display is the key and args, never English (decision 14.37).
        assert_eq!(
            sample.to_string(),
            coded_diagnostic::Report::of(&*sample).to_string(),
            "{}",
            sample.code()
        );
        let message = resource
            .body
            .iter()
            .find_map(|e| match e {
                Entry::Message(m) if m.id.name == sample.code() => Some(m),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no message for {}", sample.code()));
        let mut used: Vec<&str> = message
            .value
            .iter()
            .flat_map(|p| &p.elements)
            .filter_map(|el| match el {
                PatternElement::Placeable {
                    expression: Expression::Inline(InlineExpression::VariableReference { id }),
                }
                | PatternElement::Placeable {
                    expression:
                        Expression::Select {
                            selector: InlineExpression::VariableReference { id },
                            ..
                        },
                } => Some(id.name),
                _ => None,
            })
            .collect();
        used.sort_unstable();
        let mut args = arg_names(&*sample);
        args.sort_unstable();
        assert_eq!(used, args, "{}", sample.code());
    }
}

#[test]
fn test_each_diagnostic_renders_its_catalog_message_and_displays_as_its_key() {
    let catalog = crate::catalog(&[]).expect("the catalog loads");
    for sample in diagnostic_samples() {
        let message = catalog.render(&*sample).expect("a catalog message");
        assert!(!message.is_empty(), "{}", sample.code());
        assert!(
            sample.to_string().starts_with(sample.code()),
            "Display is the key and args, never English: {sample}"
        );
    }
}

#[test]
fn test_a_usage_error_carries_clap_s_words_but_says_the_argument_and_usage() {
    let error = CliError::Usage {
        argument: "--nope".to_string(),
        usage: "taskloom tasks list".to_string(),
        words: "error: no\n".to_string(),
    };
    assert!(
        matches!(&error, CliError::Usage { words, .. } if words == "error: no\n"),
        "{error:?}"
    );
    assert_eq!(
        error.english(),
        "the command line is wrong at \"--nope\", which expects taskloom tasks list"
    );
    assert!(
        matches!(&error.args()[..], [("argument", Arg::Str(a)), ("usage", Arg::Str(u))]
            if a == "--nope" && u == "taskloom tasks list"),
        "{:?}",
        error.args()
    );
}

#[test]
fn test_a_project_notice_names_its_root_and_id() {
    let notice = crate::Notice::Project {
        root: "/w".to_string(),
        id: "a-b-c".to_string(),
        via: crate::notice::Via::WorkingDirectory,
    };
    assert_eq!(
        notice.english(),
        "project /w (a-b-c), resolved from the working directory"
    );
    assert_eq!(arg_names(&notice), ["root", "id", "via"]);
    assert_eq!(crate::Notice::NoProject.code(), code!("no-project"));
}

/// The catalog is exported under the crate's package name, and every code
/// is under that name, with its message using exactly its args.
#[test]
fn test_every_code_is_under_the_crates_name_with_its_message() {
    let (name, text) = crate::EN_US;
    assert_eq!(name, env!("CARGO_PKG_NAME"));
    assert_eq!(
        coded_diagnostic::catalog::check(name, text, &crate::diagnostic_samples()),
        []
    );
}

#[test]
fn test_each_error_ends_the_command_by_its_class() {
    use cli_support::ExitClass;
    use tasks_application::AppError;

    let status = |error: CliError| error.exit().code(false);
    for (error, expected) in [
        (CliError::App(AppError::HarpsExhausted { attempts: 1 }), 32),
        (CliError::App(AppError::NoProject), 48),
        (
            CliError::Output {
                detail: "closed".into(),
            },
            32,
        ),
        (
            CliError::Incomplete {
                stopped: 1,
                lost: 2,
            },
            32,
        ),
        (CliError::LintViolations { count: 2 }, 49),
        (CliError::SchemaFindings { count: 1 }, 49),
        (CliError::LintCheckedNothing, 48),
        (
            CliError::Usage {
                argument: "bad".into(),
                usage: "taskloom".into(),
                words: "bad".into(),
            },
            48,
        ),
        (
            CliError::Format(presentation::UnknownFormat {
                value: "yaml".into(),
            }),
            48,
        ),
        (
            CliError::LoadoutFormat {
                format: "json".into(),
            },
            48,
        ),
        (
            CliError::Removed {
                instead: "tasks add".into(),
            },
            48,
        ),
        (CliError::PlanImportRemoved, 48),
    ] {
        assert_eq!(status(error.clone()), expected, "{error:?}");
    }
}
