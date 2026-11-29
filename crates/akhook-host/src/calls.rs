//! The answers under way, and what JS asks of the host during one: `state`.
//! A host keeps nothing between calls but what is in its [`Store`].

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use akhook_schema::{Event, Moment};
use serde_json::{Map, Value};

use crate::state::{self, Store};

pub struct Calls {
    under_way: Mutex<HashMap<String, Under>>,
    next: AtomicU64,
    pub store: Arc<dyn Store>,
}

/// One answer under way: its event, its turn and its `run` state.
struct Under {
    event: Event,
    turn: String,
    run: Map<String, Value>,
}

impl Calls {
    pub fn new(store: Arc<dyn Store>) -> Self {
        Self {
            under_way: Mutex::default(),
            next: AtomicU64::default(),
            store,
        }
    }

    /// Starts answering an event, and names the answer for JS. An agent
    /// whose events carry no turn gets one from the store: a session's turn
    /// advances at each turn.before.
    pub fn open(&self, event: &Event) -> Result<String, String> {
        let turn = match &event.scope.turn {
            Some(turn) => turn.clone(),
            None => {
                let session = event.scope.session.clone().unwrap_or_default();
                let key = format!("akhook:turn:{session}");
                let turn = if event.on == Moment::TurnBefore {
                    state::update(self.store.as_ref(), &key, |n| {
                        Value::from(n.and_then(|n| n.as_u64()).unwrap_or(0) + 1)
                    })?
                } else {
                    self.store.get(&key)?.unwrap_or(Value::from(0))
                };
                format!("{session}#{turn}")
            }
        };
        Ok(self.resume(event.clone(), turn, Map::new()))
    }

    /// Takes up an answer again, for a function that runs after it.
    pub fn resume(&self, event: Event, turn: String, run: Map<String, Value>) -> String {
        let name = self.next.fetch_add(1, Ordering::Relaxed).to_string();
        self.under_way
            .lock()
            .unwrap()
            .insert(name.clone(), Under { event, turn, run });
        name
    }

    /// Ends an answer: its turn and its `run` state as they stand.
    pub fn close(&self, name: &str) -> (String, Map<String, Value>) {
        let under = self.under_way.lock().unwrap().remove(name);
        under.map(|u| (u.turn, u.run)).unwrap_or_default()
    }

    /// What JS asks of the host during an answer.
    pub fn serve(&self, op: &str, args: Value) -> Result<Value, String> {
        let name = args["call"].as_str().ok_or("no call")?.to_owned();
        let mut under_way = self.under_way.lock().unwrap();
        let under = under_way
            .get_mut(&name)
            .ok_or_else(|| format!("no answer {name} under way"))?;
        match op {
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
