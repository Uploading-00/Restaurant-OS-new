//! Exact decimal money helpers (financial-integrity skill):
//! - PostgreSQL NUMERIC storage; never FLOAT.
//! - JSON transport as strings to keep precision end-to-end.

use rust_decimal::Decimal;
use serde::{Deserialize, Deserializer, Serializer};

/// Serde helper: serialize Decimal as string; accept only strings on input.
/// JSON numbers go through f64 and silently lose precision past ~15-17
/// significant digits, so they are rejected (financial-integrity skill).
pub mod decimal_string {
    use super::*;

    pub fn serialize<S: Serializer>(v: &Decimal, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&v.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Decimal, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        match v {
            serde_json::Value::String(s) => s.parse::<Decimal>().map_err(serde::de::Error::custom),
            serde_json::Value::Number(_) => Err(serde::de::Error::custom(
                "money amounts must be JSON strings to preserve exact precision (send \"12.50\", not 12.50)",
            )),
            _ => Err(serde::de::Error::custom("expected numeric string")),
        }
    }
}

/// Optional variant of [`decimal_string`].
pub mod decimal_string_opt {
    use super::*;

    pub fn serialize<S: Serializer>(v: &Option<Decimal>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(d) => s.serialize_str(&d.to_string()),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Decimal>, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        match v {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::String(s) => s
                .parse::<Decimal>()
                .map(Some)
                .map_err(serde::de::Error::custom),
            serde_json::Value::Number(_) => Err(serde::de::Error::custom(
                "money amounts must be JSON strings to preserve exact precision (send \"12.50\", not 12.50)",
            )),
            _ => Err(serde::de::Error::custom("expected numeric string")),
        }
    }
}

/// Parse a monetary string strictly; rejects empties and NaN-style values.
pub fn parse_amount(s: &str) -> Result<Decimal, String> {
    s.parse::<Decimal>()
        .map_err(|_| format!("invalid amount: {s:?}"))
}

/// Round to two decimals using half-up (away from zero) — the standard
/// expectation for retail money; avoids banker's-rounding surprises.
pub fn round2(d: Decimal) -> Decimal {
    d.round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
}

/// Total of one order line: `(unit price + modifiers) × quantity`, rounded
/// half-up to two decimals. Splitting a line and shrinking the source line go
/// through the same helper so a moved quantity keeps the same unit economics.
pub fn line_total(unit_price: Decimal, modifiers_sum: Decimal, quantity: i32) -> Decimal {
    round2((unit_price + modifiers_sum) * Decimal::from(quantity))
}

/// How an order's taxable base breaks down into tax and total.
///
/// `tax_inclusive` means `net` is the customer-facing price and the tax is
/// carved out of it; otherwise the tax is added on top. Both models keep the
/// database constraint `total = net_total + tax_total`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaxBreakdown {
    pub tax_total: Decimal,
    pub net_total: Decimal,
    pub total: Decimal,
}

pub fn tax_breakdown(net: Decimal, tax_rate: Decimal, tax_inclusive: bool) -> TaxBreakdown {
    if tax_inclusive {
        let tax_total = round2(net * tax_rate / (Decimal::ONE + tax_rate));
        TaxBreakdown {
            tax_total,
            net_total: net - tax_total,
            total: net,
        }
    } else {
        let tax_total = round2(net * tax_rate);
        TaxBreakdown {
            tax_total,
            net_total: net,
            total: net + tax_total,
        }
    }
}

/// Outstanding balance on an order: what a payment may still cover, and what a
/// full refund returns. Negative means the figures are inconsistent (a refund
/// larger than what was actually paid).
pub fn outstanding(total: Decimal, paid: Decimal) -> Decimal {
    total - paid
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn parses_and_rounds() {
        assert_eq!(parse_amount("12.345").unwrap().to_string(), "12.345");
        assert_eq!(round2(parse_amount("12.345").unwrap()).to_string(), "12.35");
        assert!(parse_amount("").is_err());
        assert!(parse_amount("abc").is_err());
    }

    #[test]
    fn decimal_json_roundtrip() {
        #[derive(Serialize, Deserialize)]
        struct M {
            #[serde(with = "decimal_string")]
            amount: Decimal,
        }
        let m = M {
            amount: Decimal::new(12345, 2),
        };
        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(json, r#"{"amount":"123.45"}"#);
        let back: M = serde_json::from_str(&json).unwrap();
        assert_eq!(back.amount, Decimal::new(12345, 2));
    }

    #[test]
    fn rejects_json_numbers() {
        #[derive(Deserialize)]
        struct M {
            #[serde(with = "decimal_string")]
            amount: Decimal,
        }
        // A JSON number would be parsed as f64 and can silently lose
        // precision; the deserializer must refuse it.
        assert!(serde_json::from_str::<M>(r#"{"amount":123.45}"#).is_err());
        let ok: M = serde_json::from_str(r#"{"amount":"123.45"}"#).unwrap();
        assert_eq!(ok.amount.to_string(), "123.45");
    }

    #[test]
    fn breakdown_and_line_totals() {
        let t = tax_breakdown(Decimal::new(10000, 2), Decimal::new(15, 2), false);
        assert_eq!(t.tax_total, Decimal::new(1500, 2));
        assert_eq!(t.total, Decimal::new(11500, 2));

        let inc = tax_breakdown(Decimal::new(11500, 2), Decimal::new(15, 2), true);
        assert_eq!(inc.total, Decimal::new(11500, 2));
        assert_eq!(inc.total, inc.net_total + inc.tax_total);

        assert_eq!(
            line_total(Decimal::new(250, 2), Decimal::new(50, 2), 3),
            Decimal::new(900, 2)
        );
        assert_eq!(
            outstanding(Decimal::new(100, 2), Decimal::new(30, 2)),
            Decimal::new(70, 2)
        );
    }

    #[test]
    fn optional_accepts_null_rejects_numbers() {
        #[derive(Deserialize)]
        struct M {
            #[serde(with = "decimal_string_opt", default)]
            amount: Option<Decimal>,
        }
        let m: M = serde_json::from_str(r#"{"amount":null}"#).unwrap();
        assert_eq!(m.amount, None);
        assert!(serde_json::from_str::<M>(r#"{"amount":1.5}"#).is_err());
    }
}
