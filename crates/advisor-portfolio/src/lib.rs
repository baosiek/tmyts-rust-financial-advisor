//! The user's portfolios, read-only.
//!
//! Two sources per portfolio:
//! - `portfolio_transactions`: what the broker actually executed (BUY, SELL,
//!   DEPOSIT, WITHDRAWAL). Positions are computed from it, so nothing here
//!   depends on a positions table being up to date.
//! - `portfolio_allocations`: the strategy's target per asset, one set per
//!   `execution_date`; the latest set is the current target.
//!
//! `build_portfolio_view` puts both side by side: actual position next to its
//! target. Everything above this crate depends on the `HoldingsRepository`
//! trait, not on Postgres.

mod allocation;
mod holdings_repository;
mod portfolio;
mod portfolio_error;
mod portfolio_view;
mod postgres;
mod transaction;

pub use allocation::Allocation;
pub use holdings_repository::HoldingsRepository;
pub use portfolio::Portfolio;
pub use portfolio_error::PortfolioError;
pub use portfolio_view::{
    CurrencyTotals, PortfolioView, PositionSide, PositionStatus, PositionView, TargetView,
    WeightUnit, build_portfolio_view,
};
pub use postgres::PgHoldingsRepository;
pub use transaction::{Transaction, TransactionType};
