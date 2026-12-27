use crate::{
    catalog::{interactive_search, Res, Track},
    lang::msg,
};
use eframe::egui::Context;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(crate) enum Reply {
    Partial(Vec<Track>),
    Finished(Res<Vec<Track>>),
}

pub(crate) type Request = Receiver<Reply>;

pub(crate) fn start(query: &str, source: usize, fallback: bool, ctx: &Context) -> Option<Request> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let query = query.to_owned();
    let repaint = ctx.clone();
    let (tx, rx) = mpsc::channel();
    crate::background::send(ctx, tx.clone(), move || {
        let result = interactive_search(&query, source, fallback, |tracks| {
            if tx.send(Reply::Partial(tracks)).is_ok() {
                repaint.request_repaint();
            }
        });
        Reply::Finished(result)
    });
    Some(rx)
}

pub(crate) fn poll(request: &mut Option<Request>) -> Option<Res<Vec<Track>>> {
    let result = match request.as_ref()?.try_recv() {
        Ok(Reply::Partial(tracks)) => return Some(Ok(tracks)),
        Ok(Reply::Finished(result)) => result,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err(msg::ADAPTER_TIMEOUT.into()),
    };
    *request = None;
    Some(result)
}
