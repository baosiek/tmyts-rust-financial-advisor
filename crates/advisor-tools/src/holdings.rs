use std::sync::Arc;

use async_trait::async_trait;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use advisor_portfolio::{HoldingsRepository, PortfolioView, WeightUnit, build_portfolio_view};

use crate::{Tool, ToolError};

/// Shows a portfolio: positions computed from the broker's executed
/// transactions, valued at the latest close, next to the strategy's latest
/// target allocation. Read-only.
///
/// The user is fixed when the tool is built (from the settings today, from the
/// logged-in user later). It is deliberately not an input: a model must never
/// be able to ask for another user's holdings.
pub struct HoldingsTool {
    repository: Arc<dyn HoldingsRepository>,
    user_id: i32,
    /// How many other portfolios to list, so the model can pick an earlier week.
    recent_portfolios: usize,
    /// How `portfolio_allocations.weight_pct` is stored.
    weight_unit: WeightUnit,
}

impl HoldingsTool {
    pub fn new(
        repository: Arc<dyn HoldingsRepository>,
        user_id: i32,
        recent_portfolios: usize,
        weight_unit: WeightUnit,
    ) -> Self {
        Self {
            repository,
            user_id,
            recent_portfolios,
            weight_unit,
        }
    }
}

// Doc comments below become the schema descriptions the model reads.

/// Which portfolio to show.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct HoldingsInput {
    /// Portfolio name, as listed in `other_portfolios` of an earlier result.
    /// Leave out for the active portfolio (the current week's).
    pub portfolio: Option<String>,
    /// Also list positions that were opened and closed again (net quantity zero).
    #[serde(default)]
    pub include_closed: bool,
}

#[derive(Debug, Serialize)]
struct PortfolioRef {
    portfolio_name: String,
    is_active: bool,
    created_at: Option<String>,
}

#[derive(Debug, Serialize)]
struct HoldingsOutput {
    view: PortfolioView,
    portfolio_name: String,
    is_active: bool,
    description: Option<String>,
    /// Other recent portfolios (one per week), newest first.
    other_portfolios: Vec<PortfolioRef>,
    note: &'static str,
}

const NOTE: &str = "Positions come from the broker's executed transactions: net_quantity \
    is bought minus sold, negative means short. average_entry_price averages the trades \
    that opened the current side, without commissions. Values use the latest unadjusted \
    close (see last_close_date) in the trades' currency; totals are per currency. \
    target comes from the latest allocation (allocation_date); exposure_pct is the \
    actual share of gross exposure and weight_drift_pct its distance from target. \
    status not_opened means targeted but not traded yet. This is data, not advice.";

#[async_trait]
impl Tool for HoldingsTool {
    const NAME: &'static str = "get_holdings";
    const DESCRIPTION: &'static str = "Shows the user's portfolio as executed by the \
        broker, next to the strategy's target allocation: each position (long or short) \
        with net quantity, average entry price, latest close, market value, unrealized \
        gain or loss, commissions, and its actual weight against the target weight, \
        direction and the target's rationale (consensus score, volatility, sector \
        drivers). Also lists targets not traded yet, and cash deposits and withdrawals. \
        Portfolios are weekly; without a name it shows the active (current week's) \
        portfolio and lists recent ones by name. Read-only: it cannot trade.";
    type Input = HoldingsInput;

    async fn run(&self, input: HoldingsInput) -> Result<String, ToolError> {
        let portfolios = self
            .repository
            .portfolios(self.user_id)
            .await
            .map_err(failed)?;
        if portfolios.is_empty() {
            return Err(failed("the user has no portfolios"));
        }

        let chosen = match input.portfolio.as_deref() {
            Some(name) => portfolios
                .iter()
                .find(|p| p.portfolio_name.eq_ignore_ascii_case(name.trim()))
                .ok_or_else(|| {
                    let names: Vec<&str> = portfolios
                        .iter()
                        .take(self.recent_portfolios)
                        .map(|p| p.portfolio_name.as_str())
                        .collect();
                    invalid(format!(
                        "no portfolio named `{name}`; recent portfolios: {}",
                        names.join(", ")
                    ))
                })?,
            None => portfolios.iter().find(|p| p.is_active).ok_or_else(|| {
                invalid("no portfolio is active; name one from `other_portfolios`")
            })?,
        };

        let transactions = self
            .repository
            .transactions(self.user_id, chosen.portfolio_id)
            .await
            .map_err(failed)?;
        let allocations = self
            .repository
            .latest_allocations(self.user_id, chosen.portfolio_id)
            .await
            .map_err(failed)?;
        let view = build_portfolio_view(
            &transactions,
            &allocations,
            self.weight_unit,
            input.include_closed,
        );

        let output = HoldingsOutput {
            view,
            portfolio_name: chosen.portfolio_name.clone(),
            is_active: chosen.is_active,
            description: chosen.description.clone(),
            other_portfolios: portfolios
                .iter()
                .filter(|p| p.portfolio_id != chosen.portfolio_id)
                .take(self.recent_portfolios)
                .map(|p| PortfolioRef {
                    portfolio_name: p.portfolio_name.clone(),
                    is_active: p.is_active,
                    created_at: p.created_at.map(|t| t.date_naive().to_string()),
                })
                .collect(),
            note: NOTE,
        };
        serde_json::to_string(&output).map_err(failed)
    }
}

fn invalid(reason: impl Into<String>) -> ToolError {
    ToolError::InvalidInput {
        tool: HoldingsTool::NAME.to_string(),
        reason: reason.into(),
    }
}

fn failed(reason: impl ToString) -> ToolError {
    ToolError::Failed {
        tool: HoldingsTool::NAME.to_string(),
        reason: reason.to_string(),
    }
}
