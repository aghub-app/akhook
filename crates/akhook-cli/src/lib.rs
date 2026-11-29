//! akhook's command. Each hook call of an agent runs `akhook <agent> hook
//! <name>` once: it finds the config, answers the call through a host whose
//! state is in SQLite, and exits. Nothing stays running.

pub mod agents;
pub mod hook;
pub mod store;
