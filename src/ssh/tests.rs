use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The prompts of an attempt do not outlive it. An entry left behind keeps
/// the task that forwards the prompts polling, for as long as the server runs.
#[test]
fn prompts_are_withdrawn_when_the_attempt_ends() {
    let manager = Arc::new(SessionManager::new());
    {
        let (prompts_tx, prompts_rx) = mpsc::unbounded_channel();
        let (responses_tx, responses_rx) = mpsc::unbounded_channel();
        let _prompts = PendingPrompts::register(
            &manager,
            "pane",
            PendingSshAuth {
                prompts_tx,
                prompts_rx: tokio::sync::Mutex::new(prompts_rx),
                responses_tx,
                responses_rx: tokio::sync::Mutex::new(responses_rx),
            },
        );
        assert!(manager.pending_ssh_auth.contains_key("pane"));
    }
    assert!(!manager.pending_ssh_auth.contains_key("pane"));
}

/// The home directory is the path among whatever the remote shell printed
/// around `echo $HOME`.
#[test]
fn remote_home_is_the_last_path_the_shell_printed() {
    let home = |output: &str| remote_home_from(output.as_bytes());
    assert_eq!(home("/home/user\n"), Some(PathBuf::from("/home/user")));
    // CRLF line endings.
    assert_eq!(home("/home/user\r\n"), Some(PathBuf::from("/home/user")));
    // A startup file that speaks before the command runs.
    assert_eq!(home("Welcome!\n/home/user\n"), Some(PathBuf::from("/home/user")));
    // A path with blanks in it is still a path.
    assert_eq!(home("/Users/me/My Home\n"), Some(PathBuf::from("/Users/me/My Home")));
    assert_eq!(home("relative/home\n"), None);
    assert_eq!(home(""), None);
}

/// Test: `borrow()` + conditional apply with 300ms debounce.
/// Simulates rapid frontend resize messages during a divider drag,
/// then verifies only one resize is applied after the drag stops.
#[tokio::test]
async fn test_resize_debounce_conditional_300ms() {
    let (tx, mut rx) = watch::channel(None::<(u16, u16)>);
    let apply_count = Arc::new(AtomicUsize::new(0));
    let last_applied = Arc::new(std::sync::Mutex::new(None::<(u16, u16)>));

    let ac = Arc::clone(&apply_count);
    let la = Arc::clone(&last_applied);

    // Same pattern as resize_debounce_task: borrow_and_update() + conditional apply
    tokio::spawn(async move {
        loop {
            if rx.changed().await.is_err() {
                break;
            }
            let size = *rx.borrow_and_update();
            if let Some((cols, rows)) = size {
                tokio::time::sleep(Duration::from_millis(300)).await;
                let latest = *rx.borrow();
                if latest == Some((cols, rows)) {
                    ac.fetch_add(1, Ordering::SeqCst);
                    *la.lock().unwrap() = Some((cols, rows));
                }
            }
        }
    });

    // Phase 1: Simulate drag — rapid resizes every 25ms for 500ms
    for i in 0..20 {
        let cols = 100 + i;
        let _ = tx.send(Some((cols, 24)));
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // Phase 2: Drag stopped — wait for debounce to settle (300ms + buffer)
    tokio::time::sleep(Duration::from_millis(500)).await;

    let count = apply_count.load(Ordering::SeqCst);
    let final_size = *last_applied.lock().unwrap();

    println!("Conditional 300ms - apply count: {count}, final size: {final_size:?}");

    // Should apply exactly once — the final size after drag stops
    assert_eq!(count, 1, "Expected exactly 1 apply, got {count}");
    assert_eq!(final_size, Some((119, 24)));
}

/// Test: simulate a realistic 3-second divider drag with resize every 25ms.
/// Verifies that only a handful of resizes are applied (not one per message).
#[tokio::test]
async fn test_resize_debounce_realistic_drag() {
    let (tx, mut rx) = watch::channel(None::<(u16, u16)>);
    let apply_count = Arc::new(AtomicUsize::new(0));
    let applied_sizes = Arc::new(std::sync::Mutex::new(Vec::<(u16, u16)>::new()));

    let ac = Arc::clone(&apply_count);
    let sizes = Arc::clone(&applied_sizes);

    tokio::spawn(async move {
        loop {
            if rx.changed().await.is_err() {
                break;
            }
            let size = *rx.borrow_and_update();
            if let Some((cols, rows)) = size {
                tokio::time::sleep(Duration::from_millis(300)).await;
                let latest = *rx.borrow();
                if latest == Some((cols, rows)) {
                    ac.fetch_add(1, Ordering::SeqCst);
                    sizes.lock().unwrap().push((cols, rows));
                }
            }
        }
    });

    // Simulate a 3-second drag: resize every 25ms, cols from 80 to 200.
    let total_steps: u16 = 3000 / 25;
    for i in 0..total_steps {
        let cols = 80 + i;
        let _ = tx.send(Some((cols, 24)));
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // Wait for debounce to settle (300ms task sleep + buffer)
    tokio::time::sleep(Duration::from_millis(800)).await;

    let count = apply_count.load(Ordering::SeqCst);
    let applied = applied_sizes.lock().unwrap().clone();

    println!("Realistic drag - total messages: {total_steps}, applies: {count}");
    println!("Applied sizes: {applied:?}");

    // Should apply only once — the final size (80+119=199, 24)
    assert_eq!(count, 1, "Expected exactly 1 apply during drag, got {count}");
    assert_eq!(applied[0], (199, 24));
}

/// Test: drag and return to original size (edge case).
/// Verifies that even if the final size equals the initial size,
/// the resize is still applied.
#[tokio::test]
async fn test_resize_debounce_return_to_original() {
    let (tx, mut rx) = watch::channel(None::<(u16, u16)>);
    let apply_count = Arc::new(AtomicUsize::new(0));
    let last_applied = Arc::new(std::sync::Mutex::new(None::<(u16, u16)>));

    let ac = Arc::clone(&apply_count);
    let la = Arc::clone(&last_applied);

    tokio::spawn(async move {
        loop {
            if rx.changed().await.is_err() {
                break;
            }
            let size = *rx.borrow_and_update();
            if let Some((cols, rows)) = size {
                tokio::time::sleep(Duration::from_millis(300)).await;
                let latest = *rx.borrow();
                if latest == Some((cols, rows)) {
                    ac.fetch_add(1, Ordering::SeqCst);
                    *la.lock().unwrap() = Some((cols, rows));
                }
            }
        }
    });

    // Drag right, then back to original
    let _ = tx.send(Some((100, 24)));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _ = tx.send(Some((110, 24)));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _ = tx.send(Some((100, 24))); // back to original
    tokio::time::sleep(Duration::from_millis(500)).await;

    let count = apply_count.load(Ordering::SeqCst);
    let final_size = *last_applied.lock().unwrap();

    println!("Return to original - apply count: {count}, final size: {final_size:?}");

    // tmux also applies twice for the "return to original" edge case
    assert!((1..=2).contains(&count), "Expected 1-2 applies, got {count}");
    assert_eq!(final_size, Some((100, 24)));
}
