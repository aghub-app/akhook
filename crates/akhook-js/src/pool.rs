//! Realms on threads of their own, each with the config loaded, taking calls
//! from one queue.

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use akhook_cond::Call;
use akhook_core::Outcome;
use akhook_schema::Event;
use serde_json::{Map, Value};

use crate::{HostFn, Js, Loaded};

type Matches = Vec<Map<String, Value>>;

enum Job {
    Then {
        rule: String,
        event: Box<Event>,
        matches: Matches,
        call: String,
        done: Box<dyn FnOnce(Result<Vec<Outcome>, String>) + Send>,
    },
    Matcher {
        call: Call,
        done: Box<dyn FnOnce(Result<bool, String>) + Send>,
    },
}

pub struct Pool {
    jobs: Sender<Job>,
}

impl Pool {
    /// `size` realms, each loading the config. What they load is the same;
    /// the first one's is returned.
    pub fn load(config: &Path, size: usize, host: Arc<HostFn>) -> Result<(Self, Loaded), String> {
        let (jobs, queue) = mpsc::channel::<Job>();
        let queue = Arc::new(Mutex::new(queue));
        let (loaded_tx, loaded_rx) = mpsc::channel();
        for _ in 0..size.max(1) {
            let (config, host, queue, loaded) = (
                config.to_owned(),
                host.clone(),
                queue.clone(),
                loaded_tx.clone(),
            );
            thread::spawn(move || match Js::load(&config, host) {
                Ok((js, rules)) => {
                    let _ = loaded.send(Ok(rules));
                    work(js, &queue);
                }
                Err(error) => {
                    let _ = loaded.send(Err(error));
                }
            });
        }
        drop(loaded_tx);
        let mut first = None;
        for loaded in loaded_rx.iter().take(size.max(1)) {
            let loaded = loaded?;
            first.get_or_insert(loaded);
        }
        Ok((Self { jobs }, first.ok_or("no realm loaded")?))
    }

    /// Calls a rule's `then` and waits for its outcomes.
    pub fn then(
        &self,
        rule: &str,
        event: &Event,
        matches: &Matches,
        call: &str,
    ) -> Result<Vec<Outcome>, String> {
        let (tx, rx) = mpsc::channel();
        self.spawn_then(rule, event, matches, call, move |r| {
            let _ = tx.send(r);
        });
        rx.recv().map_err(|_| "the realm went away".to_owned())?
    }

    /// Calls a rule's `then` without waiting; `done` gets its outcomes.
    pub fn spawn_then(
        &self,
        rule: &str,
        event: &Event,
        matches: &[Map<String, Value>],
        call: &str,
        done: impl FnOnce(Result<Vec<Outcome>, String>) + Send + 'static,
    ) {
        let job = Job::Then {
            rule: rule.to_owned(),
            event: Box::new(event.clone()),
            matches: matches.to_vec(),
            call: call.to_owned(),
            done: Box::new(done),
        };
        if let Err(mpsc::SendError(Job::Then { done, .. })) = self.jobs.send(job) {
            done(Err("no realm is running".into()));
        }
    }

    /// Calls a matcher written in JS and waits for whether it holds.
    pub fn matcher(&self, call: &Call) -> Result<bool, String> {
        let (tx, rx) = mpsc::channel();
        let job = Job::Matcher {
            call: call.clone(),
            done: Box::new(move |r| {
                let _ = tx.send(r);
            }),
        };
        self.jobs
            .send(job)
            .map_err(|_| "no realm is running".to_owned())?;
        rx.recv().map_err(|_| "the realm went away".to_owned())?
    }
}

fn work(mut js: Js, queue: &Mutex<Receiver<Job>>) {
    loop {
        let Ok(job) = queue.lock().unwrap().recv() else {
            return;
        };
        match job {
            Job::Then {
                rule,
                event,
                matches,
                call,
                done,
            } => done(js.then(&rule, &event, &matches, &call)),
            Job::Matcher { call, done } => done(js.matcher(&call)),
        }
    }
}
