//! Reporting surface — one module tree for every read-only report.
//!
//! Grouped by *what the owner is looking at*, not by when it was written:
//! - [`sales`] — dashboard overview: KPIs, trends, top items, category mix.
//! - [`center`] — period reports center + CSV/XLSX export.
//! - [`financial`] — X/Z close reports (D-13 window aggregation).
//!
//! All three are aggregation-only and server-computed from authoritative
//! tables (financial-integrity skill). This file is a pure re-grouping of the
//! former top-level `reports`, `reports_center` and `finreports` modules:
//! routes, handlers and SQL are unchanged.

pub mod center;
pub mod financial;
pub mod sales;
pub mod wire;
