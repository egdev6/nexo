//! The states of a source (docs/private-sources.md section 7).
//!
//! A document that fails any check is ignored and the last verified copy keeps serving, with a
//! warning on the source until the condition is gone. So the state is a function of the latest
//! attempt and of whether a verified copy exists, nothing else: a later attempt that verifies
//! clears any warning, and no other attempt does.
use super::verify::{Rejection, SignatureProblem};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum SourceState {
    /// No check has run and there is no verified copy.
    NeverLoaded,
    /// All checks passed, or the copy in use verified when it was read.
    Verified,
    /// Nothing could be read and a verified copy exists: it keeps serving.
    Offline,
    /// Nothing could be read and there is no verified copy: no apps.
    Unreachable,
    /// Both files arrived but the signature names another key; `found_key_id` is that key.
    KeyChanged {
        found_key_id: String,
    },
    InvalidSignature {
        problem: SignatureProblem,
    },
    /// The signature is valid but the document is not (or `generatedAt` is too far ahead).
    InvalidCatalog {
        error: String,
    },
    /// Valid, but earlier than the copy in use. The two dates are `generatedAt` values.
    OlderRejected {
        received: String,
        current: String,
    },
}

/// What the latest check came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Attempt {
    /// The catalog (or the signature's answer) could not be read.
    Unreadable,
    Rejected(Rejection),
    Accepted,
}

fn date(unix: i64) -> String {
    nexo_catalog::format_generated_at(unix).unwrap_or_default()
}

impl SourceState {
    /// The state after a check, given whether a verified copy was in use before it.
    pub(crate) fn after(has_copy: bool, attempt: Attempt) -> Self {
        match attempt {
            Attempt::Accepted => Self::Verified,
            Attempt::Unreadable if has_copy => Self::Offline,
            Attempt::Unreadable => Self::Unreachable,
            Attempt::Rejected(Rejection::KeyChanged { found }) => Self::KeyChanged {
                found_key_id: found.to_string(),
            },
            Attempt::Rejected(Rejection::InvalidSignature(problem)) => {
                Self::InvalidSignature { problem }
            }
            Attempt::Rejected(Rejection::InvalidCatalog(error)) => Self::InvalidCatalog { error },
            Attempt::Rejected(Rejection::Older { received, current }) => Self::OlderRejected {
                received: date(received),
                current: date(current),
            },
        }
    }

    /// The state of a source nothing has checked in this run.
    pub(crate) fn initial(has_copy: bool) -> Self {
        if has_copy {
            Self::Verified
        } else {
            Self::NeverLoaded
        }
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
