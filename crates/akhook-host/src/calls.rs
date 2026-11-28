//! The answers under way, and what JS asks of the host during one: `exec`
//! and `state`.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use akhook_schema::{Event, Moment};
use serde_json::Value;

use crate::{exec, state};

pub struct Calls {
    under_way: Mutex<HashMap<String, Under>>,
    /// Sessions' current turns, for agents whose events carry none.
    turns: Mutex<HashMap<String, u64>>,
    next: AtomicU64,
    store: Arc<dyn state::Store>,
}

/// One answer under way: its event, its turn and its `run` state, until the
/// answer and its functions in the background are done.
struct Under {
    event: Event,
    turn: String,
    run: HashMap<String, Value>,
    holders: usize,
}

impl Calls {
    pub fn new(store: Arc<dyn state::Store>) -> Self {
        Self {
            under_way: Mutex::default(),
            turns: Mutex::default(),
            next: AtomicU64::default(),
            store,
        }
    }

    /// Starts answering an event, and names the answer for JS.
    pub fn open(&self, event: &Event) -> String {
        let turn = event.scope.turn.clone().unwrap_or_else(|| {
            let session = event.scope.session.clone().unwrap_or_default();
            let mut turns = self.turns.lock().unwrap();
            let turn = turns.entry(session.clone()).or_default();
            if event.on == Moment::TurnBefore {
                *turn += 1;
            }
            format!("{session}#{turn}")
        });
        let name = self.next.fetch_add(1, Ordering::Relaxed).to_string();
        let under = Under {
            event: event.clone(),
            turn,
            run: HashMap::new(),
            holders: 1,
        };
        self.under_way.lock().unwrap().insert(name.clone(), under);
        name
    }

    /// One more holder: a function in the background.
    pub fn hold(&self, name: &str) {
        if let Some(under) = self.under_way.lock().unwrap().get_mut(name) {
            under.holders += 1;
        }
    }

    /// One holder fewer; the last one ends the answer's `run` state.
    pub fn close(&self, name: &str) {
        let mut under_way = self.under_way.lock().unwrap();
        if let Some(under) = under_way.get_mut(name) {
            under.holders -= 1;
            if under.holders == 0 {
                under_way.remove(name);
            }
        }
    }

    /// What JS asks of the host during an answer.
    pub fn serve(&self, op: &str, args: Value) -> Result<Value, String> {
        let name = args["call"].as_str().ok_or("no call")?.to_owned();
        let mut under_way = self.under_way.lock().unwrap();
        let under = under_way
            .get_mut(&name)
            .ok_or_else(|| format!("no answer {name} under way"))?;
        match op {
            "exec" => {
                let cwd = under.event.cwd.clone();
                drop(under_way);
                exec::run(
                    serde_json::from_value(args).map_err(|e| e.to_string())?,
                    &cwd,
                )
            }
            "state" => {
                let op: state::Op = serde_json::from_value(args).map_err(|e| e.to_string())?;
                op.apply(
                    &mut under.run,
                    self.store.as_ref(),
                    &under.event,
                    &under.turn,
                )
            }
            _ => Err(format!("the host does no {op}")),
        }
    }
}
