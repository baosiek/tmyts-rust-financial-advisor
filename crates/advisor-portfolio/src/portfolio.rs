use chrono::{DateTime, Utc};
use serde::Serialize;

/// One row of `public.portfolios`. The strategy is weekly: each week gets a new
/// portfolio, and the current week's is the active one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct Portfolio {
    pub portfolio_id: i32,
    pub portfolio_name: String,
    pub description: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
    /// At most one portfolio is active (a unique index guarantees it).
    pub is_active: bool,
}
