#[cfg(windows)]
mod archive;
mod handshake;
#[cfg(any(not(windows), test))]
mod image;
mod package;
mod release;
#[cfg(test)]
mod tests;
#[cfg(windows)]
pub(crate) mod windows;
mod work;

pub(crate) use handshake::{relaunch, signal};

use crate::lang::{msg, tr};
use eframe::egui::{self, Ui};
use package::Package;
use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const PAYLOAD: &str = if cfg!(windows) {
    "release.zip"
} else {
    "release.AppImage"
};
const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);

enum Outcome {
    Manual,
    Current,
    Ready(Package),
    Restart,
}

type UpdateResult = Result<Outcome, &'static str>;

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Checking(Receiver<UpdateResult>),
    Installing(Receiver<UpdateResult>),
    Done(Outcome),
    Failed,
}

#[derive(Default)]
pub struct Updates {
    next: Option<Instant>,
    state: State,
}

fn run(
    ctx: &egui::Context,
    task: impl FnOnce() -> UpdateResult + Send + 'static,
) -> Receiver<UpdateResult> {
    let ctx = ctx.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(task());
        ctx.request_repaint();
    });
    rx
}

impl Updates {
    #[cfg(windows)]
    pub(crate) fn rolled_back(&mut self) {
        self.state = State::Failed;
        self.next = Some(Instant::now() + CHECK_INTERVAL);
    }

    pub fn install(&mut self, ctx: &egui::Context) {
        self.state = match std::mem::take(&mut self.state) {
            State::Done(Outcome::Ready(package)) => {
                ctx.request_repaint();
                State::Installing(run(ctx, move || package.install()))
            }
            state => state,
        };
    }

    pub fn poll(&mut self, ctx: &egui::Context, auto: bool) {
        if let State::Checking(rx) | State::Installing(rx) = &self.state {
            self.state = match rx.try_recv() {
                Ok(Ok(outcome)) => State::Done(outcome),
                Err(mpsc::TryRecvError::Empty) => return,
                _ => State::Failed,
            };
            self.next = Some(Instant::now() + CHECK_INTERVAL);
        }
        if auto && self.can_check() {
            let next = *self
                .next
                .get_or_insert_with(|| Instant::now() + Duration::from_secs(5));
            let delay = next.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                self.state = State::Checking(run(ctx, package::check));
            } else {
                ctx.request_repaint_after(delay);
            }
        }
    }

    fn can_check(&self) -> bool {
        matches!(
            self.state,
            State::Idle | State::Failed | State::Done(Outcome::Manual | Outcome::Current)
        )
    }

    pub fn ready(&self) -> bool {
        matches!(self.state, State::Done(Outcome::Ready(_)))
    }

    pub fn installing(&self) -> bool {
        matches!(self.state, State::Installing(_))
    }

    pub fn restarting(&self) -> bool {
        matches!(self.state, State::Done(Outcome::Restart))
    }

    pub fn panel(&mut self, ui: &mut Ui, auto: &mut bool, accent: egui::Color32) -> (bool, bool) {
        ui.heading(concat!("KiZplayer ", env!("CARGO_PKG_VERSION")).replace('+', ""));
        let changed = ui.checkbox(auto, tr(msg::AUTO_UPDATE)).changed();
        let foreground = ui.visuals().panel_fill;
        let button = |label| {
            egui::Button::new(egui::RichText::new(tr(label)).color(foreground))
                .fill(accent)
                .corner_radius(15)
        };
        if ui
            .add_enabled(self.can_check(), button(msg::CHECK_UPDATES))
            .clicked()
        {
            self.state = State::Checking(run(ui.ctx(), package::check));
        }
        let install = ui
            .add_enabled(self.ready(), button(msg::INSTALL_UPDATES))
            .clicked();
        match &self.state {
            State::Checking(_) => ui.label(tr(msg::CHECKING_UPDATES)),
            State::Done(Outcome::Manual) => ui.label(tr(msg::UPDATE_REQUIREMENTS)),
            State::Done(Outcome::Current) => ui.label(tr(msg::UP_TO_DATE)),
            State::Done(Outcome::Ready(package)) => {
                ui.label(format!("{} {}", tr(msg::UPDATE_READY), package.tag))
            }
            State::Failed => ui.label(tr(msg::UPDATE_FAILED)),
            _ => return (changed, install),
        };
        (changed, install)
    }
}
