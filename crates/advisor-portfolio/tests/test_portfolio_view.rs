//! Positions next to targets, computed from transactions and allocations: pure arithmetic.

use advisor_portfolio::{
    Allocation, PositionSide, PositionStatus, Transaction, WeightUnit, build_portfolio_view,
};
use chrono::{NaiveDate, TimeZone, Utc};
use rust_decimal::Decimal;
use rust_decimal::prelude::FromStr;

fn d(value: &str) -> Decimal {
    Decimal::from_str(value).unwrap()
}

fn asset_id(ticker: &str) -> i32 {
    ticker.bytes().map(i32::from).sum()
}

fn tx(
    kind: &str,
    ticker: &str,
    quantity: &str,
    price: &str,
    day: u32,
    close: Option<&str>,
) -> Transaction {
    Transaction {
        portfolio_id: 1,
        asset_id: asset_id(ticker),
        ticker: ticker.into(),
        venue: "NASDAQ".into(),
        asset_name: ticker.into(),
        transaction_type: kind.into(),
        transaction_date: Utc.with_ymd_and_hms(2026, 11, day, 15, 0, 0).unwrap(),
        quantity: d(quantity),
        price_per_unit: d(price),
        commission: d("1"),
        total_amount: d(quantity) * d(price),
        currency: "USD".into(),
        last_close: close.map(d),
        last_close_date: close.map(|_| NaiveDate::from_ymd_opt(2026, 11, 28).unwrap()),
    }
}

fn target(ticker: &str, direction: &str, weight_pct: &str) -> Allocation {
    Allocation {
        portfolio_id: 1,
        asset_id: asset_id(ticker),
        ticker: ticker.into(),
        venue: "NASDAQ".into(),
        asset_name: ticker.into(),
        execution_date: NaiveDate::from_ymd_opt(2026, 11, 23).unwrap(),
        direction: direction.into(),
        consensus_score: d("0.8"),
        historical_volatility: d("0.25"),
        weight_pct: d(weight_pct),
        capital_target_usd: d("5000"),
        drift_filter_posture: "hold".into(),
        primary_sector_drivers: "AI capex".into(),
        allocation_price: Some(d("100")),
        last_close: Some(d("120")),
        last_close_date: NaiveDate::from_ymd_opt(2026, 11, 28),
    }
}

#[test]
fn buys_and_a_partial_sell_make_a_long() {
    let txs = [
        tx("BUY", "AAPL", "10", "100", 23, Some("120")),
        tx("BUY", "AAPL", "10", "110", 24, Some("120")),
        // Stored as a negative number on purpose: the type decides the direction.
        tx("SELL", "AAPL", "-5", "115", 25, Some("120")),
    ];
    let view = build_portfolio_view(&txs, &[], WeightUnit::Percent, false);
    let p = &view.positions[0];

    assert_eq!(p.status, PositionStatus::Open);
    assert_eq!(p.side, PositionSide::Long);
    assert_eq!(p.net_quantity, d("15"));
    assert_eq!(p.average_entry_price, Some(d("105")), "buys only");
    assert_eq!(p.market_value, Some(d("1800")));
    assert_eq!(p.unrealized_pnl, Some(d("225")));
    assert_eq!(p.commissions, d("3"));
    assert_eq!(view.totals[0].commissions, d("3"));
}

#[test]
fn selling_without_holding_is_a_short() {
    let txs = [tx("SELL", "TSLA", "10", "200", 24, Some("180"))];
    let view = build_portfolio_view(&txs, &[], WeightUnit::Percent, false);
    let p = &view.positions[0];

    assert_eq!(p.side, PositionSide::Short);
    assert_eq!(p.net_quantity, d("-10"));
    assert_eq!(p.market_value, Some(d("-1800")));
    assert_eq!(
        p.unrealized_pnl,
        Some(d("200")),
        "a short gains when the price falls"
    );
    assert_eq!(p.unrealized_pnl_pct, Some(d("10")));
}

#[test]
fn deposits_and_withdrawals_are_cash_not_positions() {
    let txs = [
        tx("DEPOSIT", "CASH", "0", "0", 22, None),
        tx("WITHDRAWAL", "CASH", "0", "0", 26, None),
        tx("BUY", "AAPL", "1", "100", 23, Some("120")),
    ];
    let mut deposit = txs[0].clone();
    deposit.total_amount = d("10000");
    let mut withdrawal = txs[1].clone();
    withdrawal.total_amount = d("-2500");

    let view = build_portfolio_view(
        &[deposit, withdrawal, txs[2].clone()],
        &[],
        WeightUnit::Percent,
        false,
    );

    assert_eq!(view.positions.len(), 1);
    assert_eq!(view.totals[0].deposits, d("10000"));
    assert_eq!(view.totals[0].withdrawals, d("2500"));
}

#[test]
fn positions_are_compared_with_targets() {
    let txs = [
        tx("BUY", "AAPL", "30", "90", 23, Some("100")),
        tx("SELL", "TSLA", "5", "210", 23, Some("200")),
    ];
    let targets = [
        target("AAPL", "LONG", "60"),
        target("TSLA", "LONG", "30"),
        target("MSFT", "LONG", "10"),
    ];
    let view = build_portfolio_view(&txs, &targets, WeightUnit::Percent, false);

    assert_eq!(view.allocation_date, NaiveDate::from_ymd_opt(2026, 11, 23));
    assert_eq!(view.target_weight_total_pct, d("100"));
    // Gross exposure 3000 + 1000.
    let aapl = &view.positions[0];
    assert_eq!(aapl.exposure_pct, Some(d("75")));
    assert_eq!(aapl.weight_drift_pct, Some(d("15")));
    assert_eq!(aapl.direction_matches_target, Some(true));
    assert_eq!(
        aapl.target.as_ref().unwrap().primary_sector_drivers,
        "AI capex"
    );

    let msft = view.positions.iter().find(|p| p.ticker == "MSFT").unwrap();
    assert_eq!(msft.status, PositionStatus::NotOpened);
    assert_eq!(view.targets_not_opened, 1);

    let tsla = view.positions.iter().find(|p| p.ticker == "TSLA").unwrap();
    assert_eq!(
        tsla.direction_matches_target,
        Some(false),
        "short against a LONG target"
    );
}

#[test]
fn fraction_weights_are_shown_as_percent() {
    let view = build_portfolio_view(
        &[],
        &[target("AAPL", "LONG", "0.25")],
        WeightUnit::Fraction,
        false,
    );
    assert_eq!(
        view.positions[0].target.as_ref().unwrap().weight_pct,
        d("25")
    );
    assert_eq!(view.target_weight_total_pct, d("25"));
}

#[test]
fn closed_positions_are_left_out_unless_asked_for() {
    let txs = [
        tx("BUY", "AAPL", "10", "100", 23, Some("120")),
        tx("SELL", "AAPL", "10", "110", 24, Some("120")),
    ];
    assert!(
        build_portfolio_view(&txs, &[], WeightUnit::Percent, false)
            .positions
            .is_empty()
    );
    let all = build_portfolio_view(&txs, &[], WeightUnit::Percent, true);
    assert_eq!(all.positions[0].status, PositionStatus::Closed);
    assert_eq!(all.positions[0].market_value, None);
}

#[test]
fn missing_price_makes_totals_unknown_not_smaller() {
    let txs = [
        tx("BUY", "AAPL", "10", "100", 23, Some("120")),
        tx("BUY", "NEWCO", "10", "5", 23, None),
    ];
    let view = build_portfolio_view(&txs, &[], WeightUnit::Percent, false);

    assert_eq!(view.positions_without_price, 1);
    assert_eq!(view.totals[0].net_market_value, None);
    assert!(view.positions.iter().all(|p| p.exposure_pct.is_none()));
}

#[test]
fn currencies_are_never_added_together() {
    let usd = tx("BUY", "AAPL", "10", "100", 23, Some("120"));
    let mut cad = tx("BUY", "SHOP", "10", "50", 23, Some("60"));
    cad.currency = "CAD".into();

    let view = build_portfolio_view(&[usd, cad], &[], WeightUnit::Percent, false);

    assert_eq!(view.totals.len(), 2);
    let cad_totals = view.totals.iter().find(|t| t.currency == "CAD").unwrap();
    assert_eq!(cad_totals.net_market_value, Some(d("600")));
    // No exchange rates here, so no shares of a mixed-currency whole.
    assert!(view.positions.iter().all(|p| p.exposure_pct.is_none()));
}
