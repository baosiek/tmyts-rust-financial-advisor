use async_trait::async_trait;

use crate::{Allocation, Portfolio, PortfolioError, Transaction};

/// Reads a user's portfolios, transactions and targets. Always scoped to one
/// user: the caller decides which user from who is logged in, never from what
/// a model asked for.
#[async_trait]
pub trait HoldingsRepository: Send + Sync {
    /// The user's portfolios: the active one first, then newest first.
    async fn portfolios(&self, user_id: i32) -> Result<Vec<Portfolio>, PortfolioError>;

    /// The portfolio's executed transactions, oldest first.
    async fn transactions(
        &self,
        user_id: i32,
        portfolio_id: i32,
    ) -> Result<Vec<Transaction>, PortfolioError>;

    /// The portfolio's current targets: its allocations of the latest `execution_date`.
    async fn latest_allocations(
        &self,
        user_id: i32,
        portfolio_id: i32,
    ) -> Result<Vec<Allocation>, PortfolioError>;
}
