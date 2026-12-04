use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};
use tokio::time::Instant;

pub(crate) const DEFER_WINDOW: Duration = Duration::from_secs(20);
/// How long after an action is written an app may still answer it. A cold start can take
/// several seconds before the app handles its first action. The widget waits the same time
/// (`resultTimeout` in `use-quick-actions.ts`) and closes quietly if no result arrives.
const RESULT_WINDOW: Duration = Duration::from_secs(30);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    #[test]
    fn a_reply_is_accepted_until_the_thirty_second_deadline_and_dropped_from_it() {
        let start = Instant::now();
        let mut window = ResultWindow::default();
        for (reply_at, expected) in [
            (ms(1), Some(Some("1:1".to_owned()))),
            (ms(10_001), Some(Some("1:1".to_owned()))),
            (ms(29_999), Some(Some("1:1".to_owned()))),
            (ms(30_000), None),
            (ms(45_000), None),
        ] {
            window.sent("play".into(), Some("1:1".into()), start);
            assert_eq!(
                window.accept("play", start + reply_at),
                expected,
                "{reply_at:?}"
            );
        }
    }

    #[test]
    fn a_late_reply_consumes_its_own_slot_before_a_newer_attempt() {
        let start = Instant::now();
        let mut window = ResultWindow::default();
        window.sent("play".into(), Some("1:1".into()), start);
        window.sent("play".into(), Some("1:2".into()), start + ms(31_000));
        // The first reply is late and answers the first attempt; it cannot answer the second.
        assert_eq!(window.accept("play", start + ms(32_000)), None);
        assert_eq!(
            window.accept("play", start + ms(33_000)),
            Some(Some("1:2".to_owned()))
        );
        assert_eq!(window.accept("play", start + ms(34_000)), None);
    }

    #[test]
    fn deadlines_are_per_item_and_a_missing_slot_is_never_accepted() {
        let start = Instant::now();
        let mut window = ResultWindow::default();
        window.sent("play".into(), None, start);
        window.sent("stop".into(), Some("1:9".into()), start + ms(20_000));
        assert_eq!(window.accept("pause", start + ms(1)), None);
        assert_eq!(window.accept("play", start + ms(29_999)), Some(None));
        assert_eq!(
            window.accept("stop", start + ms(49_999)),
            Some(Some("1:9".to_owned()))
        );
    }
}
