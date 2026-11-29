//! akhook's command. Each hook call of an agent runs `akhook <agent> hook
//! <name>` once: it finds the config, answers the call through a host whose
//! state is in SQLite, and exits. Nothing stays running but the background
//! functions a call starts, each in a process of its own.

pub mod agents;
pub mod background;
pub mod hook;
pub mod init;
pub mod store;
