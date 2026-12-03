---
name: restaurant-os-printing
description: Use when designing or changing Restaurant OS print routing, templates, queues, print-job state transitions, retries, or printer monitoring.
---

# Restaurant OS Printing

## Overview

Printing is a centralized, auditable service, not an incidental side effect of a screen. Keep print routing, job state, retries, and failures visible to authorized operators.

## When to Use

- Adding or changing receipt, kitchen, invoice, or other print documents
- Routing output by printer, department, kitchen station, document type, or product
- Changing print queues, retry behavior, remote printing, or printer health
- Diagnosing a print job or exposing print status in an application

## Job Lifecycle

Use the specified lifecycle:

`Created → Queued → Processing → Printed`

Alternative states include `Failed`, `Retrying`, and `Cancelled`. Keep transitions explicit and observable. The specification does not define retry limits, backoff, or printer discovery protocols; follow an existing implementation or obtain an approved decision rather than inventing guarantees.

Record the specified job details: printer ID, job ID, document type, creation time, processing time, retry count, error details, and responsible application.

## Service Responsibilities

- Keep printer registration and dispatch in the central print service.
- Support routing by department, kitchen station, document type, and product when configured.
- Keep templates configurable without bypassing server-side validation or access controls.
- Make queue state, failures, retries, and printer health visible through appropriate system interfaces.
- Preserve enough job history to diagnose failures and identify the originating application.
- Protect printed and logged data; only include information required by the document and authorized recipient.

## Workflow

1. Identify the document, originating application, destination rule, and data sensitivity.
2. Inspect existing printer registration, route, template, queue, and state-transition patterns.
3. Define success, failure, cancellation, duplicate submission, and retry behavior.
4. Persist job-state changes and logs consistently; do not report `Printed` before the printer confirms completion.
5. Add tests for routing, each relevant transition, failures, retries, cancellation, and duplicate submissions.

## Verification

- A job follows valid lifecycle transitions and does not become `Printed` on enqueue alone.
- The destination matches the configured printer route.
- Failure, retry, and cancellation are observable and auditable.
- Duplicate submissions do not silently create unintended duplicate documents.
- Job logs contain the required trace fields without leaking secrets or unnecessary personal data.

## Common Rationalizations to Avoid

| Rationalization | Response |
|---|---|
| “Queued means printed.” | Keep queued, processing, and printer-confirmed completion distinct. |
| “Retry forever; the printer may come back.” | Retry limits and backoff are unspecified; use an approved policy and expose persistent failure. |
| “The client knows the printer, so printing can bypass the server.” | The baseline calls for a centralized Print Server. |
| “A failed print can be ignored because the sale succeeded.” | Preserve the failure state and make recovery visible without duplicating the sale. |

## Red Flags

- A job is marked printed before successful processing.
- A retry creates a second payment or otherwise repeats the business transaction.
- Routing rules are hidden in client-specific UI code.
- Operators cannot see why a job failed or which application submitted it.
