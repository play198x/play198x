//! Files on their way to a window, from another copy of the app.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use windows_reactor::ComponentCompletion;

use crate::window::Message;

/// Every window, newest last, and what arrived before there was one.
struct Inbox {
    windows: Vec<ComponentCompletion<Message>>,
    waiting: Vec<Vec<PathBuf>>,
}

static INBOX: Mutex<Inbox> = Mutex::new(Inbox {
    windows: Vec::new(),
    waiting: Vec::new(),
});

fn inbox() -> MutexGuard<'static, Inbox> {
    INBOX.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Let a new window have files.
pub fn join(window: ComponentCompletion<Message>) {
    let mut inbox = inbox();
    let waiting = std::mem::take(&mut inbox.waiting);
    inbox.windows.push(window);
    drop(inbox);
    waiting.into_iter().for_each(deliver);
}

/// Give files to any window that is still open. The newest is as good as any.
pub fn deliver(files: Vec<PathBuf>) {
    let mut inbox = inbox();
    while let Some(window) = inbox.windows.last() {
        if window.clone().complete(Message::Arrived(files.clone())) {
            return;
        }
        inbox.windows.pop();
    }
    inbox.waiting.push(files);
}
