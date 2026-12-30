//! The errors' English and the catalog.

use coded_diagnostic::{code, Arg, Diagnostic};

presentation::english_for!(&[
    crate::EN_US.1,
    file_lock::EN_US.1,
    tidemark_files::EN_US.1,
    tidemark::EN_US.1
]);

use super::{diagnostic_samples, RegistryError};

fn arg_names(d: &dyn Diagnostic) -> Vec<&str> {
    d.args().into_iter().map(|(name, _)| name).collect()
}

#[test]
fn test_each_error_renders_its_english_fallback() {
    let english: Vec<String> = diagnostic_samples().iter().map(|d| d.english()).collect();
    assert_eq!(
        english,
        [
            "no home directory: set HOME",
            "/home/u/.ctxloom/projects/index.yaml: permission denied",
            "the project id ../x from --project is not a valid id: it contains '/'",
            "/home/u/.ctxloom/projects/index.yaml does not migrate: the document is version 3, newer than the 2 this build reads",
            "no free project id after 100 tries",
            "the working directory cannot be read: No such file or directory (os error 2)",
            "index.yaml is not an absolute path: nothing is written relative to the working directory",
            "the project registry's lock /home/u/.ctxloom/projects/index.yaml.lock is still held after 10000ms: another ctxloom or taskloom process holds it; try again once it exits",
            "the project registry's lock /home/u/.ctxloom/projects/index.yaml.lock was replaced 16 times while being taken: try again",
            "the project registry or a marker changed while the change was planned: nothing was changed; run it again",
            "/home/u/.ctxloom/projects/jolly-mute-magma is not a project's database directory: not removed",
            "/work/linked is a linked worktree whose git directory /work/main/.git/worktrees/linked is gone: run `git worktree repair` from its primary checkout, or remove the worktree",
            "the project registry's lock cannot be taken: the lock /h/.ctxloom/projects/index.yaml.lock is not a regular file, so it cannot be locked",
            "/work/tree/.project-id names the project one-id but /work/tree/.ctxloom/project-id names other-id, and there is no .ctxloom/project to settle it: remove the one that is wrong, and nothing is chosen between them",
            "no project old-id is registered or has a directory: nothing to rename",
            "the project id new-id is taken (a directory, a registered id or another project's alias): choose another",
            "the project old-id is in use: /home/u/.ctxloom/projects/old-id/state.db.lock is held by 4242 taskloom tasks add; stop it and run the rename again",
            "the project's directory /home/u/.ctxloom/projects/old-id moved to /home/u/.ctxloom/projects/new-id but the registry could not be written and the directory could not be moved back (permission denied): run the rename again to finish it",
            "taskloom's data now lives in its own directory, but its registry is still at /home/u/.ctxloom/projects/index.yaml and none is at /home/u/.taskloom/projects/index.yaml: a project would be given a new id and lose its list, so nothing is done; stop every taskloom and run `taskloom manage migrate home`",
            "taskloom's data now lives in its own directory, but the list of the project old-id is still at /home/u/.ctxloom/projects/old-id/state.db and none is at /home/u/.taskloom/projects/old-id/state.db: an empty list would be started, so nothing is done; stop every taskloom and run `taskloom manage migrate home`",
        ]
    );
}

#[test]
fn test_no_home_names_the_variable_each_flavor_reads() {
    let unix = RegistryError::NoHome {
        flavor: os::Flavor::Unix,
    };
    let windows = RegistryError::NoHome {
        flavor: os::Flavor::Windows,
    };
    assert_eq!(unix.english(), "no home directory: set HOME");
    assert_eq!(windows.english(), "no home directory: set USERPROFILE");
    assert!(matches!(&unix.args()[..], [("var", Arg::Str(v))] if v == "HOME"));
    assert!(matches!(&windows.args()[..], [("var", Arg::Str(v))] if v == "USERPROFILE"));
}

#[test]
fn test_each_error_gives_its_args_values() {
    let error = RegistryError::InvalidId {
        id: "a".to_string(),
        origin: "b".to_string(),
        reason: "c".to_string(),
    };
    let values: Vec<String> = error
        .args()
        .into_iter()
        .map(|(_, arg)| match arg {
            Arg::Str(s) => s,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(values, ["a", "b", "c"]);
    let io = RegistryError::Io {
        path: "p".to_string(),
        detail: "d".to_string(),
    };
    assert!(
        matches!(&io.args()[..], [("path", Arg::Str(p)), ("ext_err_txt", Arg::Str(d))] if p == "p" && d == "d")
    );
    let cwd = RegistryError::NoWorkingDirectory {
        detail: "d".to_string(),
    };
    assert!(matches!(&cwd.args()[..], [("ext_err_txt", Arg::Str(d))] if d == "d"));
    let relative = RegistryError::RelativePath {
        path: "p".to_string(),
    };
    assert!(matches!(&relative.args()[..], [("path", Arg::Str(p))] if p == "p"));
    let not_db = RegistryError::NotADatabase {
        path: "p".to_string(),
    };
    assert!(matches!(&not_db.args()[..], [("path", Arg::Str(p))] if p == "p"));
    let stale = RegistryError::StaleWorktree {
        root: "r".to_string(),
        git_dir: "g".to_string(),
    };
    assert!(matches!(
        &stale.args()[..],
        [("root", Arg::Str(r)), ("git_dir", Arg::Str(g))] if r == "r" && g == "g"
    ));
    let exhausted = RegistryError::Exhausted { attempts: 7 }.args();
    assert!(matches!(exhausted[0], ("attempts", Arg::Uint(7))));
    let timeout = RegistryError::LockTimeout {
        path: "p".to_string(),
        waited_ms: 9,
    };
    assert!(matches!(
        &timeout.args()[..],
        [("path", Arg::Str(p)), ("waited_ms", Arg::Uint(9))] if p == "p"
    ));
    let replaced = RegistryError::LockReplaced {
        path: "p".to_string(),
        attempts: 3,
    };
    assert!(matches!(
        &replaced.args()[..],
        [("path", Arg::Str(p)), ("attempts", Arg::Uint(3))] if p == "p"
    ));
}

#[test]
fn test_every_error_has_a_catalog_message_with_exactly_its_args() {
    use fluent_syntax::ast::{Entry, Expression, InlineExpression, PatternElement};

    let ftl = crate::EN_US.1;
    let resource = fluent_syntax::parser::parse(ftl).expect("the catalog parses");
    // This crate's own codes: the reader's are in its catalog.
    let samples: Vec<_> = diagnostic_samples()
        .into_iter()
        .filter(|s| s.code().starts_with(code!("")))
        .collect();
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

/// The catalog is exported under the crate's package name, and every code
/// is under that name, with its message using exactly its args. The
/// samples the form's errors forward are tidemark-files' to check.
#[test]
fn test_every_code_is_under_the_crates_name_with_its_message() {
    let (name, text) = crate::EN_US;
    assert_eq!(name, env!("CARGO_PKG_NAME"));
    let ours: Vec<_> = crate::diagnostic_samples()
        .into_iter()
        .filter(|d| d.code().starts_with(code!("")))
        .collect();
    assert_eq!(coded_diagnostic::catalog::check(name, text, &ours), []);
}
