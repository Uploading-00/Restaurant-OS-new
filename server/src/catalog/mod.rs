//! Catalog tree — everything that describes *what the restaurant sells* and
//! *what it has in stock*.
//!
//! - [`products`] — categories, products, modifiers, price/tax data.
//! - [`tables`] — dining tables and sections, with their status history.
//! - [`inventory`] — ingredients, recipes, warehouse levels, stock movements.
//! - [`purchasing`] — suppliers, purchase orders, receiving into stock.
//!
//! This is a pure re-grouping of the former top-level `products`, `tables`,
//! `inventory` and `purchasing` modules: routes, handlers, SQL and permissions
//! are unchanged, and the old crate paths stay available as re-exports in
//! `lib.rs`.

mod dto;

pub mod inventory;
pub mod products;
pub mod purchasing;
pub mod purchasing_wire;
pub mod tables;
