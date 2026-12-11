//! A rejection travels as a typed refusal message of the protos, and comes
//! back as the `TaskRejection` (or `SchemaRejection`) whose code, args and
//! English a person reads. The mapping is by the refusal's TYPE alone: a
//! refusal is an OK answer, with no status of its own.

use angzarr_embedded::markup::{DomainMessage, TypedRefusal};
use angzarr_embedded::v1::{component_descriptor, ComponentDescriptor};
use prost::{Message, Name};

use crate::schema::SchemaRejection;
use crate::{
    AddNote, AddTask, Blank, BlockerRequired, Declare, EditNote, EditText, HarpIdRequired, NoNote,
    NoTask, RemoveNote, RemoveTask, Removed, Retag, SchemaNotConfig, SchemaTagRequired, SetStatus,
    StatusRequired, StatusReserved, TagRequired, TaskExists, TaskRejection, TextRequired,
    TriggerRequired, TriggerWithStatus, Unresolved,
};

/// The refusals command `C` lists, by full name, as the generated
/// descriptor of the component `name` declares them.
fn refuses<C: DomainMessage>(name: &str) -> Vec<String>
where
    C::Wire: Name,
{
    let (_, encoded) = crate::descriptors::DESCRIPTORS
        .iter()
        .find(|(component, _)| *component == name)
        .expect("a descriptor of the component");
    let descriptor = ComponentDescriptor::decode(*encoded).expect("a descriptor decodes");
    let Some(component_descriptor::Kind::Aggregate(aggregate)) = descriptor.kind else {
        panic!("{name} is an aggregate");
    };
    aggregate
        .commands
        .into_iter()
        .find(|command| command.type_name == C::Wire::full_name())
        .map(|command| command.refuses)
        .expect("the aggregate takes the command")
}

/// Every task rejection beside the typed refusal it travels as.
fn every_task_refusal() -> Vec<(TaskRejection, TypedRefusal)> {
    let harp = || "swift-amber".to_string();
    let text = |s: &str| s.to_string();
    vec![
        (
            TaskRejection::HarpIdRequired,
            TypedRefusal::of(&HarpIdRequired {}),
        ),
        (
            TaskRejection::TaskExists { harp_id: harp() },
            TypedRefusal::of(&TaskExists { harp_id: harp() }),
        ),
        (TaskRejection::NoTask, TypedRefusal::of(&NoTask {})),
        (
            TaskRejection::Removed { harp_id: harp() },
            TypedRefusal::of(&Removed { harp_id: harp() }),
        ),
        (
            TaskRejection::TextRequired,
            TypedRefusal::of(&TextRequired {}),
        ),
        (
            TaskRejection::StatusRequired,
            TypedRefusal::of(&StatusRequired {}),
        ),
        (
            TaskRejection::StatusReserved {
                status: text("@open"),
            },
            TypedRefusal::of(&StatusReserved {
                status: text("@open"),
            }),
        ),
        (
            TaskRejection::TriggerRequired,
            TypedRefusal::of(&TriggerRequired {}),
        ),
        (
            TaskRejection::BlockerRequired,
            TypedRefusal::of(&BlockerRequired {}),
        ),
        (
            TaskRejection::TagRequired,
            TypedRefusal::of(&TagRequired {}),
        ),
        (
            TaskRejection::Blank {
                field: text("trigger"),
            },
            TypedRefusal::of(&Blank {
                field: text("trigger"),
            }),
        ),
        (
            TaskRejection::TriggerWithStatus {
                status: text("Done"),
                defers: text("Deferred"),
            },
            TypedRefusal::of(&TriggerWithStatus {
                status: text("Done"),
                defers: text("Deferred"),
            }),
        ),
        (
            TaskRejection::Unresolved {
                field: text("defers"),
            },
            TypedRefusal::of(&Unresolved {
                field: text("defers"),
            }),
        ),
        (
            TaskRejection::NoNote { id: 2 },
            TypedRefusal::of(&NoNote { id: 2 }),
        ),
    ]
}

#[test]
fn test_every_typed_refusal_of_a_task_comes_back_as_its_rejection_whole() {
    for (rejection, refusal) in every_task_refusal() {
        assert_eq!(
            TaskRejection::try_from(&refusal),
            Ok(rejection.clone()),
            "{rejection:?}"
        );
    }
}

#[test]
fn test_every_typed_refusal_of_a_declare_comes_back_as_its_rejection_whole() {
    let tag = || "area:cli".to_string();
    assert_eq!(
        SchemaRejection::try_from(&TypedRefusal::of(&SchemaTagRequired {})),
        Ok(SchemaRejection::TagRequired)
    );
    assert_eq!(
        SchemaRejection::try_from(&TypedRefusal::of(&SchemaNotConfig { tag: tag() })),
        Ok(SchemaRejection::NotConfig { tag: tag() })
    );
}

#[test]
fn test_a_refusal_of_another_domain_or_type_is_no_rejection_of_ours() {
    let schema = TypedRefusal::of(&SchemaTagRequired {});
    assert!(TaskRejection::try_from(&schema).is_err());
    let task = TypedRefusal::of(&NoTask {});
    assert!(SchemaRejection::try_from(&task).is_err());
    let foreign = TypedRefusal::of(&RemoveTask {
        reason: crate::RemovalReason::Removed,
    });
    assert!(TaskRejection::try_from(&foreign).is_err());
    assert!(SchemaRejection::try_from(&foreign).is_err());
}

/// Whether the refusals `command` lists include the one `rejection`
/// travels as.
fn lists<C: DomainMessage>(rejection: &TaskRejection) -> bool
where
    C::Wire: Name,
{
    let refusal = every_task_refusal()
        .into_iter()
        .find(|(held, _)| std::mem::discriminant(held) == std::mem::discriminant(rejection))
        .map(|(_, refusal)| refusal)
        .expect("a typed refusal for every rejection");
    let travelled = refusal.packed().type_url.clone();
    refuses::<C>("task")
        .iter()
        .any(|listed| travelled.ends_with(&format!("/{listed}")) || travelled == *listed)
}

/// The refusals each command lists are the ones its rules raise: what the
/// aggregate's own tests drive through the kernel, listed against the
/// protos' `refuses`.
#[test]
fn test_each_command_lists_the_refusals_its_rules_raise() {
    let blank = || TaskRejection::Blank {
        field: "status".to_string(),
    };
    let reserved = || TaskRejection::StatusReserved {
        status: "@open".to_string(),
    };
    let with_status = || TaskRejection::TriggerWithStatus {
        status: "Done".to_string(),
        defers: "Deferred".to_string(),
    };
    let unresolved = || TaskRejection::Unresolved {
        field: "defers".to_string(),
    };
    let removed = || TaskRejection::Removed {
        harp_id: "swift-amber".to_string(),
    };
    let exists = || TaskRejection::TaskExists {
        harp_id: "swift-amber".to_string(),
    };
    for raised in [
        TaskRejection::HarpIdRequired,
        exists(),
        TaskRejection::TextRequired,
        unresolved(),
        blank(),
        reserved(),
        with_status(),
        TaskRejection::TriggerRequired,
        TaskRejection::BlockerRequired,
    ] {
        assert!(lists::<AddTask>(&raised), "AddTask raises {raised:?}");
    }
    for raised in [
        TaskRejection::NoTask,
        removed(),
        unresolved(),
        blank(),
        reserved(),
        TaskRejection::StatusRequired,
        with_status(),
        TaskRejection::TriggerRequired,
        TaskRejection::BlockerRequired,
    ] {
        assert!(lists::<SetStatus>(&raised), "SetStatus raises {raised:?}");
    }
    for raised in [
        TaskRejection::NoTask,
        removed(),
        TaskRejection::TextRequired,
    ] {
        assert!(lists::<EditText>(&raised), "EditText raises {raised:?}");
    }
    for raised in [TaskRejection::NoTask, removed(), TaskRejection::TagRequired] {
        assert!(lists::<Retag>(&raised), "Retag raises {raised:?}");
    }
    for raised in [TaskRejection::NoTask, removed()] {
        assert!(lists::<RemoveTask>(&raised), "RemoveTask raises {raised:?}");
    }
    let session = || TaskRejection::Blank {
        field: "session".to_string(),
    };
    let no_note = || TaskRejection::NoNote { id: 1 };
    for raised in [
        TaskRejection::NoTask,
        removed(),
        TaskRejection::TextRequired,
        session(),
    ] {
        assert!(lists::<AddNote>(&raised), "AddNote raises {raised:?}");
    }
    for raised in [
        TaskRejection::NoTask,
        removed(),
        no_note(),
        TaskRejection::TextRequired,
        session(),
    ] {
        assert!(lists::<EditNote>(&raised), "EditNote raises {raised:?}");
    }
    for raised in [TaskRejection::NoTask, removed(), no_note()] {
        assert!(lists::<RemoveNote>(&raised), "RemoveNote raises {raised:?}");
    }
    assert!(!lists::<AddNote>(&no_note()), "an add names no note");
    assert!(!lists::<RemoveTask>(&TaskRejection::TextRequired));
    assert_eq!(
        refuses::<Declare>("schema").len(),
        2,
        "a declare lists its two"
    );
}

/// A refusal has no status: no hand-written source of the domain spells
/// one.
#[test]
fn test_no_hand_written_source_of_the_domain_names_a_status() {
    let sources = [
        ("default_task.rs", include_str!("default_task.rs")),
        ("default_schema.rs", include_str!("default_schema.rs")),
        ("refusal.rs", include_str!("refusal.rs")),
        ("schema.rs", include_str!("schema.rs")),
        ("lib.rs", include_str!("lib.rs")),
        ("rejection.rs", include_str!("rejection.rs")),
    ];
    for (name, source) in sources {
        for forbidden in ["BusinessStatus", "REFUSAL_STATUS", "with_status"] {
            assert!(
                !source.contains(forbidden),
                "{name} spells {forbidden}: a refusal has no status"
            );
        }
    }
}
