//! Realtime event hub (spec section 7 + api-realtime skill).
//!
//! WebSocket is an authorized notification channel, not a source of truth:
//! - Events follow the envelope: event_id, event, version, timestamp, request_id, data.
//! - Each subscriber receives only channels its permissions allow.
//! - After reconnect clients reload authoritative state via REST; the server
//!   does not replay missed events.

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::broadcast;
use uuid::Uuid;

/// Realtime events published across all phases with the permission required
/// to subscribe.
pub fn channel_permissions() -> HashMap<String, Vec<&'static str>> {
    HashMap::from([
        // Any of the listed permissions grants the channel.
        ("orders.created".to_string(), vec!["orders.view"]),
        ("orders.updated".to_string(), vec!["orders.view"]),
        ("orders.cancelled".to_string(), vec!["orders.view"]),
        ("orders.completed".to_string(), vec!["orders.view"]),
        ("tables.status.changed".to_string(), vec!["orders.view"]),
        (
            "payments.created".to_string(),
            vec!["payments.view", "orders.view"],
        ),
        (
            "payments.updated".to_string(),
            vec!["payments.view", "orders.view"],
        ),
        ("devices.connected".to_string(), vec!["devices.view"]),
        ("devices.disconnected".to_string(), vec!["devices.view"]),
        // Phase 4 — kitchen & printing
        (
            "kds.ticket.created".to_string(),
            vec!["kds.view", "orders.view"],
        ),
        (
            "kds.ticket.updated".to_string(),
            vec!["kds.view", "orders.view"],
        ),
        ("printing.updated".to_string(), vec!["printing.view"]),
        // Phase 5 — inventory & purchasing
        ("inventory.updated".to_string(), vec!["inventory.view"]),
        (
            "inventory.low_stock".to_string(),
            vec!["inventory.view", "orders.view"],
        ),
        ("purchasing.updated".to_string(), vec!["purchasing.view"]),
        // Phase 6 — financial close
        ("reports.z_generated".to_string(), vec!["reports.view"]),
        // Phase 7 — cash drawer sessions. These are published by shifts.rs;
        // without an entry here the subscription filter dropped them.
        ("shifts.opened".to_string(), vec!["shifts.view"]),
        ("shifts.closed".to_string(), vec!["shifts.view"]),
    ])
}

#[derive(Debug, Clone)]
pub struct Event {
    /// Stable for the lifetime of the event: every subscriber sees the same id.
    pub event_id: Uuid,
    pub name: String,
    pub request_id: Uuid,
    pub data: Value,
    pub occurred_at: DateTime<Utc>,
}

impl Event {
    pub fn new(name: impl Into<String>, request_id: Uuid, data: Value) -> Self {
        Event {
            event_id: Uuid::new_v4(),
            name: name.into(),
            request_id,
            data,
            occurred_at: Utc::now(),
        }
    }

    /// Wire envelope per spec 7.2.
    pub fn to_envelope(&self) -> Value {
        json!({
            "event_id": self.event_id,
            "event": self.name,
            "version": 1,
            "timestamp": self.occurred_at.to_rfc3339(),
            "request_id": self.request_id,
            "data": self.data,
        })
    }
}

/// Broadcast hub. A slow/disconnected consumer simply misses notifications —
/// by design; REST remains authoritative.
pub struct EventHub {
    sender: broadcast::Sender<Event>,
}

impl EventHub {
    pub fn new() -> Arc<Self> {
        let (sender, _) = broadcast::channel(512);
        Arc::new(EventHub { sender })
    }

    /// Publish after the authoritative state change has been committed.
    pub fn publish(&self, event: Event) {
        // No subscribers is a normal condition (e.g. no KDS running yet).
        let _ = self.sender.send(event);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.sender.subscribe()
    }

    /// Number of live WebSocket subscribers (operator monitoring).
    pub fn subscriber_count(&self) -> usize {
        self.sender.receiver_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn publishes_to_subscribers() {
        let hub = EventHub::new();
        let mut rx = hub.subscribe();
        hub.publish(Event::new(
            "orders.created",
            Uuid::new_v4(),
            json!({"id": "x"}),
        ));
        let received = rx.recv().await.unwrap();
        assert_eq!(received.name, "orders.created");
    }

    #[test]
    fn envelope_shape() {
        let e = Event::new("orders.updated", Uuid::new_v4(), json!({"id": "x"}));
        let v = e.to_envelope();
        for key in [
            "event_id",
            "event",
            "version",
            "timestamp",
            "request_id",
            "data",
        ] {
            assert!(v.get(key).is_some(), "missing {key}");
        }
        assert_eq!(v["version"], 1);
    }
}
