//! get_holdings with an in-memory repository: portfolio choice, user scoping, output.

use std::sync::{Arc, Mutex};

use advisor_portfolio::{
    Allocation, HoldingsRepository, Portfolio, PortfolioError, Transaction, WeightUnit,
};
use advisor_tools::{HoldingsTool, Tool, ToolError, ToolRegistry};
use async_trait::async_trait;
use chrono::{NaiveDate, TimeZone, Utc};
use rust_decimal::Decimal;
use serde_json::{Value, json};

struct FakeHoldings {
    portfolios: Vec<Portfolio>,
    transactions: Vec<Transaction>,
    allocations: Vec<Allocation>,
    /// (user_id, portfolio_id) of every transactions() call.
    asked: Mutex<Vec<(i32, i32)>>,
}

#[async_trait]
impl HoldingsRepository for FakeHoldings {
    async fn portfolios(&self, _user_id: i32) -> Result<Vec<Portfolio>, PortfolioError> {
        Ok(self.portfolios.clone())
    }

    async fn transactions(
        &self,
        user_id: i32,
        portfolio_id: i32,
    ) -> Result<Vec<Transaction>, PortfolioError> {
        self.asked.lock().unwrap().push((user_id, portfolio_id));
        Ok(self
            .transactions
            .iter()
            .filter(|t| t.portfolio_id == portfolio_id)
            .cloned()
            .collect())
    }

    async fn latest_allocations(
        &self,
        _user_id: i32,
        portfolio_id: i32,
    ) -> Result<Vec<Allocation>, PortfolioError> {
        Ok(self
            .allocations
            .iter()
            .filter(|a| a.portfolio_id == portfolio_id)
            .cloned()
            .collect())
    }
}

fn portfolio(id: i32, name: &str, active: bool, day: u32) -> Portfolio {
    Portfolio {
        portfolio_id: id,
        portfolio_name: name.into(),
        description: None,
        created_at: Some(Utc.with_ymd_and_hms(2026, 11, day, 0, 0, 0).unwrap()),
        is_active: active,
    }
}

fn transaction(
    portfolio_id: i32,
    kind: &str,
    ticker: &str,
    asset_id: i32,
    quantity: i64,
) -> Transaction {
    Transaction {
        portfolio_id,
        asset_id,
        ticker: ticker.into(),
        venue: "NASDAQ".into(),
        asset_name: ticker.into(),
        transaction_type: kind.into(),
        transaction_date: Utc.with_ymd_and_hms(2026, 11, 24, 15, 0, 0).unwrap(),
        quantity: Decimal::from(quantity),
        price_per_unit: Decimal::from(100),
        commission: Decimal::ONE,
        total_amount: Decimal::from(quantity * 100),
        currency: "USD".into(),
        last_close: Some(Decimal::from(110)),
        last_close_date: NaiveDate::from_ymd_opt(2026, 11, 28),
    }
}

fn allocation(
    portfolio_id: i32,
    ticker: &str,
    asset_id: i32,
    direction: &str,
    weight: i64,
) -> Allocation {
    Allocation {
        portfolio_id,
        asset_id,
        ticker: ticker.into(),
        venue: "NASDAQ".into(),
        asset_name: ticker.into(),
        execution_date: NaiveDate::from_ymd_opt(2026, 11, 23).unwrap(),
        direction: direction.into(),
        consensus_score: Decimal::ONE,
        historical_volatility: Decimal::ONE,
        weight_pct: Decimal::from(weight),
        capital_target_usd: Decimal::from(5000),
        drift_filter_posture: "hold".into(),
        primary_sector_drivers: "semis".into(),
        allocation_price: None,
        last_close: Some(Decimal::from(110)),
        last_close_date: NaiveDate::from_ymd_opt(2026, 11, 28),
    }
}

/// Active "2026-W48", earlier "2026-W47" and "2026-W46" (repository order: active first).
fn fake() -> Arc<FakeHoldings> {
    Arc::new(FakeHoldings {
        portfolios: vec![
            portfolio(3, "2026-W48", true, 23),
            portfolio(2, "2026-W47", false, 16),
            portfolio(1, "2026-W46", false, 9),
        ],
        transactions: vec![
            transaction(3, "BUY", "AAPL", 1, 10),
            transaction(3, "SELL", "TSLA", 2, 4),
            transaction(2, "BUY", "MSFT", 3, 5),
        ],
        allocations: vec![
            allocation(3, "AAPL", 1, "LONG", 50),
            allocation(3, "TSLA", 2, "SHORT", 30),
            allocation(3, "NVDA", 4, "LONG", 20),
        ],
        asked: Mutex::new(Vec::new()),
    })
}

async fn call(repository: Arc<FakeHoldings>, input: Value) -> Result<Value, ToolError> {
    let mut registry = ToolRegistry::new();
    registry.register(HoldingsTool::new(repository, 1, 2, WeightUnit::Percent));
    let output = registry.call("get_holdings", input).await?;
    Ok(serde_json::from_str(&output).unwrap())
}

#[tokio::test]
async fn shows_the_active_portfolio_by_default() {
    let repository = fake();
    let output = call(repository.clone(), json!({})).await.unwrap();

    assert_eq!(output["portfolio_name"], "2026-W48");
    assert_eq!(output["is_active"], true);
    let view = &output["view"];
    assert_eq!(view["allocation_date"], "2026-11-23");
    let positions = view["positions"].as_array().unwrap();
    assert_eq!(positions.len(), 3, "two traded, one targeted only");
    let tsla = positions.iter().find(|p| p["ticker"] == "TSLA").unwrap();
    assert_eq!(tsla["side"], "short");
    assert_eq!(tsla["direction_matches_target"], true);
    let nvda = positions.iter().find(|p| p["ticker"] == "NVDA").unwrap();
    assert_eq!(nvda["status"], "not_opened");
    assert_eq!(nvda["target"]["primary_sector_drivers"], "semis");
    // Only the configured user, only the chosen portfolio.
    assert_eq!(*repository.asked.lock().unwrap(), vec![(1, 3)]);
}

#[tokio::test]
async fn earlier_week_by_name_case_insensitive() {
    let output = call(fake(), json!({ "portfolio": "2026-w47" }))
        .await
        .unwrap();
    assert_eq!(output["portfolio_name"], "2026-W47");
    assert_eq!(output["view"]["positions"][0]["ticker"], "MSFT");
    assert!(
        output["view"]["allocation_date"].is_null(),
        "no targets that week"
    );
}

#[tokio::test]
async fn lists_recent_other_portfolios_newest_first() {
    let output = call(fake(), json!({})).await.unwrap();
    let others = output["other_portfolios"].as_array().unwrap();
    assert_eq!(others.len(), 2, "limited to recent_portfolios");
    assert_eq!(others[0]["portfolio_name"], "2026-W47");
    assert_eq!(others[0]["created_at"], "2026-11-16");
}

#[tokio::test]
async fn unknown_name_lists_the_recent_ones() {
    let err = call(fake(), json!({ "portfolio": "nope" }))
        .await
        .unwrap_err();
    let message = err.to_string();
    assert!(matches!(err, ToolError::InvalidInput { .. }));
    assert!(
        message.contains("2026-W48") && message.contains("2026-W47"),
        "{message}"
    );
}

#[tokio::test]
async fn portfolio_without_trades_is_reported_as_empty() {
    let output = call(fake(), json!({ "portfolio": "2026-W46" }))
        .await
        .unwrap();
    assert!(output["portfolio"].is_null());
}

#[test]
fn user_is_not_part_of_the_input() {
    let schema = serde_json::to_value(schemars::schema_for!(advisor_tools::HoldingsInput)).unwrap();
    let properties = schema["properties"].as_object().unwrap();
    assert!(
        !properties.keys().any(|k| k.contains("user")),
        "{properties:?}"
    );
    assert_eq!(HoldingsTool::NAME, "get_holdings");
}
