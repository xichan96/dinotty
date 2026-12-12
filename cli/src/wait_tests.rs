use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;

#[test]
fn approval_detection_matches_common_prompts() {
    assert!(looks_like_approval("Do you want to proceed?"));
    assert!(looks_like_approval("Allow this command?"));
    assert!(looks_like_approval("Would you like to run the following command?"));
    assert!(!looks_like_approval("✻ Thinking…"));
}

#[test]
fn approval_detection_ignores_scrolled_off_prompts() {
    let scrollback = format!("Do you want to proceed?\n{}", "working\n".repeat(40));
    assert!(!looks_like_approval(&scrollback));

    let at_bottom = format!("{}Do you want to proceed?", "working\n".repeat(40));
    assert!(looks_like_approval(&at_bottom));
}

#[test]
fn wait_tracker_change_needs_a_previous_sample() {
    let mut tracker = WaitTracker::new(vec![WaitUntil::Change], Duration::from_mins(15));
    let t0 = Instant::now();
    assert!(tracker.observe("p1", "a", t0).is_none());
    assert!(tracker.observe("p1", "a", t0 + Duration::from_secs(3)).is_none());
    let event = tracker.observe("p1", "b", t0 + Duration::from_secs(6)).unwrap();
    assert_eq!(event.reason, WaitReason::Change);
    assert_eq!(event.pane_id, "p1");
    assert_eq!(event.content, "b");
}

#[test]
fn wait_tracker_idle_requires_the_full_window_and_resets_on_change() {
    let mut tracker = WaitTracker::new(vec![WaitUntil::Idle], Duration::from_secs(60));
    let t0 = Instant::now();
    assert!(tracker.observe("p1", "a", t0).is_none());
    assert!(tracker.observe("p1", "a", t0 + Duration::from_secs(59)).is_none());
    let event = tracker.observe("p1", "a", t0 + Duration::from_secs(60)).unwrap();
    assert_eq!(event.reason, WaitReason::Idle);

    let mut tracker = WaitTracker::new(vec![WaitUntil::Idle], Duration::from_secs(60));
    assert!(tracker.observe("p1", "a", t0).is_none());
    assert!(tracker.observe("p1", "b", t0 + Duration::from_secs(30)).is_none());
    assert!(tracker.observe("p1", "b", t0 + Duration::from_secs(89)).is_none());
    assert_eq!(
        tracker.observe("p1", "b", t0 + Duration::from_secs(90)).unwrap().reason,
        WaitReason::Idle
    );
}

fn spawn_screen_server() -> (String, Arc<AtomicBool>, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        let mut requests = 0_usize;
        while !thread_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    // `accept` inherits the listener's nonblocking mode on
                    // Windows, so the request could still be in flight when
                    // the first read runs. Block until it arrives.
                    let _ = stream.set_nonblocking(false);
                    let mut request = [0_u8; 2048];
                    let _ = stream.read(&mut request);
                    let content =
                        if requests == 0 { "thinking" } else { "Do you want to proceed?" };
                    requests += 1;
                    let body = serde_json::json!({ "content": content }).to_string();
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(response.as_bytes());
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });
    (format!("http://{address}"), stop, handle)
}

#[test]
fn wait_polls_the_screen_until_an_approval_appears() {
    let (base_url, stop, handle) = spawn_screen_server();
    let http = crate::api::HttpClient::connect(&crate::config::Config {
        base_url,
        pane_id: None,
        token: Some("test".into()),
    })
    .unwrap();

    let outcome = wait_for_event(
        &http,
        &["p1".to_string()],
        &[WaitUntil::Approval],
        Duration::from_secs(5),
        Duration::from_millis(20),
        Duration::from_mins(1),
    );

    stop.store(true, Ordering::Relaxed);
    handle.join().unwrap();

    let WaitOutcome::Event(event) = outcome.unwrap() else {
        panic!("expected an approval event");
    };
    assert_eq!(event.pane_id, "p1");
    assert_eq!(event.reason, WaitReason::Approval);
}

#[test]
fn wait_tracker_approval_wins_on_the_first_sample() {
    let mut tracker = WaitTracker::new(
        vec![WaitUntil::Approval, WaitUntil::Change, WaitUntil::Idle],
        Duration::from_mins(15),
    );
    let event = tracker.observe("p1", "Do you want to proceed?", Instant::now()).unwrap();
    assert_eq!(event.reason, WaitReason::Approval);
}

#[test]
fn wait_summaries_and_json_are_stable() {
    let event = WaitEvent {
        pane_id: "p1".into(),
        reason: WaitReason::Approval,
        content: "Do you want to proceed?".into(),
    };
    assert_eq!(wait_event_summary(&event), "approval pane p1");
    assert_eq!(wait_event_json(&event)["reason"], "approval");
    assert_eq!(wait_timeout_summary(Duration::from_secs(5)), "timeout after 5s");
    assert_eq!(wait_timeout_json(Duration::from_secs(5))["reason"], "timeout");
}
