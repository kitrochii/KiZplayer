use eframe::egui::Context;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, Sender},
    Arc,
};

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

pub struct Pending<T> {
    pub result: Receiver<T>,
    cancel: Arc<AtomicBool>,
}

impl<T> Pending<T> {
    pub fn new(ctx: &Context, job: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> Self
    where
        T: Send + 'static,
    {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let result = run(ctx, move || job(&flag));
        Self { result, cancel }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl<T> Drop for Pending<T> {
    fn drop(&mut self) {
        self.cancel();
    }
}
