---
name: restaurant-os-security-rbac
description: Use when changing Restaurant OS authentication, central RBAC, permissions, sessions, device access, sensitive data, or security controls.
---

# Restaurant OS Security and RBAC

## Overview

Enforce identity and least privilege centrally in the shared backend. A client’s screen state, application type, or locally cached role is not authorization.

## When to Use

- Changing login, PIN, token refresh, session expiry, logout, or revocation
- Adding roles, permissions, protected operations, or device authorization
- Handling employee/customer data, files, backups, or security-sensitive settings
- Reviewing API exposure, rate limits, audit behavior, or threat models

## Authentication and Authorization

- Support only the authentication methods implemented and approved: username/password and PIN; biometrics are conditional on device and technical support.
- Enforce authorization on each protected endpoint and sensitive action in the backend.
- Use centrally managed, fine-grained permissions that can be customized by application, module, and operation. Initial roles are examples, not immutable policy.
- Implement session expiration, token refresh, logout, revocation, and active-session management consistently.
- Authorize device access. Do not trust a device merely because it is on the LAN.
- Keep password hashing secure; never store passwords, tokens, or secrets in plaintext.

## Data and API Protection

- Validate all input and apply rate limiting to exposed APIs and authentication attempts.
- Encrypt network traffic, including within the LAN, as required by the specification.
- Protect employee, customer, file, and backup data with explicit access controls.
- Record important security-sensitive actions in audit logs without leaking credentials or unnecessary personal data.
- Return safe errors only; never expose stack traces or secret/internal implementation details.
- Model threats and run security tests before commercial release. Verify actual controls in code and deployment; requirements alone are not proof.

## Workflow

1. Identify the actor, resource, action, application, and data sensitivity.
2. Find the server-side permission check and session/device lifecycle before changing the UI.
3. Define deny behavior, revocation behavior, and relevant audit events.
4. Add tests for permitted access, denied access, expired/revoked sessions, and cross-role or cross-device boundaries.
5. Review logs, errors, and responses for secret or personal-data exposure.

## Verification

- Every protected operation has a server-side authorization check.
- Roles remain configurable; permissions are appropriately granular.
- Session expiry, refresh, logout, and revocation behave as specified.
- Input validation, rate limiting, transport encryption, audit, and data access controls are addressed for the affected surface.
- Security claims are backed by code, configuration, and tests—not by this specification alone.

## Common Rationalizations to Avoid

| Rationalization | Response |
|---|---|
| “Only the desktop UI calls this endpoint.” | Enforce authorization in the backend; clients are not a security boundary. |
| “Everyone on the restaurant LAN is trusted.” | The specification requires device authorization and encrypted connections. |
| “These roles are fixed, so hard-coding them is fine.” | The listed roles are initial examples and must remain configurable. |
| “A successful login is enough for the whole session.” | Expiry, refresh, logout, revocation, and active-session management are required lifecycle controls. |

## Red Flags

- Permission checks exist only in React/Tauri UI code.
- A role name is treated as an unchangeable permission bundle.
- Tokens, passwords, PINs, personal data, or stack traces appear in logs or responses.
- Device authorization or session revocation is bypassed for convenience.
