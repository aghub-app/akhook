//! `then` functions that run without holding the hook up: what they return
//! waits here, by session, for the session's next event that takes context.

use std::{
    collections::HashMap,
    sync::{Condvar, Mutex},
};

#[derive(Default)]
pub struct Background {
    /// Per session: context from finished functions, or what went wrong.
    waiting: Mutex<HashMap<String, Vec<Done>>>,
    running: Mutex<usize>,
    idle: Condvar,
}

pub enum Done {
    Context { rule: String, text: String },
    Diagnostic(String),
}

impl Background {
    pub fn start(&self) {
        *self.running.lock().unwrap() += 1;
    }

    pub fn finish(&self, session: &str, done: Vec<Done>) {
        self.waiting
            .lock()
            .unwrap()
            .entry(session.to_owned())
            .or_default()
            .extend(done);
        let mut running = self.running.lock().unwrap();
        *running -= 1;
        if *running == 0 {
            self.idle.notify_all();
        }
    }

    /// What finished for the session, taken.
    pub fn take(&self, session: &str) -> Vec<Done> {
        self.waiting
            .lock()
            .unwrap()
            .remove(session)
            .unwrap_or_default()
    }

    /// Blocks until no function runs.
    pub fn wait(&self) {
        let mut running = self.running.lock().unwrap();
        while *running > 0 {
            running = self.idle.wait(running).unwrap();
        }
    }
}
