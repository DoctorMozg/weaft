//! Output formats for a completed lint run.

pub mod github;
pub mod json;
mod text;

use crate::cli::Format;
use crate::run::Outcome;

/// Format the completed scan without changing its findings or inventory.
pub fn render(format: Format, outcome: &Outcome) -> String {
    match format {
        Format::Text => text::render(outcome),
        Format::Json => json::render(outcome),
        Format::Github => github::render(outcome),
    }
}
