//! Token counting per target tokenizer.
//!
//! BPE tables are loaded lazily and cached, since `tiktoken-rs` init costs ~100ms.
//!
//! **Honesty note:** Claude's real tokenizer is not public. `Cl100kBase` is a close
//! approximation (within ~5–10% for typical English+code). `GeminiApprox` reuses the
//! cl100k tables as a rough estimate. These counts are guidance, not billing-accurate.

use std::sync::LazyLock;

use serde::Serialize;
use tiktoken_rs::{CoreBPE, cl100k_base, o200k_base};

/// Which BPE table approximates a host's tokenizer.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Tokenizer {
    /// Approximates Claude / GPT-4 family.
    Cl100kBase,
    /// GPT-4o family.
    O200kBase,
    /// Rough approximation for Gemini (uses cl100k tables).
    GeminiApprox,
}

static CL100K: LazyLock<CoreBPE> = LazyLock::new(|| cl100k_base().expect("cl100k_base BPE table"));
static O200K: LazyLock<CoreBPE> = LazyLock::new(|| o200k_base().expect("o200k_base BPE table"));

/// Count tokens in `text` using the tokenizer for a target.
pub fn count(text: &str, tk: Tokenizer) -> usize {
    let bpe: &CoreBPE = match tk {
        Tokenizer::Cl100kBase | Tokenizer::GeminiApprox => &CL100K,
        Tokenizer::O200kBase => &O200K,
    };
    bpe.encode_with_special_tokens(text).len()
}

#[cfg(test)]
#[path = "tokens_tests.rs"]
mod tests;
