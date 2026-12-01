use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use crate::{Allocation, Transaction, TransactionType};

/// Decimal places of computed amounts and ratios in the output.
const DP: u32 = 4;

/// How `portfolio_allocations.weight_pct` is stored. Set in the settings
/// (`[portfolio] target_weight_unit`), so the output always speaks percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeightUnit {
    /// 12.5 means 12.5 %.
    Percent,
    /// 0.125 means 12.5 %.
    Fraction,
}

impl WeightUnit {
    fn to_percent(self, value: Decimal) -> Decimal {
        match self {
            WeightUnit::Percent => value,
            WeightUnit::Fraction => value * Decimal::ONE_HUNDRED,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PositionSide {
    Long,
    Short,
    Flat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PositionStatus {
    /// Holds a non-zero quantity.
    Open,
    /// Traded, but bought and sold back to zero.
    Closed,
    /// In the target allocation, but no trade yet.
    NotOpened,
}

/// The strategy's target for one asset (latest allocation).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TargetView {
    /// LONG or SHORT.
    pub direction: String,
    /// Target share of the portfolio, in percent.
    pub weight_pct: Decimal,
    pub capital_target_usd: Decimal,
    pub consensus_score: Decimal,
    pub historical_volatility: Decimal,
    pub drift_filter_posture: String,
    pub primary_sector_drivers: String,
    /// The adjusted close the allocation was computed with.
    pub allocation_price: Option<Decimal>,
}

/// One asset of the portfolio: what was executed next to what was targeted.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PositionView {
    pub ticker: String,
    pub venue: String,
    pub asset_name: String,
    pub status: PositionStatus,
    pub side: PositionSide,
    /// Currency of the trades (of the latest one, if they differ).
    pub currency: Option<String>,
    /// Bought minus sold; negative for a short.
    pub net_quantity: Decimal,
    /// Average price of the trades that opened the current side (buys for a
    /// long, sells for a short), without commissions.
    pub average_entry_price: Option<Decimal>,
    pub trades: usize,
    pub commissions: Decimal,
    pub first_trade: Option<DateTime<Utc>>,
    pub last_trade: Option<DateTime<Utc>>,
    pub last_close: Option<Decimal>,
    pub last_close_date: Option<NaiveDate>,
    /// `net_quantity × last_close`, in `currency`; negative for a short.
    pub market_value: Option<Decimal>,
    /// `net_quantity × (last_close − average_entry_price)`: gains when the
    /// price rose for a long, or fell for a short. Commissions not included.
    pub unrealized_pnl: Option<Decimal>,
    pub unrealized_pnl_pct: Option<Decimal>,
    /// Share of the portfolio's gross exposure, in percent. Only when all open
    /// positions are priced and in one currency (no exchange rates here).
    pub exposure_pct: Option<Decimal>,
    pub target: Option<TargetView>,
    /// `exposure_pct − target.weight_pct`: positive means above target.
    pub weight_drift_pct: Option<Decimal>,
    /// Whether the open side matches the target direction.
    pub direction_matches_target: Option<bool>,
}

/// Totals of the positions and cash flows in one currency.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CurrencyTotals {
    pub currency: String,
    /// Longs minus shorts. `None` if an open position has no price.
    pub net_market_value: Option<Decimal>,
    /// Absolute values added up: what is at risk on both sides.
    pub gross_exposure: Option<Decimal>,
    pub unrealized_pnl: Option<Decimal>,
    pub commissions: Decimal,
    pub deposits: Decimal,
    pub withdrawals: Decimal,
}

/// A portfolio's positions next to its targets.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PortfolioView {
    /// `execution_date` of the targets used; `None` without allocations.
    pub allocation_date: Option<NaiveDate>,
    pub positions: Vec<PositionView>,
    pub totals: Vec<CurrencyTotals>,
    pub open_positions: usize,
    /// Targets without any trade yet.
    pub targets_not_opened: usize,
    /// Open positions that are not in the targets.
    pub open_without_target: usize,
    /// Open positions whose asset has no price in `assets_price_history`.
    pub positions_without_price: usize,
    /// Sum of the target weights, in percent.
    pub target_weight_total_pct: Decimal,
}

/// Builds the view of one portfolio from its transactions and its latest
/// allocations. Closed positions are left out unless `include_closed`.
///
/// The entry price is the quantity-weighted average of the trades on the side
/// of the current position: a summary for questions such as "what is my gain on
/// AAPL?", not tax-lot accounting.
pub fn build_portfolio_view(
    transactions: &[Transaction],
    allocations: &[Allocation],
    weight_unit: WeightUnit,
    include_closed: bool,
) -> PortfolioView {
    // Per asset: its trades and its target. BTreeMap keeps a stable order.
    let mut assets: BTreeMap<i32, (Vec<&Transaction>, Option<&Allocation>)> = BTreeMap::new();
    let mut totals: BTreeMap<String, CurrencyTotals> = BTreeMap::new();

    for transaction in transactions {
        match transaction.kind() {
            Some(TransactionType::Buy | TransactionType::Sell) => {
                assets
                    .entry(transaction.asset_id)
                    .or_default()
                    .0
                    .push(transaction);
            }
            Some(TransactionType::Deposit) => {
                currency_totals(&mut totals, &transaction.currency).deposits +=
                    transaction.total_amount.abs();
            }
            Some(TransactionType::Withdrawal) => {
                currency_totals(&mut totals, &transaction.currency).withdrawals +=
                    transaction.total_amount.abs();
            }
            None => {}
        }
    }
    for allocation in allocations {
        assets.entry(allocation.asset_id).or_default().1 = Some(allocation);
    }

    let mut positions: Vec<PositionView> = assets
        .into_values()
        .map(|(trades, target)| position(&trades, target, weight_unit))
        .filter(|p| include_closed || p.status != PositionStatus::Closed)
        .collect();
    positions.sort_by(|a, b| (&a.ticker, &a.venue).cmp(&(&b.ticker, &b.venue)));

    // Totals per currency: amounts in different currencies are never added up.
    for position in positions.iter().filter(|p| p.trades > 0) {
        let Some(currency) = &position.currency else {
            continue;
        };
        let entry = currency_totals(&mut totals, currency);
        entry.commissions += position.commissions;
        if position.status != PositionStatus::Open {
            continue;
        }
        match (position.market_value, position.unrealized_pnl) {
            (Some(value), pnl) => {
                entry.net_market_value = entry.net_market_value.map(|v| v + value);
                entry.gross_exposure = entry.gross_exposure.map(|v| v + value.abs());
                entry.unrealized_pnl = match (entry.unrealized_pnl, pnl) {
                    (Some(total), Some(pnl)) => Some(total + pnl),
                    _ => None,
                };
            }
            // A missing price makes the totals unknown rather than smaller.
            (None, _) => {
                entry.net_market_value = None;
                entry.gross_exposure = None;
                entry.unrealized_pnl = None;
            }
        }
    }

    let open: Vec<&PositionView> = positions
        .iter()
        .filter(|p| p.status == PositionStatus::Open)
        .collect();
    let positions_without_price = open.iter().filter(|p| p.market_value.is_none()).count();
    let open_positions = open.len();
    let open_without_target = open.iter().filter(|p| p.target.is_none()).count();
    let currencies: Vec<&String> = open.iter().filter_map(|p| p.currency.as_ref()).collect();
    let single_currency = currencies.windows(2).all(|w| w[0] == w[1]);
    let gross: Decimal = open
        .iter()
        .filter_map(|p| p.market_value)
        .map(|v| v.abs())
        .sum();

    if positions_without_price == 0 && single_currency && !gross.is_zero() {
        for position in &mut positions {
            if position.status != PositionStatus::Open {
                continue;
            }
            position.exposure_pct = position
                .market_value
                .map(|value| round(value.abs() / gross * Decimal::ONE_HUNDRED));
            position.weight_drift_pct = match (position.exposure_pct, &position.target) {
                (Some(actual), Some(target)) => Some(round(actual - target.weight_pct)),
                _ => None,
            };
        }
    }

    PortfolioView {
        allocation_date: allocations.iter().map(|a| a.execution_date).max(),
        targets_not_opened: positions
            .iter()
            .filter(|p| p.status == PositionStatus::NotOpened)
            .count(),
        target_weight_total_pct: round(
            allocations
                .iter()
                .map(|a| weight_unit.to_percent(a.weight_pct))
                .sum(),
        ),
        positions,
        totals: totals
            .into_values()
            .map(|mut t| {
                t.commissions = t.commissions.normalize();
                t.deposits = t.deposits.normalize();
                t.withdrawals = t.withdrawals.normalize();
                t
            })
            .collect(),
        open_positions,
        open_without_target,
        positions_without_price,
    }
}

fn currency_totals<'a>(
    totals: &'a mut BTreeMap<String, CurrencyTotals>,
    currency: &str,
) -> &'a mut CurrencyTotals {
    totals
        .entry(currency.to_string())
        .or_insert_with(|| CurrencyTotals {
            currency: currency.to_string(),
            net_market_value: Some(Decimal::ZERO),
            gross_exposure: Some(Decimal::ZERO),
            unrealized_pnl: Some(Decimal::ZERO),
            commissions: Decimal::ZERO,
            deposits: Decimal::ZERO,
            withdrawals: Decimal::ZERO,
        })
}

fn position(
    trades: &[&Transaction],
    allocation: Option<&Allocation>,
    weight_unit: WeightUnit,
) -> PositionView {
    // BUY adds, SELL subtracts; the stored sign of `quantity` is ignored.
    let signed = |t: &Transaction| match t.kind() {
        Some(TransactionType::Sell) => -t.quantity.abs(),
        _ => t.quantity.abs(),
    };
    let net_quantity: Decimal = trades.iter().map(|t| signed(t)).sum();
    let side = if net_quantity > Decimal::ZERO {
        PositionSide::Long
    } else if net_quantity < Decimal::ZERO {
        PositionSide::Short
    } else {
        PositionSide::Flat
    };
    let status = match (trades.is_empty(), side) {
        (true, _) => PositionStatus::NotOpened,
        (false, PositionSide::Flat) => PositionStatus::Closed,
        (false, _) => PositionStatus::Open,
    };

    // Trades that opened the current side: buys for a long, sells for a short.
    let (quantity, cost) = trades
        .iter()
        .filter(|t| match side {
            PositionSide::Long => signed(t) > Decimal::ZERO,
            PositionSide::Short => signed(t) < Decimal::ZERO,
            PositionSide::Flat => false,
        })
        .fold((Decimal::ZERO, Decimal::ZERO), |(q, c), t| {
            let units = t.quantity.abs();
            (q + units, c + units * t.price_per_unit)
        });
    let average_entry_price = (!quantity.is_zero()).then(|| round(cost / quantity));

    // Names and latest close: from a trade, or from the allocation if none yet.
    let first = trades.first();
    let (ticker, venue, asset_name) = match (first, allocation) {
        (Some(t), _) => (t.ticker.clone(), t.venue.clone(), t.asset_name.clone()),
        (None, Some(a)) => (a.ticker.clone(), a.venue.clone(), a.asset_name.clone()),
        (None, None) => Default::default(),
    };
    let last_close = first
        .and_then(|t| t.last_close)
        .or_else(|| allocation.and_then(|a| a.last_close));
    let last_close_date = first
        .and_then(|t| t.last_close_date)
        .or_else(|| allocation.and_then(|a| a.last_close_date));

    let open = status == PositionStatus::Open;
    let market_value = last_close
        .filter(|_| open)
        .map(|close| round(net_quantity * close));
    let unrealized_pnl = match (last_close, average_entry_price) {
        (Some(close), Some(entry)) if open => Some(round(net_quantity * (close - entry))),
        _ => None,
    };
    let unrealized_pnl_pct = match (unrealized_pnl, average_entry_price) {
        (Some(pnl), Some(entry)) if !entry.is_zero() => Some(round(
            pnl / (net_quantity.abs() * entry) * Decimal::ONE_HUNDRED,
        )),
        _ => None,
    };

    let target = allocation.map(|a| TargetView {
        direction: a.direction.trim().to_ascii_uppercase(),
        weight_pct: round(weight_unit.to_percent(a.weight_pct)),
        capital_target_usd: a.capital_target_usd.normalize(),
        consensus_score: a.consensus_score.normalize(),
        historical_volatility: a.historical_volatility.normalize(),
        drift_filter_posture: a.drift_filter_posture.clone(),
        primary_sector_drivers: a.primary_sector_drivers.clone(),
        allocation_price: a.allocation_price.map(|price| price.normalize()),
    });
    let direction_matches_target = match (&target, side) {
        (Some(target), PositionSide::Long) if open => Some(target.direction == "LONG"),
        (Some(target), PositionSide::Short) if open => Some(target.direction == "SHORT"),
        _ => None,
    };

    PositionView {
        ticker,
        venue,
        asset_name,
        status,
        side,
        currency: trades.last().map(|t| t.currency.clone()),
        net_quantity: net_quantity.normalize(),
        average_entry_price,
        trades: trades.len(),
        commissions: trades
            .iter()
            .map(|t| t.commission)
            .sum::<Decimal>()
            .normalize(),
        first_trade: trades.first().map(|t| t.transaction_date),
        last_trade: trades.last().map(|t| t.transaction_date),
        last_close,
        last_close_date,
        market_value,
        unrealized_pnl,
        unrealized_pnl_pct,
        exposure_pct: None,
        target,
        weight_drift_pct: None,
        direction_matches_target,
    }
}

fn round(value: Decimal) -> Decimal {
    value
        .round_dp_with_strategy(DP, RoundingStrategy::MidpointNearestEven)
        .normalize()
}
