//! RED (red/self-hosted-schema): the schema stream's decide and apply.

use angzarr_embedded::ids;
use coded_diagnostic::code;

use super::{
    apply_schema, declared, schema_root, Declare, SchemaRejection, SchemaRetagged, SchemaState,
    SCHEMA_DOMAIN, SCHEMA_STREAM,
};
use crate::{Tag, TASK_DOMAIN};

fn tags(spelled: &[&str]) -> Vec<Tag> {
    spelled
        .iter()
        .map(|s| tagma_core::Tag::parse(s).expect("a valid tag").into())
        .collect()
}

fn spelled(tags: &[Tag]) -> Vec<String> {
    tags.iter().map(Tag::to_string).collect()
}

fn held(spelled: &[&str]) -> SchemaState {
    SchemaState {
        tags: tags(spelled),
        declared: true,
    }
}

#[test]
fn test_the_schema_stream_is_one_fixed_root_outside_the_tasks_domain() {
    assert_ne!(SCHEMA_DOMAIN, TASK_DOMAIN);
    let derived = ids::compute_root(SCHEMA_DOMAIN, SCHEMA_STREAM).unwrap();
    assert_eq!(schema_root(), derived);
    assert_eq!(schema_root(), schema_root(), "one root per store");
}

#[test]
fn test_a_declare_records_the_whole_tag_set_after_it_normalized() {
    let held = held(&[r#"tagma.enum:"triage:kind"=defect"#]);
    let declare = Declare {
        add: tags(&[
            r#"tagma.enum:"triage:kind"=chore"#,
            r#"tagma.permit:"*:*"=false"#,
        ]),
        remove: vec![],
    };
    let event = declared(&held, &declare).unwrap().expect("a change");
    assert_eq!(
        spelled(&event.tags),
        [
            r#"tagma.enum:"triage:kind"=chore"#,
            r#"tagma.enum:"triage:kind"=defect"#,
            r#"tagma.permit:"*:*"=false"#,
        ]
    );
}

#[test]
fn test_a_declare_removes_after_it_adds_as_a_task_retag_does() {
    let held = held(&[r#"tagma.enum:"triage:kind"=defect"#]);
    let both = tags(&[r#"tagma.enum:"triage:kind"=chore"#]);
    let declare = Declare {
        add: both.clone(),
        remove: [both, tags(&[r#"tagma.enum:"triage:kind"=defect"#])].concat(),
    };
    let event = declared(&held, &declare).unwrap().expect("a change");
    assert!(event.tags.is_empty(), "{:?}", spelled(&event.tags));
}

#[test]
fn test_a_declare_that_changes_nothing_records_nothing() {
    let held = held(&[r#"tagma.keys-per-item:area=1"#]);
    let declare = Declare {
        add: tags(&[r#"tagma.keys-per-item:area=1"#]),
        remove: tags(&[r#"tagma.range:"x:y"=1..5"#]),
    };
    assert_eq!(declared(&held, &declare).unwrap(), None);
}

#[test]
fn test_a_declare_of_nothing_is_refused() {
    let refused = declared(&SchemaState::default(), &Declare::default()).unwrap_err();
    assert_eq!(refused, SchemaRejection::TagRequired);
    assert_eq!(
        coded_diagnostic::Diagnostic::code(&refused),
        code!("schema-tag-required")
    );
}

// The stream holds rules, never a task's tags: only `tagma.*` and
// `taskloom.*` (and their dot-descendants) are declared.
#[test]
fn test_a_declare_of_a_tag_outside_the_config_namespaces_is_refused() {
    for tag in ["area:cli", "urgent", "tagmax:x=1", "taskloomish:y"] {
        let declare = Declare {
            add: tags(&[tag]),
            remove: vec![],
        };
        let refused = declared(&SchemaState::default(), &declare).unwrap_err();
        assert_eq!(
            refused,
            SchemaRejection::NotConfig {
                tag: tag.to_string()
            },
            "{tag}"
        );
    }
    for tag in [
        r#"tagma.permit:"area:*"=true"#,
        r#"taskloom.priority_fn:"triage:kind"="1""#,
        "tagma.sub.facet:x=1",
    ] {
        let declare = Declare {
            add: tags(&[tag]),
            remove: vec![],
        };
        assert!(declared(&SchemaState::default(), &declare).is_ok(), "{tag}");
    }
}

// A declare is the store's to judge (tagma's `check`, `taskloom schema
// check`), not decide's: an unknown facet or a malformed value is recorded.
#[test]
fn test_decide_records_a_malformed_config_tag_for_check_to_report() {
    let declare = Declare {
        add: tags(&[
            r#"tagma.arty:"x:y"=scalar"#,
            r#"tagma.range:"x:y"=nonsense"#,
        ]),
        remove: vec![],
    };
    let event = declared(&SchemaState::default(), &declare)
        .unwrap()
        .expect("recorded");
    assert_eq!(event.tags.len(), 2);
}

#[test]
fn test_apply_assigns_the_tag_set_and_marks_the_stream_declared() {
    let mut state = held(&["tagma.keys-per-item:area=1"]);
    state.declared = false;
    let event = SchemaRetagged {
        tags: tags(&["tagma.keys-per-item:repo=1"]),
    };
    apply_schema(&mut state, &event);
    assert_eq!(spelled(&state.tags), ["tagma.keys-per-item:repo=1"]);
    assert!(state.declared);
}

#[test]
fn test_a_removal_of_every_rule_still_leaves_the_stream_declared() {
    let held = held(&["tagma.keys-per-item:area=1"]);
    let declare = Declare {
        add: vec![],
        remove: tags(&["tagma.keys-per-item:area=1"]),
    };
    let event = declared(&held, &declare).unwrap().expect("a change");
    let mut state = held.clone();
    apply_schema(&mut state, &event);
    assert!(state.tags.is_empty());
    assert!(state.declared, "an emptied schema is not reseeded");
}

// ------------------------------------------- the aggregate, on the kernel
//
// The implementation's own (not among the reviewed red tests): the generated
// adapter over the rules above, driven through angzarr-embedded's kernel
// over angzarr-ports' in-memory store, as the binary drives it.

mod on_the_kernel {

    use angzarr_embedded::angzarr_ports::memory::MemoryStore;
    use angzarr_embedded::v1::{CommandBook, Cover, Uuid};
    use angzarr_embedded::{
        Aggregate, Answer, CommandBookExt, EventStore, Handled, Kernel, OnRetryable, Payload,
        Registry, Sampled, Stream, StreamRef, Timestamp,
    };
    use coded_diagnostic::{code, Diagnostic};

    use super::{spelled, tags};
    use crate::schema::{
        schema_root, Declare, SchemaAggregate, SchemaCommand, SchemaEvent, SchemaState,
        SCHEMA_DOMAIN,
    };

    /// Run a future whose every await is ready at once: the test support's.
    use angzarr_embedded::testing::block_on_ready as ready;

    fn cover() -> Cover {
        Cover {
            aggregate: SCHEMA_DOMAIN.to_string(),
            root: Some(schema_root()),
            edition: None,
        }
    }

    struct Schema {
        store: MemoryStore,
        registry: Registry,
        id: u8,
    }

    impl Schema {
        fn new() -> Schema {
            let mut registry = Registry::new();
            crate::register_schema(&mut registry, crate::schema::DefaultSchema::default).unwrap();
            Schema {
                store: MemoryStore::new(),
                registry,
                id: 0,
            }
        }

        fn run(&mut self, declare: Declare) -> Result<Vec<SchemaEvent>, String> {
            self.id += 1;
            let book = CommandBook::command(cover(), SchemaCommand::from(declare).to_any());
            let sampled = Sampled {
                now: Timestamp {
                    seconds: 100,
                    nanos: 0,
                },
                command_id: Uuid::from_bytes([self.id; 16]),
            };
            let handled = ready(
                Kernel::new(&self.registry)
                    .on_retryable(OnRetryable {
                        max_retries: 0,
                        ..OnRetryable::default()
                    })
                    .handle::<SchemaAggregate, _>(&self.store, book, &sampled),
            );
            match handled {
                Ok(Answer::Accepted(Handled::Applied(recorded))) => Ok(recorded
                    .books()
                    .iter()
                    .flat_map(|book| &book.pages)
                    .map(|page| {
                        SchemaEvent::from_any(&match page.body.clone() {
                            Some(angzarr_embedded::v1::event_page::Body::Event(event)) => event,
                            other => panic!("not a domain event: {other:?}"),
                        })
                        .unwrap()
                    })
                    .collect()),
                Ok(Answer::Accepted(Handled::Duplicate(..))) => panic!("a fresh command id"),
                Ok(Answer::Refused(rejected)) => Err(rejected
                    .rejection::<angzarr_embedded::markup::TypedRefusal>()
                    .and_then(|refusal| crate::schema::SchemaRejection::try_from(refusal).ok())
                    .map_or_else(
                        || rejected.code().to_string(),
                        |rejection| rejection.code().to_string(),
                    )),
                Err(other) => panic!("not a rejection: {other:?}"),
            }
        }

        /// The store's fold digest of the schema stream.
        fn digest(&self) -> Vec<angzarr_embedded::Folded> {
            ready(Kernel::new(&self.registry).fold_digest::<SchemaAggregate, _>(&self.store))
                .expect("the schema stream folds")
        }

        fn state(&self) -> SchemaState {
            let cover = cover();
            let stream = StreamRef::try_from(&cover).unwrap();
            let pages = ready(self.store.read(stream, 0, None)).unwrap().pages;
            ready(Stream::<SchemaAggregate>::replay(
                cover.clone(),
                &pages,
                &self.registry,
            ))
            .unwrap()
            .state()
            .state()
            .clone()
        }
    }

    #[test]
    fn test_the_aggregate_is_the_schema_domain() {
        assert_eq!(<SchemaAggregate as Aggregate>::NAME, SCHEMA_DOMAIN);
    }

    #[test]
    fn test_a_declare_through_the_kernel_records_and_replays_the_rules() {
        let mut schema = Schema::new();
        let events = schema
            .run(Declare {
                add: tags(&["tagma.keys-per-item:area=1"]),
                remove: vec![],
            })
            .unwrap();
        assert_eq!(events.len(), 1);
        let state = schema.state();
        assert_eq!(spelled(&state.tags), ["tagma.keys-per-item:area=1"]);
        assert!(state.declared);
    }

    #[test]
    fn test_a_declare_changing_nothing_records_nothing_on_the_stream() {
        let mut schema = Schema::new();
        let declare = Declare {
            add: tags(&["tagma.keys-per-item:area=1"]),
            remove: vec![],
        };
        schema.run(declare.clone()).unwrap();
        assert_eq!(schema.run(declare).unwrap(), []);
    }

    #[test]
    fn test_a_refused_declare_is_a_rejection_by_its_code() {
        let mut schema = Schema::new();
        assert_eq!(
            schema.run(Declare::default()),
            Err(code!("schema-tag-required").to_string())
        );
        assert_eq!(
            schema.run(Declare {
                add: tags(&["area:cli"]),
                remove: vec![],
            }),
            Err(code!("schema-not-config").to_string())
        );
        assert!(!schema.state().declared, "nothing recorded");
    }

    #[test]
    fn test_a_remove_outside_the_config_namespaces_is_refused_too() {
        let mut schema = Schema::new();
        assert_eq!(
            schema.run(Declare {
                add: vec![],
                remove: tags(&["area:cli"]),
            }),
            Err(code!("schema-not-config").to_string())
        );
    }

    #[test]
    fn test_the_state_crosses_the_wire_whole() {
        let state = SchemaState {
            tags: tags(&["tagma.keys-per-item:area=1"]),
            declared: true,
        };
        let wire = tasks_proto::v1::SchemaState::from(state.clone());
        assert_eq!(SchemaState::try_from(wire).unwrap(), state);
    }

    fn declaring(spelled: &str) -> Declare {
        Declare {
            add: tags(&[spelled]),
            remove: vec![],
        }
    }

    #[test]
    fn test_a_schema_stream_digest_carries_the_folded_state() {
        let mut schema = Schema::new();
        schema.run(declaring("tagma.keys-per-item:area=1")).unwrap();
        let digest = schema.digest();
        let [folded] = digest.as_slice() else {
            panic!("one stream, got {digest:?}");
        };
        assert!(folded.state.is_some(), "a digest that carries no state");
    }

    #[test]
    fn test_schema_digests_differ_when_the_folded_states_differ() {
        let digest_of = |spelled| {
            let mut schema = Schema::new();
            schema.run(declaring(spelled)).unwrap();
            schema.digest()
        };
        let one = digest_of("tagma.keys-per-item:area=1");
        let other = digest_of("tagma.keys-per-item:area=2");
        assert_eq!(one[0].head, other[0].head, "the heads are equal");
        assert_ne!(one[0].state, other[0].state);
    }

    #[test]
    fn test_schema_digests_of_the_same_events_replayed_are_equal() {
        let digest_of = || {
            let mut schema = Schema::new();
            schema.run(declaring("tagma.keys-per-item:area=1")).unwrap();
            schema.run(declaring("tagma.keys-per-item:area=2")).unwrap();
            schema.digest()
        };
        assert_eq!(digest_of(), digest_of());
    }

    #[test]
    fn test_a_schema_restored_from_its_snapshot_holds_the_rules_the_fold_made() {
        use crate::domain::Schema as _;
        let mut schema = Schema::new();
        schema.run(declaring("tagma.keys-per-item:area=1")).unwrap();
        let folded = crate::schema::DefaultSchema::default();
        let mut restored = crate::schema::DefaultSchema::default();
        restored.restore(schema.state().into()).unwrap();
        assert_ne!(restored, folded, "the restore took the rules");
        assert_eq!(restored.state(), &schema.state());
    }
}
