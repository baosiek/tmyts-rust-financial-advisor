//! Tools the agent can call: a typed `Tool` trait, a registry that dispatches
//! calls by name, and the tools themselves.

mod current_date;
mod holdings;
mod price_history;
mod search_news;
mod tool;
mod tool_error;
mod tool_registry;

pub use current_date::CurrentDateTool;
pub use holdings::{HoldingsInput, HoldingsTool};
pub use price_history::PriceHistoryTool;
pub use search_news::{SearchNewsConfig, SearchNewsInput, SearchNewsTool};
pub use tool::Tool;
pub use tool_error::ToolError;
pub use tool_registry::ToolRegistry;
