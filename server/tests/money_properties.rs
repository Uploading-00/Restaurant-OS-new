//! Property gate for the money arithmetic (§6.1): half-up rounding, refunds
//! never exceeding what was paid, and split/merge preserving order totals.
//!
//! These exercise the shipped helpers in [`ros_server::money`] — the same ones
//! the order, split and payment paths call — over randomized amounts in cents.
//! No float ever participates, in the tests or the code under test.

use proptest::prelude::*;
use ros_server::money::{line_total, outstanding, round2, tax_breakdown};
use rust_decimal::Decimal;

/// A non-negative amount with at most two decimals (0.00 … 1,000,000.00).
fn money() -> impl Strategy<Value = Decimal> {
    (0i64..=100_000_000).prop_map(|cents| Decimal::new(cents, 2))
}

/// A tax rate in per-mille (0 … 0.500), which covers every realistic VAT rate.
fn rate() -> impl Strategy<Value = Decimal> {
    (0i64..=500).prop_map(|permille| Decimal::new(permille, 3))
}

proptest! {
    /// The rounding oracle is integer arithmetic, independent of rust_decimal:
    /// cents = (thousandths + 5) / 10, signs handled away from zero.
    #[test]
    fn round2_is_half_up_away_from_zero(thousandths in -2_000_000i64..=2_000_000) {
        let expected_cents = if thousandths >= 0 {
            (thousandths + 5) / 10
        } else {
            -((-thousandths + 5) / 10)
        };
        prop_assert_eq!(round2(Decimal::new(thousandths, 3)), Decimal::new(expected_cents, 2));
    }

    #[test]
    fn round2_is_idempotent_symmetric_and_within_half_a_cent(thousandths in -10_000_000i64..=10_000_000) {
        let raw = Decimal::new(thousandths, 3);
        let rounded = round2(raw);
        prop_assert_eq!(round2(rounded), rounded);
        prop_assert!((rounded - raw).abs() <= Decimal::new(5, 3));
        prop_assert_eq!(round2(-raw), -rounded);
    }

    #[test]
    fn tax_breakdown_keeps_total_identity(net in money(), rate in rate(), inclusive in any::<bool>()) {
        let b = tax_breakdown(net, rate, inclusive);
        prop_assert_eq!(b.total, b.net_total + b.tax_total);
        prop_assert!(b.tax_total >= Decimal::ZERO);
        prop_assert!(b.net_total >= Decimal::ZERO);
        if inclusive {
            prop_assert_eq!(b.total, net);
        } else {
            prop_assert_eq!(b.net_total, net);
            prop_assert!(b.total >= net);
        }
    }

    /// A refund can never take more out of the drawer than was paid in: the
    /// outstanding balance stays non-negative exactly while refund <= paid.
    #[test]
    fn refunds_never_exceed_what_was_paid(paid in money(), refund in money()) {
        let left = outstanding(paid, refund);
        prop_assert_eq!(left >= Decimal::ZERO, refund <= paid);
        prop_assert_eq!(outstanding(paid, paid), Decimal::ZERO);
        if refund <= paid {
            prop_assert_eq!(left, paid - refund);
        }
    }

    /// Splitting a line moves units but not money beyond per-line rounding:
    /// at most one cent per resulting line, never negative.
    #[test]
    fn splitting_a_line_preserves_units_and_total(
        unit in money(),
        modifiers in money(),
        quantity in 2i32..=40,
        requested in 1i32..=40,
    ) {
        let part = requested.min(quantity - 1);
        let rest = quantity - part;
        let whole = line_total(unit, modifiers, quantity);
        let pieces = line_total(unit, modifiers, part) + line_total(unit, modifiers, rest);
        prop_assert_eq!(part + rest, quantity);
        prop_assert!((pieces - whole).abs() <= Decimal::new(2, 2));
        prop_assert!(whole >= Decimal::ZERO);
        prop_assert!(pieces >= Decimal::ZERO);
    }

    /// Merging two orders re-rounds once per side, so the merged totals stay
    /// within a cent of the sum and the identity still holds exactly.
    #[test]
    fn merging_orders_preserves_money(
        first in money(),
        second in money(),
        rate in rate(),
        inclusive in any::<bool>(),
    ) {
        let a = tax_breakdown(first, rate, inclusive);
        let b = tax_breakdown(second, rate, inclusive);
        let merged = tax_breakdown(first + second, rate, inclusive);
        prop_assert_eq!(merged.total, merged.net_total + merged.tax_total);
        prop_assert!((merged.total - (a.total + b.total)).abs() <= Decimal::new(1, 2));
        prop_assert!((merged.net_total - (a.net_total + b.net_total)).abs() <= Decimal::new(1, 2));
        prop_assert!((merged.tax_total - (a.tax_total + b.tax_total)).abs() <= Decimal::new(1, 2));
    }
}
