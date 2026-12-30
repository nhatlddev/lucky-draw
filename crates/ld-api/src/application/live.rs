//! Per-session SSE broadcast hub so MC clicks update LED screens instantly.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;
use tokio::sync::broadcast;

const CHANNEL_CAPACITY: usize = 64;

#[derive(Debug, Clone, Serialize)]
pub struct LiveEvent {
    pub action: String,
    pub session_id: i64,
    pub round_no: Option<u32>,
    pub remaining_participants: u32,
    pub remaining_tickets: u32,
    pub payload: serde_json::Value,
}

#[derive(Default)]
pub struct LiveHub {
    channels: Mutex<HashMap<i64, broadcast::Sender<LiveEvent>>>,
}

impl LiveHub {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn subscribe(&self, session_id: i64) -> broadcast::Receiver<LiveEvent> {
        let mut map = self.channels.lock().expect("live hub mutex poisoned");
        map.entry(session_id)
            .or_insert_with(|| broadcast::channel(CHANNEL_CAPACITY).0)
            .subscribe()
    }

    pub fn publish(&self, event: LiveEvent) {
        let sender = {
            let map = self.channels.lock().expect("live hub mutex poisoned");
            map.get(&event.session_id).cloned()
        };
        if let Some(tx) = sender {
            let _ = tx.send(event);
        }
    }
}
