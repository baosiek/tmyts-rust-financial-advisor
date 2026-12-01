use chrono::NaiveDate;
use rust_decimal::Decimal;

/// One row of `public.portfolio_allocations`: the strategy's target for one
/// asset on one `execution_date`, joined with the asset and its latest close.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Allocation {
    pub portfolio_id: i32,
    pub asset_id: i32,
    pub ticker: String,
    pub venue: String,
    pub asset_name: String,
    pub execution_date: NaiveDate,
    /// LONG or SHORT.
    pub direction: String,
    pub consensus_score: Decimal,
    pub historical_volatility: Decimal,
    /// Target share of the portfolio, in the unit set by `[portfolio] target_weight_unit`.
    pub weight_pct: Decimal,
    pub capital_target_usd: Decimal,
    pub drift_filter_posture: String,
    pub primary_sector_drivers: String,
    /// The adjusted close the allocation was computed with.
    pub allocation_price: Option<Decimal>,
    pub last_close: Option<Decimal>,
    pub last_close_date: Option<NaiveDate>,
}
