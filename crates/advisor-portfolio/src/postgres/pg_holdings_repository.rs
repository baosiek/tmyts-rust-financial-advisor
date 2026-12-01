use advisor_core::{HealthCheck, HealthError};
use advisor_market_data::PgPool;
use async_trait::async_trait;

use crate::{Allocation, HoldingsRepository, Portfolio, PortfolioError, Transaction};

/// `HoldingsRepository` backed by `public.portfolios`,
/// `public.portfolio_transactions` and `public.portfolio_allocations`, each
/// joined with `public.assets` and the asset's latest close. Read-only: SELECTs only.
#[derive(Clone)]
pub struct PgHoldingsRepository {
    pool: PgPool,
    /// The user the health check looks at (the one the tool is scoped to).
    user_id: i32,
}

impl PgHoldingsRepository {
    pub fn new(pool: PgPool, user_id: i32) -> Self {
        Self { pool, user_id }
    }
}

/// The asset's latest row in assets_price_history. A macro rather than a const
/// so `concat!` can build each query as a `&'static str`: sqlx 0.9 refuses SQL
/// built at runtime (`format!`), which keeps injection out by construction.
macro_rules! latest_close_join {
    () => {
        " LEFT JOIN LATERAL (
            SELECT ph.price_close, ph.price_date
              FROM public.assets_price_history ph
             WHERE ph.asset_id = a.asset_id
             ORDER BY ph.price_date DESC
             LIMIT 1
          ) p ON true "
    };
}

#[async_trait]
impl HoldingsRepository for PgHoldingsRepository {
    async fn portfolios(&self, user_id: i32) -> Result<Vec<Portfolio>, PortfolioError> {
        let portfolios = sqlx::query_as::<_, Portfolio>(
            "SELECT portfolio_id, portfolio_name, description, created_at, is_active
               FROM public.portfolios
              WHERE user_id = $1
              ORDER BY is_active DESC, created_at DESC NULLS LAST, portfolio_id DESC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(portfolios)
    }

    async fn transactions(
        &self,
        user_id: i32,
        portfolio_id: i32,
    ) -> Result<Vec<Transaction>, PortfolioError> {
        const SQL: &str = concat!(
            "SELECT t.portfolio_id,
                    t.asset_id,
                    a.asset          AS ticker,
                    a.venue,
                    a.asset_name,
                    t.transaction_type,
                    t.transaction_date,
                    t.quantity,
                    t.price_per_unit,
                    t.commission,
                    t.total_amount,
                    t.currency,
                    p.price_close    AS last_close,
                    p.price_date     AS last_close_date
               FROM public.portfolio_transactions t
               JOIN public.assets a ON a.asset_id = t.asset_id",
            latest_close_join!(),
            "WHERE t.user_id = $1
                AND t.portfolio_id = $2
              ORDER BY t.transaction_date, t.transaction_id"
        );
        let transactions = sqlx::query_as::<_, Transaction>(SQL)
            .bind(user_id)
            .bind(portfolio_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(transactions)
    }

    async fn latest_allocations(
        &self,
        user_id: i32,
        portfolio_id: i32,
    ) -> Result<Vec<Allocation>, PortfolioError> {
        // portfolio_allocations has no user_id: the user is checked through portfolios.
        const SQL: &str = concat!(
            "SELECT al.portfolio_id,
                    al.asset_id,
                    a.asset            AS ticker,
                    a.venue,
                    a.asset_name,
                    al.execution_date,
                    al.direction,
                    al.consensus_score,
                    al.historical_volatility,
                    al.weight_pct,
                    al.capital_target_usd,
                    al.drift_filter_posture,
                    al.primary_sector_drivers,
                    al.adj_price_close AS allocation_price,
                    p.price_close      AS last_close,
                    p.price_date       AS last_close_date
               FROM public.portfolio_allocations al
               JOIN public.portfolios pf ON pf.portfolio_id = al.portfolio_id
               JOIN public.assets a ON a.asset_id = al.asset_id",
            latest_close_join!(),
            "WHERE pf.user_id = $1
                AND al.portfolio_id = $2
                AND al.execution_date = (
                    SELECT max(execution_date)
                      FROM public.portfolio_allocations
                     WHERE portfolio_id = $2)
              ORDER BY a.asset"
        );
        let allocations = sqlx::query_as::<_, Allocation>(SQL)
            .bind(user_id)
            .bind(portfolio_id)
            .fetch_all(&self.pool)
            .await?;
        Ok(allocations)
    }
}

/// Checks that the database user may read the portfolio tables (they need their
/// own GRANT) and reports what the configured user has.
#[async_trait]
impl HealthCheck for PgHoldingsRepository {
    fn service_name(&self) -> &'static str {
        "portfolios"
    }

    async fn check(&self) -> Result<String, HealthError> {
        let (portfolios, transactions, allocations): (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM public.portfolios WHERE user_id = $1),
                    (SELECT count(*) FROM public.portfolio_transactions WHERE user_id = $1),
                    (SELECT count(*)
                       FROM public.portfolio_allocations al
                       JOIN public.portfolios pf ON pf.portfolio_id = al.portfolio_id
                      WHERE pf.user_id = $1)",
        )
        .bind(self.user_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(format!(
            "user {}: {portfolios} portfolios, {transactions} transactions, {allocations} allocations",
            self.user_id
        ))
    }
}
