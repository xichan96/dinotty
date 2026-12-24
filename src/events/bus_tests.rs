use super::*;

#[tokio::test]
async fn test_event_bus_publish_subscribe() {
    let bus = EventBus::new();
    let mut rx = bus.subscribe();

    bus.publish(BusEvent::SessionCreated { pane_id: "pane-1".into(), shell_type: "zsh".into() });

    let event = rx.recv().await.unwrap();
    match event {
        BusEvent::SessionCreated { pane_id, shell_type } => {
            assert_eq!(pane_id, "pane-1");
            assert_eq!(shell_type, "zsh");
        }
        _ => panic!("unexpected event variant"),
    }
}

#[tokio::test]
async fn test_event_bus_multiple_subscribers() {
    let bus = EventBus::new();
    let mut rx1 = bus.subscribe();
    let mut rx2 = bus.subscribe();

    bus.publish(BusEvent::TabClosed { tab_id: "tab-1".into() });

    let e1 = rx1.recv().await.unwrap();
    let e2 = rx2.recv().await.unwrap();

    match (e1, e2) {
        (BusEvent::TabClosed { tab_id: t1 }, BusEvent::TabClosed { tab_id: t2 }) => {
            assert_eq!(t1, "tab-1");
            assert_eq!(t2, "tab-1");
        }
        _ => panic!("unexpected event variant"),
    }
}

#[tokio::test]
async fn test_event_bus_no_subscribers() {
    let bus = EventBus::new();
    // Should not panic when no subscribers
    bus.publish(BusEvent::TabClosed { tab_id: "tab-1".into() });
}

#[tokio::test]
async fn recv_event_survives_lagged_receiver() {
    let bus = EventBus::new();
    let mut rx = bus.subscribe();
    for index in 0..1025 {
        bus.publish(BusEvent::TabClosed { tab_id: format!("tab-{index}") });
    }
    assert!(matches!(recv_event(&mut rx).await, BusRecv::Lagged(_)));
    // The loop must stay alive and keep receiving after the lag.
    match recv_event(&mut rx).await {
        BusRecv::Event(BusEvent::TabClosed { tab_id }) => assert!(tab_id.starts_with("tab-")),
        other => panic!("expected an event after lag, got {other:?}"),
    }
}

#[tokio::test]
async fn test_event_bus_serialization() {
    let event = BusEvent::CommandFinished {
        pane_id: "p1".into(),
        command: "ls -la".into(),
        exit_code: 0,
        duration_ms: 150,
        stdout: "file1.txt\n".into(),
        method: "shell_integration".into(),
    };
    let json = serde_json::to_string(&event).unwrap();
    assert!(json.contains("command_finished"));
    assert!(json.contains("shell_integration"));
}

#[tokio::test]
async fn test_event_bus_verification_code_serialization() {
    let event = BusEvent::VerificationCode {
        request_id: "req-abc".into(),
        code: "123456".into(),
        occurred_at: 1_700_000_000_000,
    };
    let json = serde_json::to_string(&event).unwrap();
    assert!(json.contains("\"event\":\"verification_code\""));
    assert!(json.contains("\"request_id\":\"req-abc\""));
    assert!(json.contains("\"code\":\"123456\""));
    assert!(json.contains("\"occurred_at\":1700000000000"));
}

#[tokio::test]
async fn test_event_bus_verification_code_consumed_serialization() {
    let event = BusEvent::VerificationCodeConsumed {
        request_id: "req-abc".into(),
        ip: "1.2.3.4".into(),
        user_agent: Some("Mozilla/5.0".into()),
        occurred_at: 1_700_000_000_000,
    };
    let json = serde_json::to_string(&event).unwrap();
    assert!(json.contains("\"event\":\"verification_code_consumed\""));
    assert!(json.contains("\"ip\":\"1.2.3.4\""));
    assert!(json.contains("\"user_agent\":\"Mozilla/5.0\""));
}

#[tokio::test]
async fn test_event_bus_verification_code_consumed_without_ua_skips_field() {
    let event = BusEvent::VerificationCodeConsumed {
        request_id: "req-abc".into(),
        ip: "1.2.3.4".into(),
        user_agent: None,
        occurred_at: 0,
    };
    let json = serde_json::to_string(&event).unwrap();
    assert!(!json.contains("user_agent"));
}
