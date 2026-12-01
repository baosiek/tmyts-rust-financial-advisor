use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;

/// What a row of `portfolio_transactions` records (its CHECK constraint).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionType {
    Buy,
    Sell,
    Deposit,
    Withdrawal,
}

impl TransactionType {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_uppercase().as_str() {
            "BUY" => Some(Self::Buy),
            "SELL" => Some(Self::Sell),
            "DEPOSIT" => Some(Self::Deposit),
            "WITHDRAWAL" => Some(Self::Withdrawal),
            _ => None,
        }
    }
}

/// One row of `public.portfolio_transactions` (executed by the broker), joined
/// with its asset and the asset's latest close.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Transaction {
    pub portfolio_id: i32,
    pub asset_id: i32,
    pub ticker: String,
    pub venue: String,
    pub asset_name: String,
    /// BUY, SELL, DEPOSIT or WITHDRAWAL; see `kind()`.
    pub transaction_type: String,
    pub transaction_date: DateTime<Utc>,
    /// Units traded. The direction comes from `transaction_type`, so the sign
    /// stored here does not matter (its absolute value is used).
    pub quantity: Decimal,
    pub price_per_unit: Decimal,
    pub commission: Decimal,
    pub total_amount: Decimal,
    pub currency: String,
    /// The asset's latest close in `assets_price_history`, unadjusted.
    pub last_close: Option<Decimal>,
    pub last_close_date: Option<NaiveDate>,
}

impl Transaction {
    pub fn kind(&self) -> Option<TransactionType> {
        TransactionType::parse(&self.transaction_type)
    }
}
