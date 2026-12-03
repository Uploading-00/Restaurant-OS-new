# WebSocket events — `/api/v1/ws` (spec 7)

## Connecting

```
GET /api/v1/ws
```

Authentication happens on the socket's **first frame** (query-string tokens
leak into proxies, browser history and access logs):

```json
{ "action": "auth", "token": "<access JWT>" }
```

The socket must authenticate within 10 seconds. The server validates the
token and the session (revocation-aware) — a rejected socket receives an
error frame with `error.code = "UNAUTHORIZED"` and is closed. Once
authenticated, the server announces the channels the subscriber is authorized
to receive:

```json
{
  "event_id": "uuid",
  "event": "subscriptions",
  "version": 1,
  "timestamp": "ISO-8601",
  "request_id": "uuid",
  "data": { "channels": ["orders.created", "orders.updated", "..."] }
}
```

Sessions are re-validated every 60 seconds: a socket whose session is
revoked, expired, or whose user was deactivated is closed by the server
instead of living until the TCP connection dies.

## Event envelope (spec 7.2)

```json
{
  "event_id": "uuid",
  "event": "orders.created",
  "version": 1,
  "timestamp": "ISO-8601",
  "request_id": "uuid",
  "data": { }
}
```

`event_id` is stable for the event: every subscriber receives the same id, so
consumers can deduplicate. `request_id` matches the REST request that caused
the event where one exists.

## Channel catalog

This table is derived from `channel_permissions()` in `server/src/events.rs`.
A channel that is published but missing there is silently filtered out, so
the two must change together.

| Channel | Emitted when | Requires | Delivered |
|---|---|---|---|
| `orders.created` | order opened (incl. split target) | orders.view | yes |
| `orders.updated` | items changed, submitted/held/resumed, transferred, merged, invoice cancelled | orders.view | yes |
| `orders.cancelled` | cancelled or merged away | orders.view | yes |
| `orders.completed` | fully paid (invoice issued) | orders.view | yes |
| `tables.status.changed` | occupied / released / transferred / admin change | orders.view | yes |
| `payments.created` | settlement recorded (not replay) | payments.view or orders.view | yes |
| `payments.updated` | invoice-cancellation void | payments.view or orders.view | yes |
| `devices.connected` | device authorized | devices.view | yes |
| `devices.disconnected` | device revoked | devices.view | yes |
| `kds.ticket.created` | order submitted, tickets fired | kds.view or orders.view | yes |
| `kds.ticket.updated` | ticket/item status changed | kds.view or orders.view | yes |
| `printing.updated` | print job status changed | printing.view | yes |
| `inventory.updated` | stock adjusted | inventory.view | yes |
| `inventory.low_stock` | order consumption crosses the reorder level | inventory.view or orders.view | yes |
| `purchasing.updated` | purchase order changed/received | purchasing.view | yes |
| `reports.z_generated` | Z report closed | reports.view | yes |
| `shifts.opened` | cash drawer shift opened | shifts.view | yes |
| `shifts.closed` | cash drawer shift closed | shifts.view | yes |

There are no `kitchen.*`, `notifications.created` or `system.health.changed`
channels: earlier revisions of this document promised them but the server
never emitted them.

## Rules (api-realtime skill)

1. Events are **notifications only** — never treat them as the source of
   truth. Reload authoritative state through REST (`GET /orders/{id}`,
   `GET /tables`, …).
2. **No replay guarantee.** A subscriber that disconnects may miss events; on
   reconnect the client reloads state via REST. The server does not buffer.
3. Duplicate delivery is possible (at-least-once feel under lag); consumers
   deduplicate by `event_id` and always reconcile with REST.
4. Subscribers only ever receive channels their permissions allow; the server
   filters per connection.
5. Keep-alive: send `{"action":"ping"}` — the server answers `pong`. There is
   no offline queue and no client-created transactions, ever (spec 24).
