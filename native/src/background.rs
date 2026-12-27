use eframe::egui::Context;
use std::sync::mpsc::{self, Receiver, Sender};

pub fn run<T: Send + 'static>(
    ctx: &Context,
    job: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    send(ctx, tx, job);
    rx
}

pub fn send<T: Send + 'static>(
    ctx: &Context,
    tx: Sender<T>,
    job: impl FnOnce() -> T + Send + 'static,
) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        if let Ok(value) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)) {
            let _ = tx.send(value);
        }
        drop(tx);
        ctx.request_repaint();
    });
}
