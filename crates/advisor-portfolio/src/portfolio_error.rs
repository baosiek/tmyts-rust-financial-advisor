use thiserror::Error;

#[derive(Debug, Error)]
pub enum PortfolioError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}
