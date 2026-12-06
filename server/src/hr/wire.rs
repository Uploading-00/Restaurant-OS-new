//! HR wire types, exported to `packages/types/src/generated/` by ts-rs:
//! employee records and customer profiles as the hr routes serialize them.
//!
//! No money and no closed value sets here — every column is plain text, a
//! boolean or a timestamp, so the generated shapes are the hand-written ones.

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

/// An employee as `GET /employees` lists it and as create/update return it.
/// `username` comes from the linked login account when one exists.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Employee {
    pub id: Uuid,
    #[ts(type = "number")]
    pub employee_number: i64,
    pub full_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub position: Option<String>,
    pub hire_date: Option<NaiveDate>,
    pub user_id: Option<Uuid>,
    pub username: Option<String>,
    pub notes: Option<String>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

/// A customer profile (basic record only — loyalty points are out of scope).
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Customer {
    pub id: Uuid,
    pub full_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub notes: Option<String>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}
