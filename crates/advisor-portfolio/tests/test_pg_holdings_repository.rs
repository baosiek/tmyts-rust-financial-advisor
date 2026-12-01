//! Against the real trading database. Ignored by default; run with
//!   POSTGRES_PASSWORD=... cargo test -p advisor-portfolio -- --ignored
//! Uses the [postgres] values of config/advisor.toml through these env vars:
//! TEST_PG_HOST, TEST_PG_PORT, TEST_PG_DATABASE, TEST_PG_USER, TEST_USER_ID,
//! TEST_WEIGHT_UNIT (percent or fraction).

use std::time::Duration;

use advisor_core::{HealthCheck, Secret};
use advisor_market_data::{PostgresConfig, connect_lazy};
use advisor_portfolio::{
    HoldingsRepository, PgHoldingsRepository, WeightUnit, build_portfolio_view,
};

fn env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

fn repository() -> (PgHoldingsRepository, i32) {
    let user_id: i32 = env("TEST_USER_ID", "1").parse().unwrap();
    let pool = connect_lazy(&PostgresConfig {
        host: env("TEST_PG_HOST", "localhost"),
        port: env("TEST_PG_PORT", "5433").parse().unwrap(),
        database: env("TEST_PG_DATABASE", "TMYTS_DB"),
        username: env("TEST_PG_USER", "tmyts_agent"),
        password: Secret::new(std::env::var("POSTGRES_PASSWORD").expect("POSTGRES_PASSWORD")),
        max_connections: 2,
        acquire_timeout: Duration::from_secs(5),
    });
    (PgHoldingsRepository::new(pool, user_id), user_id)
}

#[tokio::test]
#[ignore = "needs the real database"]
async fn reads_portfolios_and_trades() {
    let (repository, user_id) = repository();

    println!("{}", repository.check().await.unwrap());
    let portfolios = repository.portfolios(user_id).await.unwrap();
    println!("{portfolios:#?}");

    let unit = match env("TEST_WEIGHT_UNIT", "percent").as_str() {
        "fraction" => WeightUnit::Fraction,
        _ => WeightUnit::Percent,
    };
    for portfolio in portfolios.iter().take(2) {
        let transactions = repository
            .transactions(user_id, portfolio.portfolio_id)
            .await
            .unwrap();
        let allocations = repository
            .latest_allocations(user_id, portfolio.portfolio_id)
            .await
            .unwrap();
        let view = build_portfolio_view(&transactions, &allocations, unit, false);
        println!(
            "{}: {} transactions, {} targets (from {:?}), {} open positions, totals {:#?}",
            portfolio.portfolio_name,
            transactions.len(),
            allocations.len(),
            view.allocation_date,
            view.open_positions,
            view.totals
        );
    }
}
