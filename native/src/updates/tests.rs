use super::*;

#[test]
fn no_exit_while_installing_or_after_an_error() {
    let ctx = egui::Context::default();
    let (tx, rx) = mpsc::channel();
    let mut updates = Updates {
        state: State::Installing(rx),
        ..Default::default()
    };
    updates.poll(&ctx, true);
    assert!(updates.installing());
    assert!(!updates.restarting() && !updates.can_check());
    tx.send(Err("failed")).unwrap();
    updates.poll(&ctx, true);
    assert!(!updates.installing() && !updates.restarting());
    assert!(updates.can_check());
    assert!(updates.next.unwrap() > Instant::now());
}

#[test]
fn worker_exit_is_not_a_successful_install() {
    let (_, rx) = mpsc::channel();
    let mut updates = Updates {
        state: State::Installing(rx),
        ..Default::default()
    };
    updates.poll(&egui::Context::default(), false);
    assert!(matches!(updates.state, State::Failed));
}

#[test]
fn finished_install_exits_even_with_auto_check_disabled() {
    let (tx, rx) = mpsc::channel();
    let mut updates = Updates {
        state: State::Installing(rx),
        ..Default::default()
    };
    tx.send(Ok(Outcome::Restart)).unwrap();
    updates.poll(&egui::Context::default(), false);
    assert!(updates.restarting());
    assert!(!updates.installing() && !updates.can_check());
}
