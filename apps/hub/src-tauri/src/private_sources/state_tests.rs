use super::*;
use crate::private_sources::key::KeyId;
use crate::private_sources::verify::{Rejection, SignatureProblem};
use serde_json::json;

const KEY: KeyId = KeyId([0xd7, 0xe6, 0xa6, 0x6f, 0x74, 0xf4, 0x9e, 0xa4]);

fn rejections() -> Vec<(Rejection, SourceState)> {
    vec![
        (
            Rejection::KeyChanged { found: KEY },
            SourceState::KeyChanged {
                found_key_id: "A49EF4746FA6E6D7".into(),
            },
        ),
        (
            Rejection::InvalidSignature(SignatureProblem::Missing),
            SourceState::InvalidSignature {
                problem: SignatureProblem::Missing,
            },
        ),
        (
            Rejection::InvalidSignature(SignatureProblem::Malformed),
            SourceState::InvalidSignature {
                problem: SignatureProblem::Malformed,
            },
        ),
        (
            Rejection::InvalidSignature(SignatureProblem::Legacy),
            SourceState::InvalidSignature {
                problem: SignatureProblem::Legacy,
            },
        ),
        (
            Rejection::InvalidSignature(SignatureProblem::Mismatch),
            SourceState::InvalidSignature {
                problem: SignatureProblem::Mismatch,
            },
        ),
        (
            Rejection::InvalidCatalog("invalid id".into()),
            SourceState::InvalidCatalog {
                error: "invalid id".into(),
            },
        ),
        (
            Rejection::Older {
                received: 1_796_031_000,
                current: 1_796_117_400,
            },
            SourceState::OlderRejected {
                received: "2026-11-30T09:30:00Z".into(),
                current: "2026-12-01T09:30:00Z".into(),
            },
        ),
    ]
}

#[test]
fn a_check_that_passes_is_verified_whether_or_not_there_was_a_copy() {
    for has_copy in [false, true] {
        assert_eq!(
            SourceState::after(has_copy, Attempt::Accepted),
            SourceState::Verified
        );
    }
}

#[test]
fn nothing_to_read_is_offline_with_a_copy_and_unreachable_without_one() {
    assert_eq!(
        SourceState::after(true, Attempt::Unreadable),
        SourceState::Offline
    );
    assert_eq!(
        SourceState::after(false, Attempt::Unreadable),
        SourceState::Unreachable
    );
}

#[test]
fn each_rejection_decides_its_own_state_whatever_the_copy() {
    for (rejection, expected) in rejections() {
        for has_copy in [false, true] {
            assert_eq!(
                SourceState::after(has_copy, Attempt::Rejected(rejection.clone())),
                expected,
                "{rejection:?} with copy: {has_copy}"
            );
        }
    }
}

#[test]
fn a_source_nobody_has_checked_yet_is_judged_by_the_copy_it_has() {
    assert_eq!(SourceState::initial(true), SourceState::Verified);
    assert_eq!(SourceState::initial(false), SourceState::NeverLoaded);
}

#[test]
fn only_a_check_that_verifies_ends_a_warning() {
    // The warning stays while the condition lasts: any attempt that does not verify leaves the
    // source in a state that is not "verified", whatever came before, and only a later attempt
    // that verifies brings it back.
    let failing = [
        Attempt::Unreadable,
        Attempt::Rejected(Rejection::KeyChanged { found: KEY }),
        Attempt::Rejected(Rejection::InvalidCatalog("x".into())),
        Attempt::Rejected(Rejection::InvalidSignature(SignatureProblem::Mismatch)),
        Attempt::Rejected(Rejection::Older {
            received: 1,
            current: 2,
        }),
    ];
    for has_copy in [false, true] {
        for attempt in &failing {
            let state = SourceState::after(has_copy, attempt.clone());
            assert_ne!(state, SourceState::Verified, "{attempt:?}");
            assert_ne!(state, SourceState::NeverLoaded, "{attempt:?}");
        }
        assert_eq!(
            SourceState::after(has_copy, Attempt::Accepted),
            SourceState::Verified
        );
    }
}

#[test]
fn states_serialize_for_the_webview_with_a_kind_and_camel_case_details() {
    let cases = [
        (SourceState::NeverLoaded, json!({"kind": "neverLoaded"})),
        (SourceState::Verified, json!({"kind": "verified"})),
        (SourceState::Offline, json!({"kind": "offline"})),
        (SourceState::Unreachable, json!({"kind": "unreachable"})),
        (
            SourceState::KeyChanged {
                found_key_id: "A49EF4746FA6E6D7".into(),
            },
            json!({"kind": "keyChanged", "foundKeyId": "A49EF4746FA6E6D7"}),
        ),
        (
            SourceState::InvalidSignature {
                problem: SignatureProblem::Legacy,
            },
            json!({"kind": "invalidSignature", "problem": "legacy"}),
        ),
        (
            SourceState::InvalidCatalog {
                error: "invalid id".into(),
            },
            json!({"kind": "invalidCatalog", "error": "invalid id"}),
        ),
        (
            SourceState::OlderRejected {
                received: "a".into(),
                current: "b".into(),
            },
            json!({"kind": "olderRejected", "received": "a", "current": "b"}),
        ),
    ];
    for (state, expected) in cases {
        assert_eq!(serde_json::to_value(&state).unwrap(), expected);
    }
}
