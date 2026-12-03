---
name: restaurant-os-api-realtime
description: Use when designing or changing Restaurant OS REST endpoints, API responses, WebSocket events, reconnect behavior, or request idempotency.
---

# Restaurant OS API and Realtime

## Overview

Keep REST as the versioned request/response contract and WebSocket as an authorized notification channel. The server remains authoritative; realtime delivery must not become an undocumented transaction or offline-sync mechanism.

## When to Use

- Adding or changing an endpoint under `/api/v1`
- Changing request validation, response/error shape, or API authorization
- Publishing, subscribing to, or consuming WebSocket events
- Handling duplicate requests, duplicate events, or reconnects

## REST Contract

- Keep endpoints versioned under `/api/v1`.
- Authenticate and authorize every protected operation; validate inputs at the boundary.
- Document endpoints and audit important operations. Use consistent error handling.
- Preserve the response envelope:

```json
{
  "success": true,
  "data": {},
  "meta": { "request_id": "uuid" }
}
```

- Errors use `success: false`, an error `code`, safe `message`, optional `details`, and `meta.request_id`.
- Never return stack traces, secrets, or sensitive internal details to clients.
- Protect sensitive operations from accidental duplicate execution. Define idempotency using the existing project convention; do not assume an HTTP retry is safe.

## WebSocket Events

Use the specified event envelope: `event_id`, `event`, `version`, `timestamp`, `request_id`, and `data`.

- Authorize each subscription and send only the data that subscriber needs.
- Keep event names and payload changes compatible through explicit versioning.
- Make consumers safe against duplicate delivery and trace events with their IDs.
- Treat events as notifications, not the source of truth. Clients can reload current state through REST.
- After reconnect, reload authoritative state where needed; do not imply that missed events are replayed unless the implementation explicitly guarantees it.
- The spec explicitly excludes offline queues and transactions created without the server.

## Workflow

1. Inspect existing endpoint, response, event, and authorization patterns before adding a contract.
2. Identify the caller, permission, validation rules, state transition, and sensitive fields.
3. Define failure behavior and duplicate-request behavior alongside the success path.
4. For WebSocket changes, specify who may subscribe, the minimal payload, versioning, and REST recovery path.
5. Add contract and integration tests for allowed/denied access, invalid input, errors, duplicate delivery, and reconnect behavior as relevant.

## Verification

- Routes remain under `/api/v1` and follow existing contract conventions.
- Auth, authorization, validation, safe errors, request IDs, and audit requirements are preserved.
- Duplicate-sensitive operations and duplicate events are handled safely.
- WebSocket subscribers receive only authorized, necessary data.
- REST can recover authoritative state; no unapproved offline queue or replay guarantee is claimed.

## Common Rationalizations to Avoid

| Rationalization | Response |
|---|---|
| “The client can trust the WebSocket payload as its database.” | Events notify; REST and server persistence remain authoritative. |
| “Reconnect means missed orders will be replayed.” | The specification promises a REST reload path, not event replay. Verify before claiming replay. |
| “The endpoint is internal, so authorization is unnecessary.” | The API baseline requires authentication and authorization. |
| “A retry is harmless.” | Sensitive operations need explicit duplicate protection and tested behavior. |

## Red Flags

- A payload includes data unrelated to the subscriber’s permission or task.
- Client-facing errors expose stack traces or internal details.
- An API operation can be duplicated into a second payment or other financial effect.
- A feature depends on offline transaction creation or undocumented WebSocket replay.
