//! Employees & customers (Phase 7, spec 21.7).
//!
//! An employee is an HR record that MAY be linked to a login account; the
//! authentication identity stays in `users` and is never duplicated here.
//! Customers are a basic profile only — loyalty points are explicitly out of
//! scope (spec 24), so no balance/points field exists.
//!
//! Split by resource: `employees`, `customers` and the helpers both share in
//! `common`. The `hr::router()` surface and every route stay unchanged.

pub mod common;
pub mod customers;
pub mod employees;
pub mod wire;

use axum::routing::{get, patch};
use axum::Router;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/employees",
            get(employees::list_employees).post(employees::create_employee),
        )
        .route(
            "/employees/{id}",
            patch(employees::update_employee).delete(employees::delete_employee),
        )
        .route(
            "/customers",
            get(customers::list_customers).post(customers::create_customer),
        )
        .route(
            "/customers/{id}",
            get(customers::get_customer)
                .patch(customers::update_customer)
                .delete(customers::delete_customer),
        )
}
