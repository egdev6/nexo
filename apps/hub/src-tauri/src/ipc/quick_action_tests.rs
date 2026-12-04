use super::{Client, Hub, item, registration, settle};
use crate::quick_actions_pending::{ActionEvent, ActionResult, WidgetAction};
use nexo_protocol::{Capability, Message};
use std::time::Duration;
use tokio::{sync::broadcast, time::Instant};

async fn send_register(client: &mut Client, id: &str, results: bool) {
    client.hello().await;
    let Message::Register {
        app,
        mut capabilities,
    } = registration(id, "1.2.3")
    else {
        unreachable!();
    };
    if results {
        capabilities.push(Capability::ActionResult);
    }
    client.send(Message::Register { app, capabilities }).await;
}

async fn connected(hub: &Hub, id: &str, results: bool) -> Client {
    let mut client = Client::connect(hub);
    send_register(&mut client, id, results).await;
    assert!(matches!(client.receive().await, Message::Registered { .. }));
    client
}

async fn menu(client: &mut Client, items: &[(&str, bool)]) {
    client
        .send(Message::Menu {
            items: items
                .iter()
                .map(|(id, enabled)| item(id, *enabled, None))
                .collect(),
        })
        .await;
}

async fn sync(client: &mut Client) {
    client.send(Message::Heartbeat { seq: 42 }).await;
    assert_eq!(client.receive().await, Message::HeartbeatAck { seq: 42 });
}

fn request(item_id: &str, request_id: &str) -> WidgetAction {
    WidgetAction {
        id: "alpha".into(),
        item_id: item_id.into(),
        request_id: request_id.into(),
    }
}

fn action(item_id: &str) -> Message {
    Message::Action {
        item_id: item_id.into(),
    }
}

async fn result(client: &mut Client, item_id: &str) {
    client
        .send(Message::ActionResult {
            item_id: item_id.into(),
            ok: false,
            message: Some("Nothing is playing".into()),
        })
        .await;
}

/// Advance paused time while every client keeps answering heartbeats, so the 15 s heartbeat
/// timeout cannot change the snapshot and only the result window separates reply from action.
async fn elapse(total: Duration, clients: &mut [&mut Client]) {
    let mut remaining = total;
    while !remaining.is_zero() {
        let step = remaining.min(Duration::from_secs(10));
        tokio::time::advance(step).await;
        remaining -= step;
        for client in clients.iter_mut() {
            sync(client).await;
        }
    }
}

fn no_event(events: &mut broadcast::Receiver<ActionEvent>) {
    assert_eq!(
        events.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    );
}

#[tokio::test]
async fn quick_action_registration_acknowledges_only_a_declared_capability() {
    let hub = Hub::new();
    let mut legacy = Client::connect(&hub);
    send_register(&mut legacy, "legacy", false).await;
    assert_eq!(
        legacy.receive_line().await,
        "{\"v\":1,\"type\":\"registered\"}\n"
    );
    sync(&mut legacy).await;

    let mut current = Client::connect(&hub);
    send_register(&mut current, "current", true).await;
    assert_eq!(
        current.receive_line().await,
        "{\"v\":1,\"type\":\"registered\",\"action_result\":true}\n"
    );
    sync(&mut current).await;
}

#[tokio::test]
async fn quick_action_results_follow_an_actual_write_once() {
    let hub = Hub::new();
    let mut events = hub.subscribe_action_events();
    let mut client = connected(&hub, "alpha", true).await;
    menu(&mut client, &[("play", true)]).await;
    sync(&mut client).await;
    let view = &hub.snapshot().apps[0];
    assert!(hub.action("alpha", view.generation, view.menu_revision, "play"));
    assert_eq!(client.receive().await, action("play"));
    result(&mut client, "play").await;
    sync(&mut client).await;
    assert_eq!(
        events.try_recv(),
        Ok(ActionEvent::Result(ActionResult {
            id: "alpha".into(),
            item_id: "play".into(),
            request_id: None,
            ok: false,
            message: Some("Nothing is playing".into()),
        }))
    );
    result(&mut client, "play").await;
    sync(&mut client).await;
    no_event(&mut events);
    assert_eq!(&hub.snapshot().apps[0], view);
}

#[tokio::test(start_paused = true)]
async fn quick_action_results_ignore_wrong_item_other_session_legacy_and_late_replies() {
    let hub = Hub::new();
    let mut events = hub.subscribe_action_events();
    let mut alpha = connected(&hub, "alpha", true).await;
    let mut beta = connected(&hub, "beta", true).await;
    let mut legacy = connected(&hub, "legacy", false).await;
    menu(&mut alpha, &[("play", true), ("stop", true)]).await;
    menu(&mut legacy, &[("play", true)]).await;
    sync(&mut alpha).await;
    sync(&mut legacy).await;
    let apps = hub.snapshot().apps;
    for (client, view) in [(&mut alpha, &apps[0]), (&mut legacy, &apps[2])] {
        assert!(hub.action(&view.app.id, view.generation, view.menu_revision, "play"));
        assert_eq!(client.receive().await, action("play"));
    }
    for (client, id) in [
        (&mut alpha, "stop"),
        (&mut beta, "play"),
        (&mut legacy, "play"),
    ] {
        result(client, id).await;
        sync(client).await;
        no_event(&mut events);
    }
    elapse(
        Duration::from_secs(30),
        &mut [&mut alpha, &mut beta, &mut legacy],
    )
    .await;
    result(&mut alpha, "play").await;
    sync(&mut alpha).await;
    no_event(&mut events);
    assert_eq!(hub.snapshot().apps, apps);

    alpha.send(Message::Bye).await;
    alpha.closed().await;
    let mut reconnected = connected(&hub, "alpha", true).await;
    assert_ne!(hub.snapshot().apps[0].generation, apps[0].generation);
    result(&mut reconnected, "play").await;
    sync(&mut reconnected).await;
    no_event(&mut events);
}

#[tokio::test(start_paused = true)]
async fn quick_action_results_arrive_until_the_thirty_second_deadline() {
    let hub = Hub::new();
    let mut events = hub.subscribe_action_events();
    let mut client = connected(&hub, "alpha", true).await;
    menu(&mut client, &[("play", true)]).await;
    sync(&mut client).await;
    let view = hub.snapshot().apps[0].clone();
    let expected = |request_id: Option<&str>| {
        Ok(ActionEvent::Result(ActionResult {
            id: "alpha".into(),
            item_id: "play".into(),
            request_id: request_id.map(str::to_owned),
            ok: false,
            message: Some("Nothing is playing".into()),
        }))
    };
    // A cold start can take longer than the former 10 s window, but not the full 30 s.
    for (attempt, wait) in [Duration::from_millis(10_001), Duration::from_millis(29_999)]
        .into_iter()
        .enumerate()
    {
        assert!(hub.action("alpha", view.generation, view.menu_revision, "play"));
        assert_eq!(client.receive().await, action("play"));
        tokio::time::advance(wait).await;
        result(&mut client, "play").await;
        sync(&mut client).await;
        assert_eq!(events.try_recv(), expected(None), "attempt {attempt}");
        no_event(&mut events);
    }
    // Exactly at the deadline the reply is late and is dropped without an event.
    assert!(hub.action("alpha", view.generation, view.menu_revision, "play"));
    assert_eq!(client.receive().await, action("play"));
    tokio::time::advance(Duration::from_secs(30)).await;
    result(&mut client, "play").await;
    sync(&mut client).await;
    no_event(&mut events);
    // The late reply consumed its own slot, so it cannot answer the next attempt.
    assert!(hub.action("alpha", view.generation, view.menu_revision, "play"));
    assert_eq!(client.receive().await, action("play"));
    result(&mut client, "play").await;
    sync(&mut client).await;
    assert_eq!(events.try_recv(), expected(None));
}

#[tokio::test]
async fn quick_action_live_path_rejects_stale_menu_and_correlates_widget_request() {
    let hub = Hub::new();
    let mut events = hub.subscribe_action_events();
    let mut client = connected(&hub, "alpha", true).await;
    menu(&mut client, &[("play", true)]).await;
    sync(&mut client).await;
    let view = &hub.snapshot().apps[0];
    let wanted = request("play", "1:1");
    assert_eq!(
        hub.send_quick_action(&wanted, Some((view.generation, 0))),
        Err("nexo.quickActions.unavailable")
    );
    sync(&mut client).await;
    no_event(&mut events);

    assert_eq!(
        hub.send_quick_action(&wanted, Some((view.generation, view.menu_revision))),
        Ok(true)
    );
    assert_eq!(client.receive().await, action("play"));
    result(&mut client, "play").await;
    sync(&mut client).await;
    assert_eq!(
        events.try_recv(),
        Ok(ActionEvent::Delivered {
            action: wanted,
            expects_result: true
        })
    );
    assert_eq!(
        events.try_recv(),
        Ok(ActionEvent::Result(ActionResult {
            id: "alpha".into(),
            item_id: "play".into(),
            request_id: Some("1:1".into()),
            ok: false,
            message: Some("Nothing is playing".into()),
        }))
    );
}

#[tokio::test]
async fn quick_action_launch_failure_cancels_the_replacement_without_leaving_a_send() {
    let hub = Hub::new();
    let mut events = hub.subscribe_action_events();
    let original = request("old", "1:1");
    let wanted = request("play", "2:1");
    assert_eq!(
        hub.defer_quick_action(original.clone(), Instant::now()),
        Ok(true)
    );
    assert_eq!(
        hub.defer_quick_action(wanted.clone(), Instant::now()),
        Ok(false)
    );
    hub.quick_action_launch_failed(&original);
    assert_eq!(events.try_recv(), Ok(ActionEvent::LaunchFailed(wanted)));
    let mut client = connected(&hub, "alpha", false).await;
    menu(&mut client, &[("play", true)]).await;
    sync(&mut client).await;
    no_event(&mut events);
}

#[tokio::test(start_paused = true)]
async fn quick_action_queue_delivers_only_the_replacement_and_only_once() {
    let hub = Hub::new();
    let mut events = hub.subscribe_action_events();
    let start = Instant::now();
    assert_eq!(
        hub.defer_quick_action(request("old", "1:1"), start),
        Ok(true)
    );
    let wanted = request("play", "2:1");
    assert_eq!(hub.defer_quick_action(wanted.clone(), start), Ok(false));

    let mut client = connected(&hub, "alpha", false).await;
    menu(&mut client, &[("old", true)]).await;
    sync(&mut client).await;
    menu(&mut client, &[("play", false)]).await;
    sync(&mut client).await;
    no_event(&mut events);

    tokio::time::advance(Duration::from_millis(19_999)).await;
    menu(&mut client, &[("play", true)]).await;
    menu(&mut client, &[("play", true)]).await;
    assert_eq!(client.receive().await, action("play"));
    sync(&mut client).await;
    assert_eq!(
        events.try_recv(),
        Ok(ActionEvent::Delivered {
            action: wanted,
            expects_result: false
        })
    );
    tokio::time::advance(Duration::from_millis(1)).await;
    settle().await;
    sync(&mut client).await;
    no_event(&mut events);
}

#[tokio::test(start_paused = true)]
async fn quick_action_queue_expires_even_without_a_connection_and_never_delivers_late() {
    let hub = Hub::new();
    let mut events = hub.subscribe_action_events();
    let wanted = request("play", "1:1");
    assert_eq!(
        hub.defer_quick_action(wanted.clone(), Instant::now()),
        Ok(true)
    );
    tokio::time::advance(Duration::from_millis(19_999)).await;
    settle().await;
    no_event(&mut events);
    tokio::time::advance(Duration::from_millis(1)).await;
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(1), events.recv())
            .await
            .unwrap(),
        Ok(ActionEvent::Expired(wanted))
    );

    let mut client = connected(&hub, "alpha", false).await;
    menu(&mut client, &[("play", true)]).await;
    sync(&mut client).await;
    no_event(&mut events);
}
