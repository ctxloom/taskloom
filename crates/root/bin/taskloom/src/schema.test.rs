//! RED (red/self-hosted-schema, for the owner's review): the store's own
//! tag rules through the real binary (docs/plans/self-hosted-schema.md).
//! The rules are config tags on the store's schema stream; no file layer
//! (home, work root, TASKLOOM_CONFIG_TAG_SCHEMA, --config-set) is read for
//! them, and the old keys are refused, naming `taskloom schema
//! import-config`, which moves them into the store once.

use std::path::Path;

use serde_json::json;

use super::{disk, Env};

fn configure(dir: &Path, yaml: &str) {
    disk::create_dir_all(dir.join(".taskloom")).unwrap();
    disk::write(dir.join(".taskloom/config.yaml"), yaml).unwrap();
}

/// The `code` of the error of the envelope the command ended with.
fn code(ran: &super::Ran) -> String {
    ran.error()["code"].as_str().unwrap().to_string()
}

fn declare(env: &Env, add: &[&str]) {
    let mut args = vec!["manage", "schema", "declare", "--yes", "--format", "json"];
    for tag in add {
        args.extend(["--add", tag]);
    }
    let ran = env.run(&args);
    assert!(ran.ok, "declare: {}", ran.said());
}

/// What `schema export` prints under json: ONE envelope, typed
/// `taskloom.cli.v1.SchemaExport`, no error, whose value is the tagma text
/// itself (a string, one tag a line), the very text the command read back
/// takes. Its consumers read `value`, never the raw stream.
fn export_text(ran: &super::Ran) -> String {
    assert!(ran.ok, "export: {}", ran.said());
    let envelopes = ran.envelopes();
    assert_eq!(envelopes.len(), 1, "one document: {:?}", ran.stdout);
    let envelope = &envelopes[0];
    assert_eq!(envelope["tidemark"], 1);
    assert_eq!(envelope["source"], "taskloom");
    assert_eq!(envelope["type"], "taskloom.cli.v1.SchemaExport");
    assert_eq!(envelope["error"], serde_json::Value::Null);
    envelope["value"]
        .as_str()
        .unwrap_or_else(|| panic!("the tagma text is the value: {envelope}"))
        .to_string()
}

fn exported(env: &Env) -> Vec<String> {
    let ran = env.run(&["manage", "schema", "export"]);
    export_text(&ran).lines().map(str::to_string).collect()
}

// ---------------------------------------------------------- the CLI

#[test]
fn test_schema_export_prints_the_stores_rules_in_tagma_syntax_sorted() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    declare(&env, &["tagma.keys-per-item:lang=1"]);
    let lines = exported(&env);
    let mut sorted = lines.clone();
    sorted.sort();
    assert_eq!(lines, sorted);
    for expected in [
        "tagma.keys-per-item:lang=1",
        "tagma.keys-per-item:area=1",
        r#"tagma.enum:"triage:kind"=defect"#,
        r#"tagma.range:"triage:level"=1..5"#,
    ] {
        assert!(
            lines.iter().any(|l| l == expected),
            "{expected} in {lines:?}"
        );
    }
    assert!(lines.iter().any(|l| l.starts_with("taskloom.priority_fn:")));
    assert!(!lines.iter().any(|l| l.starts_with("tagma.priority_fn:")));
}

#[test]
fn test_schema_export_under_json_is_one_typed_envelope_not_the_raw_tagma_stream() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    let ran = env.run(&["manage", "schema", "export", "--format", "json"]);
    let text = export_text(&ran);
    assert!(
        text.ends_with('\n'),
        "one tag a line, the last ended: {text:?}"
    );
    assert!(
        text.lines()
            .all(|l| l.starts_with("tagma.") || l.starts_with("taskloom.")),
        "{text}"
    );
    assert_eq!(ran.stderr, "", "everything is on stdout under json");
}

/// The round trip the owner ruled (2026-12-06): the value of the export of
/// one project, given as the rules to declare in another, is that project's
/// export again, through the envelope alone.
#[test]
fn test_schema_export_round_trips_through_the_envelope_into_declare() {
    let from = Env::new("calm-otter-fox");
    from.seed("Ship it");
    declare(&from, &["tagma.keys-per-item:lang=1"]);
    let text = export_text(&from.run(&["manage", "schema", "export", "--format", "json"]));
    assert!(text.contains("tagma.keys-per-item:lang=1"), "{text}");

    let into = Env::new("calm-otter-fox");
    into.seed("Ship it");
    let tags: Vec<&str> = text.lines().collect();
    declare(&into, &tags);
    let again = export_text(&into.run(&["manage", "schema", "export", "--format", "json"]));
    assert_eq!(again, text);
}

// `schema` alone is `schema show`, and keeps the shape it had: the store
// is where it reads from now.
#[test]
fn test_schema_show_keeps_its_json_shape_reading_the_store() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    declare(
        &env,
        &[r#"tagma.enum:"area:x"=a"#, r#"tagma.enum:"area:x"=b"#],
    );
    let shown = env.run(&["manage", "schema", "show", "--format", "json"]);
    assert!(shown.ok, "{}", shown.said());
    let doc = shown.json();
    assert_eq!(
        env.run(&["manage", "schema", "show", "--format", "json"])
            .json(),
        doc,
        "schema is show"
    );
    let targets = doc["targets"].as_array().unwrap();
    let find = |name: &str| {
        targets
            .iter()
            .find(|t| t["target"] == name)
            .unwrap_or_else(|| panic!("{name} not in {doc}"))
    };
    assert_eq!(find("area:x")["enum"], json!(["a", "b"]));
    assert_eq!(find("triage:level")["scalar"], true);
    assert_eq!(find("triage:level")["range"], json!({"min": 1, "max": 5}));
    assert_eq!(find("triage:blocks-release")["type"], "semver");
}

#[test]
fn test_schema_check_reports_tagmas_findings_and_fails_on_any() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    let permitted = env.run(&[
        "manage",
        "schema",
        "permits",
        "add",
        "repo:tagma",
        "--format",
        "json",
    ]);
    assert!(permitted.ok, "{}", permitted.said());
    let clean = env.run(&["manage", "schema", "check", "--format", "json"]);
    assert!(clean.ok, "{}", clean.said());
    assert_eq!(clean.json(), json!([]));
    declare(&env, &[r#"tagma.permit:"*:secret"=false"#]);
    let ran = env.run(&["manage", "schema", "check", "--format", "json"]);
    assert!(!ran.ok, "a finding fails check, as lint");
    assert_eq!(
        ran.json(),
        json!([{
            "code": "malformed-value",
            "tag": r#"tagma.permit:"*:secret"=false"#,
            "args": [["facet", "permit"], ["expected", "no value"]],
            "origin": "existing",
        }])
    );
}

#[test]
fn test_schema_declare_answers_the_tags_after_and_whether_they_changed() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    let args = [
        "manage",
        "schema",
        "declare",
        "--yes",
        "--add",
        "tagma.keys-per-item:lang=1",
        "--remove",
        "tagma.keys-per-item:repo=1",
        "--format",
        "json",
    ];
    let first = env.run(&args);
    assert!(first.ok, "{}", first.said());
    assert_eq!(first.json()["changed"], true);
    let tags = first.json()["tags"].clone();
    assert!(tags
        .as_array()
        .unwrap()
        .contains(&json!("tagma.keys-per-item:lang=1")));
    assert!(!tags
        .as_array()
        .unwrap()
        .contains(&json!("tagma.keys-per-item:repo=1")));
    assert_eq!(env.run(&args).json()["changed"], false);
    let ran = env.run(&[
        "manage", "schema", "declare", "--yes", "--add", "area:cli", "--format", "json",
    ]);
    assert_eq!(code(&ran), super::codes::schema_not_config());
}

// ------------------------------------------------- the write path

#[test]
fn test_a_write_is_refused_on_an_introduced_finding_and_warned_on_an_existing() {
    let env = Env::new("calm-otter-fox");
    let ran = env.run(&[
        "tasks",
        "add",
        "Ship it",
        "--format",
        "json",
        "--tag",
        "area:cli",
        "--tag",
        "area:core",
    ]);
    assert!(!ran.ok);
    assert_eq!(code(&ran), super::codes::tag_rules());
    assert!(ran.said().contains("too-many-keys"), "{}", ran.said());

    env.permit_every_tag();
    let ran = env.run(&[
        "tasks", "add", "Ship it", "--format", "json", "--tag", "lang:en", "--tag", "lang:fr",
    ]);
    assert!(ran.ok, "{}", ran.said());
    let harp = ran.json()["harp_id"].as_str().unwrap().to_string();
    declare(&env, &["tagma.keys-per-item:lang=1"]);
    let ran = env.run(&["tasks", "tag", "add", &harp, "x", "--format", "json"]);
    assert!(ran.ok, "an existing finding never refuses: {}", ran.said());
    let warnings = ran.json()["warnings"].clone();
    assert_eq!(warnings.as_array().map(Vec::len), Some(2), "{warnings}");
    assert_eq!(warnings[0]["code"], "too-many-keys");
    assert_eq!(warnings[0]["origin"], "existing");
    let ran = env.run(&["tasks", "tag", "add", &harp, "y"]);
    assert!(ran.ok);
    assert!(
        ran.said().contains("too-many-keys"),
        "warned on stderr: {:?}",
        ran.said()
    );
}

#[test]
fn test_a_task_may_carry_no_taskloom_namespace_tag() {
    let env = Env::new("calm-otter-fox");
    let ran = env.run(&[
        "tasks",
        "add",
        "Ship it",
        "--format",
        "json",
        "--tag",
        "taskloom:x",
    ]);
    assert!(!ran.ok);
    assert_eq!(code(&ran), super::codes::tag_reserved_namespace());
}

// ------------------------------------------ the file layers are gone

#[test]
fn test_no_environment_or_override_affects_tag_rules_and_each_is_refused() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    let narrow = [(
        "TASKLOOM_CONFIG_TAG_SCHEMA",
        r#"tagma.range:"triage:level"="1,2""#,
    )];
    let ran = env.run_with(
        &[
            "tasks",
            "add",
            "Ship it",
            "--format",
            "json",
            "--tag",
            "triage:level=4",
        ],
        &narrow,
    );
    assert_eq!(code(&ran), super::codes::key_moved());
    let ran = env.run(&[
        "tasks",
        "add",
        "Ship it",
        "--format",
        "json",
        "--config-set",
        r#"tag_schema=tagma.range:"triage:level"="1,2""#,
    ]);
    assert_eq!(code(&ran), super::codes::key_moved());
    assert!(
        env.run(&[
            "tasks",
            "add",
            "Ship it",
            "--format",
            "json",
            "--tag",
            "triage:level=4"
        ])
        .ok
    );
}

#[test]
fn test_a_config_file_setting_tag_schema_or_tag_permits_is_refused_naming_the_import() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    for (dir, yaml) in [
        (
            env.project.path(),
            "schema_version: 1\ntag_schema:\n  - 'tagma.enum:\"area:x\"=\"a,b\"'\n",
        ),
        (
            env.project.path(),
            "schema_version: 1\ntag_permits:\n  namespaces:\n    area: open\n",
        ),
        (
            env.home.path(),
            "schema_version: 1\ntag_schema:\n  - 'tagma.enum:\"area:x\"=\"a,b\"'\n",
        ),
    ] {
        configure(dir, yaml);
        let ran = env.run(&["tasks", "list", "--format", "json"]);
        assert!(!ran.ok, "{yaml}");
        assert_eq!(code(&ran), super::codes::key_moved(), "{yaml}");
        assert!(
            ran.said().contains("manage migrate schema"),
            "{}",
            ran.said()
        );
        disk::remove_file(dir.join(".taskloom/config.yaml")).unwrap();
    }
}

// PROPOSAL (ruling 3 asks which): an explicit, one-shot import moves the
// work root's `tag_permits` (taskloom's own repo has one) and
// `tag_schema` into the store, then takes the keys out of the file, its
// other keys and comments kept.
#[test]
fn test_import_config_moves_the_work_roots_permits_into_the_store_once() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    configure(
        env.project.path(),
        "schema_version: 1\n# kept\ntag_permits:\n  namespaces:\n    area: [cli]\n    relates: open\n  tags: [urgent]\n",
    );
    let ran = env.run(&["manage", "migrate", "schema", "--format", "json"]);
    assert!(ran.ok, "{}", ran.said());
    let lines = exported(&env);
    for expected in [
        r#"tagma.permit:"area:cli""#,
        r#"tagma.permit:"relates:*""#,
        "tagma.permit:urgent",
    ] {
        assert!(
            lines.iter().any(|l| l == expected),
            "{expected} in {lines:?}"
        );
    }
    let file = disk::read_to_string(env.project.path().join(".taskloom/config.yaml")).unwrap();
    assert_eq!(file, "schema_version: 1\n# kept\n");
    assert!(
        env.run(&["tasks", "list", "--format", "json"]).ok,
        "the key is gone"
    );
    let again = env.run(&["manage", "migrate", "schema", "--format", "json"]);
    assert!(
        again.ok,
        "nothing left to import is no error: {}",
        again.said()
    );
    assert_eq!(again.json()["changed"], false);
}

// Go's taskloom's own tag-permits file, as Go wrote it (tasks-config's
// testdata), two of its flow lists running on to a second line: the
// import reads it whole, the keys on the second lines among them, and
// leaves the file its stamp and its comments.
#[test]
fn test_import_config_moves_go_s_tag_permits_file_into_the_store() {
    let go = include_str!(
        "../../../../adapters/driven/tasks-config/testdata/go/tag-permits.config.yaml"
    );
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    configure(env.project.path(), go);
    let ran = env.run(&["manage", "migrate", "schema", "--format", "json"]);
    assert!(ran.ok, "{}", ran.said());
    assert_eq!(ran.json()["changed"], true);
    let lines = exported(&env);
    for expected in [
        r#"tagma.permit:"area:domain""#,
        r#"tagma.permit:"area:integration""#,
        r#"tagma.permit:"area:docs""#,
        r#"tagma.permit:"triage:silent-no-op""#,
        r#"tagma.permit:"triage:flaky""#,
        r#"tagma.permit:"landed:*""#,
    ] {
        assert!(
            lines.iter().any(|l| l == expected),
            "{expected} in {lines:?}"
        );
    }
    let file = disk::read_to_string(env.project.path().join(".taskloom/config.yaml")).unwrap();
    assert!(
        !file.lines().any(|l| l.starts_with("tag_permits:")),
        "{file}"
    );
    assert!(file.contains("schema_version: 1\n"), "{file}");
    assert!(file.starts_with("# Taskloom's own config"), "{file}");
}

// ------------------------------------------------ permit and revoke

#[test]
fn test_permit_and_revoke_edit_the_stores_schema_and_never_a_file() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    let ran = env.run(&[
        "manage", "schema", "permits", "add", "area:", "--format", "json",
    ]);
    assert!(ran.ok, "{}", ran.said());
    assert!(
        disk::read(env.project.path().join(".taskloom/config.yaml")).is_err(),
        "no config file written"
    );
    let lines = exported(&env);
    assert!(lines.iter().any(|l| l == r#"tagma.permit:"area:*""#));
    assert!(
        !lines
            .iter()
            .any(|l| l.starts_with("tagma.permit:") && l.contains('=')),
        "a permit is a presence: {lines:?}"
    );
    let ran = env.run(&[
        "tasks", "add", "Ship it", "--format", "json", "--tag", "lang:en",
    ]);
    assert_eq!(code(&ran), super::codes::tag_rules());
    assert!(ran.said().contains("not-permitted"), "{}", ran.said());
    let carrying = env.run(&[
        "tasks", "add", "Ship it", "--format", "json", "--tag", "area:cli",
    ]);
    assert!(carrying.ok, "{}", carrying.said());
    let harp = carrying.json()["harp_id"].as_str().unwrap().to_string();
    let ran = env.run(&[
        "manage", "schema", "permits", "remove", "area:", "--yes", "--format", "json",
    ]);
    assert_eq!(code(&ran), super::codes::permit_in_use());
    assert!(ran.said().contains(&harp), "names the task: {}", ran.said());
}

// ------------------------------------- the general default, `schema init`

/// What `manage schema export` prints of a new project: the general
/// default tag set, as a snapshot.
const GENERAL_EXPORT: &str = r#"tagma.arity:"review:illuminated"=scalar
tagma.arity:"triage:blocks-release"=scalar
tagma.arity:"triage:effort"=scalar
tagma.arity:"triage:kind"=scalar
tagma.arity:"triage:level"=scalar
tagma.arity:"triage:verdict"=scalar
tagma.enum:"triage:kind"=capability
tagma.enum:"triage:kind"=chore
tagma.enum:"triage:kind"=defect
tagma.enum:"triage:verdict"=holds
tagma.enum:"triage:verdict"=obsolete
tagma.enum:"triage:verdict"=partial
tagma.enum:"triage:verdict"=phantom
tagma.enum:"triage:verdict"=unclear
tagma.keys-per-item:area=1
tagma.permit:"area:*"
tagma.permit:"human:action"
tagma.permit:"human:authority"
tagma.permit:"human:decision"
tagma.permit:"human:prerequisite"
tagma.permit:"human:verify"
tagma.permit:"human:voice"
tagma.permit:"queue:*"
tagma.permit:"relates:*"
tagma.permit:"review:*"
tagma.permit:"touches:*"
tagma.permit:"triage:blocks-release"
tagma.permit:"triage:crashes"
tagma.permit:"triage:data-loss"
tagma.permit:"triage:effort"
tagma.permit:"triage:flaky"
tagma.permit:"triage:kind"
tagma.permit:"triage:level"
tagma.permit:"triage:no-workaround"
tagma.permit:"triage:regression"
tagma.permit:"triage:security"
tagma.permit:"triage:silent-no-op"
tagma.permit:"triage:verdict"
tagma.permit:icebox
tagma.permit:someday-maybe
tagma.range:"review:illuminated"=202501010000..209912312359
tagma.range:"triage:effort"=0..5
tagma.range:"triage:level"=1..5
tagma.type:"triage:blocks-release"=semver
taskloom.priority_fn:"triage:kind"="({{triage:level}} > 0 ? 2 ** (3 - {{triage:level}}) : 0.1) * (1 + {{age_days}}/({{age_days}}+90)) / (1 + {{triage:effort}}/2)"
"#;

#[test]
fn test_a_new_projects_export_is_the_general_default_and_checks_clean() {
    let env = Env::new("calm-otter-fox");
    let export = env.run(&["manage", "schema", "export"]);
    assert_eq!(export_text(&export), GENERAL_EXPORT);
    let check = env.run(&["manage", "schema", "check", "--format", "json"]);
    assert!(check.ok, "{}", check.said());
    assert_eq!(check.json(), json!([]));
}

#[test]
fn test_a_new_project_accepts_an_area_as_its_first_write_and_refuses_a_repo() {
    let env = Env::new("calm-otter-fox");
    let added = env.run(&[
        "tasks", "add", "Ship it", "--tag", "area:cli", "--format", "json",
    ]);
    assert!(added.ok, "{}", added.said());
    assert_eq!(added.json()["tags"], json!(["area:cli"]));
    let repo = env.run(&["tasks", "add", "Ship it", "--tag", "repo:tagma"]);
    assert_eq!(repo.code, 48, "{}", repo.said());
    assert!(
        repo.said().contains("not-permitted repo:tagma"),
        "{}",
        repo.said()
    );
}

#[test]
fn test_schema_init_previews_without_writing_then_yes_declares_the_areas() {
    let env = Env::new("calm-otter-fox");
    let args = [
        "manage", "schema", "init", "--area", "cli", "--area", "docs",
    ];
    let preview = env.run(&[&args[..], &["--format", "json"]].concat());
    assert!(preview.ok, "{}", preview.said());
    assert_eq!(preview.json()["changed"], true);
    let tags = preview.json()["tags"].clone();
    assert!(tags
        .as_array()
        .unwrap()
        .contains(&json!(r#"tagma.permit:"area:cli""#)));
    assert!(!tags
        .as_array()
        .unwrap()
        .contains(&json!(r#"tagma.permit:"area:*""#)));
    assert!(
        preview.said().contains(
            "taskloom manage schema init --template general --area cli --area docs --yes"
        ),
        "{}",
        preview.said()
    );
    // Nothing was written: the store has no schema history, so the area
    // customization still lands, which it would not on a seeded one.
    let applied = env.run(&[&args[..], &["--yes", "--format", "json"]].concat());
    assert!(applied.ok, "{}", applied.said());
    assert_eq!(applied.json()["changed"], true);
    assert_eq!(applied.json()["tags"], tags);
    assert!(env.run(&["tasks", "add", "A", "--tag", "area:docs"]).ok);
    let refused = env.run(&["tasks", "add", "B", "--tag", "area:other"]);
    assert_eq!(refused.code, 48, "{}", refused.said());
    // Idempotent: a second run declares nothing.
    let again = env.run(&[&args[..], &["--yes", "--format", "json"]].concat());
    assert!(again.ok, "{}", again.said());
    assert_eq!(again.json()["changed"], false);
}

#[test]
fn test_schema_init_without_areas_leaves_area_open_and_is_a_no_op_on_a_default_store() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    let ran = env.run(&["manage", "schema", "init", "--yes", "--format", "json"]);
    assert!(ran.ok, "{}", ran.said());
    assert_eq!(ran.json()["changed"], false);
    assert_eq!(exported(&env).join("\n") + "\n", GENERAL_EXPORT);
}

#[test]
fn test_schema_init_areas_on_a_store_with_area_open_is_refused_with_48() {
    let env = Env::new("calm-otter-fox");
    env.seed("Ship it");
    let ran = env.run(&["manage", "schema", "init", "--area", "cli", "--yes"]);
    assert_eq!(ran.code, 48, "{}", ran.said());
    assert_eq!(code(&ran), super::codes::schema_init_conflict());
    assert_eq!(exported(&env).join("\n") + "\n", GENERAL_EXPORT);
}

#[test]
fn test_schema_init_ctxloom_declares_the_ctxloom_template() {
    let env = Env::new("calm-otter-fox");
    let ran = env.run(&["manage", "schema", "init", "--template", "ctxloom", "--yes"]);
    assert!(ran.ok, "{}", ran.said());
    let lines = exported(&env);
    assert_eq!(lines.len(), 67);
    assert!(lines.iter().any(|l| l.starts_with("taskloom.decay_fn:")));
    assert!(
        env.run(&[
            "tasks",
            "add",
            "A",
            "--tag",
            "landed:x",
            "--tag",
            "platform:linux"
        ])
        .ok
    );
    let area = env.run(&["tasks", "add", "B", "--tag", "area:cli"]);
    assert_eq!(area.code, 48, "{}", area.said());
    let check = env.run(&["manage", "schema", "check", "--format", "json"]);
    assert!(!check.ok, "area and repo are unpermitted until permitted");
    let unknown = env.run(&["manage", "schema", "init", "--template", "nope"]);
    assert_eq!(unknown.code, 48, "{}", unknown.said());
}

#[test]
fn test_schema_init_is_refused_for_a_blank_area() {
    let env = Env::new("calm-otter-fox");
    let ran = env.run(&["manage", "schema", "init", "--area", " ", "--yes"]);
    assert_eq!(ran.code, 48, "{}", ran.said());
    assert_eq!(code(&ran), super::codes::blank());
}
