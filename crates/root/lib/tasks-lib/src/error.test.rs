//! The errors' English and the catalog.

use coded_diagnostic::{Arg, Diagnostic};

presentation::english_for!(&[crate::EN_US.1]);

use super::{diagnostic_samples, BuildError};

fn arg_names(d: &dyn Diagnostic) -> Vec<&str> {
    d.args().into_iter().map(|(name, _)| name).collect()
}

#[test]
fn test_each_error_renders_its_english_fallback() {
    let english: Vec<String> = diagnostic_samples().iter().map(|d| d.english()).collect();
    assert_eq!(
        english,
        [
            "the working directory is not an absolute path: work/taskloom",
            "there is no home to move the task lists from and to: set HOME, or TASKLOOM_HOME and --from",
            "the place to move the task lists from is the place to move them to (/home/u/.ctxloom): TASKLOOM_HOME still names the older directory, so unset it or point it at the new one, or name the older directory with --from",
            "cannot move /home/u/.taskloom/projects/jolly-mute-magma: no space left on device",
            "the place to move from, /home/u/.ctxloom, is not a directory holding projects: nothing is moved",
            "the directory /work/tree is registered for more than one project (jolly-mute-magma, swift-amber-falcon): which is right is not for the move to decide; remove the entries that are wrong from the registry",
            "/home/u/.ctxloom/projects/jolly-mute-magma/state.db is a link: it is not followed and not skipped, so the move waits; replace it by what it names, or remove it",
            "/home/u/.ctxloom/projects/not a name holds a list and its name is no project id: rename or remove it",
            "cannot read /home/u/.ctxloom/projects/jolly-mute-magma: permission denied",
            "/home/u/.taskloom/projects is there already, and lists are still unmoved at the older place: only one place may be valid, so the move waits; look at what is there",
            "the project jolly-mute-magma has a list at /home/u/.ctxloom/projects/jolly-mute-magma/state.db and one set aside at /home/u/.ctxloom/projects/jolly-mute-magma/state.db.moved-20261230T093000Z: something made a list after the old one was set aside, and which is right is not for the move to decide. The files of both sets: /home/u/.ctxloom/projects/jolly-mute-magma/state.db (4096 bytes, 0 records). To keep the one set aside, which loses nothing: make the directory /home/u/.ctxloom/projects/jolly-mute-magma/stray-20261230T093500Z, move state.db, state.db-wal and state.db-shm (those that exist, all together) into it, leave the file set aside where it is, and run again. Never rename one to the other's name: a log beside a list is applied to it",
            "the project jolly-mute-magma has more than one file set aside (state.db.moved-20261230T093000Z, state.db.moved-20261230T093500Z): which is the list is not for the move to decide; move the ones that are not into a directory of your own, together with their logs, and run again",
            "/home/u/.ctxloom/projects/jolly-mute-magma/state.db is no whole database (no migrations ledger): it is not moved as a list",
            "the project jolly-mute-magma: /home/u/.ctxloom/projects/jolly-mute-magma has what is left of a list (side files and no list) and no list to move: look at it",
            "a list was made at /home/u/.ctxloom/projects/jolly-mute-magma/state.db after the move: it is not in the new place; carry its tasks over with `taskloom tasks import` of that file (in the project, with --yes), then move it aside by hand",
            "the registry is two files: /home/u/.ctxloom/projects/index.yaml, which an old build made after the registry was set aside, and /home/u/.ctxloom/projects/index.yaml.moved-20261230T093000Z, the registry itself. Entries only the new one has: made-in-the-gap at /work/tree. Nothing is decided and nothing is changed. To go on, which loses nothing: make the directory /home/u/.ctxloom/projects/stray-registry-20261230T093500Z, move the first file into it, leave the second where it is, and run again; then in the directory of each project named above run `taskloom manage doctor repoint <id> --yes`, and where a task was added in a directory that had no marker also `taskloom tasks import <new id> --yes`",
            "lists are there and no registry at all in /home/u/.ctxloom/projects: no directory without a marker would find its project, so nothing is moved; restore the registry, or make an empty one on purpose",
            "the copy /home/u/.taskloom/projects/jolly-mute-magma/state.db.moving exports differently from the list /home/u/.ctxloom/projects/jolly-mute-magma/state.db: it is not put in place, and the list is not changed",
        ]
    );
}

#[test]
fn test_each_error_gives_its_args_values() {
    let error = BuildError::RelativeCwd {
        cwd: "c".to_string(),
    };
    assert!(
        matches!(&error.args()[..], [("cwd", Arg::Str(c))] if c == "c"),
        "{error:?}"
    );
    assert!(matches!(error, BuildError::RelativeCwd { .. }), "{error:?}");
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
