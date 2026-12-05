//! Request payloads accepted by the order routes. Shapes are unchanged by the
//! split: every field keeps its name, optionality and `decimal_string` codec.

use rust_decimal::Decimal;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize)]
pub(super) struct ListQuery {
    #[serde(default)]
    pub(super) page: Option<i64>,
    #[serde(default)]
    pub(super) page_size: Option<i64>,
    #[serde(default)]
    pub(super) status: Option<String>,
    #[serde(default)]
    pub(super) table_id: Option<Uuid>,
    #[serde(default)]
    pub(super) source: Option<String>,
    #[serde(default)]
    pub(super) mine: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct CreateOrderBody {
    #[serde(default)]
    pub(super) order_type: Option<String>, // dine_in | takeaway
    #[serde(default)]
    pub(super) table_id: Option<Uuid>,
    #[serde(default)]
    pub(super) guest_count: Option<i32>,
    #[serde(default)]
    pub(super) notes: Option<String>,
    #[serde(default)]
    pub(super) items: Vec<NewItemInput>,
}

#[derive(Deserialize)]
pub struct NewItemInput {
    pub product_id: Uuid,
    pub quantity: i32,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub modifier_ids: Vec<Uuid>,
    #[serde(default, with = "crate::money::decimal_string")]
    pub line_discount: Decimal,
}

#[derive(Deserialize)]
pub(super) struct UpdateItemBody {
    #[serde(default)]
    pub(super) quantity: Option<i32>,
    #[serde(default)]
    pub(super) notes: Option<String>,
    #[serde(default)]
    pub(super) expected_version: Option<i32>,
}

#[derive(Deserialize)]
pub(super) struct TransitionBody {
    #[serde(default)]
    pub(super) reason: Option<String>,
    #[serde(default)]
    pub(super) expected_version: Option<i32>,
}

#[derive(Deserialize)]
pub(super) struct TransferBody {
    pub(super) to_table_id: Uuid,
    #[serde(default)]
    pub(super) expected_version: Option<i32>,
}

#[derive(Deserialize)]
pub(super) struct SplitBody {
    pub(super) items: Vec<SplitItemInput>,
    #[serde(default)]
    pub(super) to_table_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct SplitItemInput {
    pub(super) order_item_id: Uuid,
    pub(super) quantity: i32,
}

#[derive(Deserialize)]
pub(super) struct MergeBody {
    pub(super) source_order_id: Uuid,
}

#[derive(Deserialize)]
pub(super) struct DiscountBody {
    /// percentage | fixed_amount
    pub(super) discount_type: String,
    #[serde(with = "crate::money::decimal_string")]
    pub(super) value: Decimal,
    #[serde(default)]
    pub(super) name: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct AddItemsBody {
    pub(super) items: Vec<NewItemInput>,
    #[serde(default)]
    pub(super) expected_version: Option<i32>,
}

#[derive(Deserialize)]
pub(super) struct NoteBody {
    pub(super) note: String,
}
