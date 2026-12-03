use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};
use tokio::time::Instant;

pub(crate) const DEFER_WINDOW: Duration = Duration::from_secs(20);
const RESULT_WINDOW: Duration = Duration::from_secs(10);
const MAX_UNANSWERED: usize = 128;

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WidgetAction {
    pub id: String,
    pub item_id: String,
    pub request_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ActionResult {
    pub id: String,
    pub item_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ActionEvent {
    Delivered {
        action: WidgetAction,
        expects_result: bool,
    },
    Expired(WidgetAction),
    LaunchFailed(WidgetAction),
    Result(ActionResult),
}

pub(crate) struct PendingAction {
    pub action: WidgetAction,
    pub deadline: Instant,
    launch_id: String,
}

#[derive(Default)]
pub(crate) struct PendingActions(HashMap<String, PendingAction>);

impl PendingActions {
    /// A replacement shares the launch already in progress, but has its own deadline.
    pub(crate) fn defer(&mut self, action: WidgetAction, deadline: Instant, now: Instant) -> bool {
        let launch_id = self
            .active(&action.id, now)
            .map(|pending| pending.launch_id.clone());
        let needs_launch = launch_id.is_none();
        let launch_id = launch_id.unwrap_or_else(|| action.request_id.clone());
        self.0.insert(
            action.id.clone(),
            PendingAction {
                action,
                deadline,
                launch_id,
            },
        );
        needs_launch
    }

    pub(crate) fn active(&self, id: &str, now: Instant) -> Option<&PendingAction> {
        self.0.get(id).filter(|pending| now < pending.deadline)
    }

    fn remove_if(
        &mut self,
        id: &str,
        matches: impl FnOnce(&PendingAction) -> bool,
    ) -> Option<WidgetAction> {
        if self.0.get(id).is_some_and(matches) {
            self.0.remove(id).map(|pending| pending.action)
        } else {
            None
        }
    }

    pub(crate) fn delivered(&mut self, id: &str, request_id: &str) -> Option<WidgetAction> {
        self.remove_if(id, |pending| pending.action.request_id == request_id)
    }

    pub(crate) fn expire(&mut self, id: &str, now: Instant) -> Option<WidgetAction> {
        self.remove_if(id, |pending| now >= pending.deadline)
    }

    pub(crate) fn launch_failed(&mut self, id: &str, launch_id: &str) -> Option<WidgetAction> {
        self.remove_if(id, |pending| pending.launch_id == launch_id)
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub(crate) fn discard(&mut self, id: &str) {
        self.0.remove(id);
    }
}

struct Awaiting {
    item_id: String,
    request_id: Option<String>,
    deadline: Instant,
}

/// One window per connection. The wire has no request ID, so same-item replies
/// are correlated in send order. Keep an expired slot until its reply arrives
/// so it cannot be mistaken for a newer attempt at the same item.
#[derive(Default)]
pub(crate) struct ResultWindow {
    awaiting: VecDeque<Awaiting>,
    saturated: bool,
}

impl ResultWindow {
    pub(crate) fn sent(&mut self, item_id: String, request_id: Option<String>, now: Instant) {
        if self.saturated {
            return;
        }
        if self.awaiting.len() == MAX_UNANSWERED {
            // Fail closed on a non-replying session rather than shifting reply alignment.
            self.awaiting.clear();
            self.saturated = true;
            return;
        }
        self.awaiting.push_back(Awaiting {
            item_id,
            request_id,
            deadline: now + RESULT_WINDOW,
        });
    }

    pub(crate) fn accept(&mut self, item_id: &str, now: Instant) -> Option<Option<String>> {
        let index = self
            .awaiting
            .iter()
            .position(|sent| sent.item_id == item_id)?;
        let sent = self.awaiting.remove(index)?;
        (now < sent.deadline).then_some(sent.request_id)
    }
}
