//! rust-analyzer's type facts the editor already received (semantic token modifiers, type inlay hints), as the
//! ownership analysis reads them.

use crate::lsp::{CharPos, DecodedTokens};

/// The token is a mutable binding or a `&mut` use.
pub const FACT_MUTABLE: u8 = 1;
/// The token takes its value by move (`consuming`).
pub const FACT_CONSUMING: u8 = 2;
/// The token is a reference.
pub const FACT_REFERENCE: u8 = 4;

/// A semantic token with an ownership modifier.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenFact {
    pub pos: CharPos,
    pub len: u32,
    pub flags: u8,
}

/// What rust-analyzer said about a file's tokens and types.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeFacts {
    pub tokens: Vec<TokenFact>,
    /// Type inlay hints: where they are drawn and their label (`": String"`).
    pub type_hints: Vec<(CharPos, String)>,
}

impl TypeFacts {
    /// Keeps only tokens with a `mutable`, `consuming` or `reference` modifier (sorted by position).
    pub fn from_tokens(decoded: &DecodedTokens) -> Self {
        let facts = [
            ("mutable", FACT_MUTABLE),
            ("consuming", FACT_CONSUMING),
            ("reference", FACT_REFERENCE),
        ]
        .map(|(name, fact)| (decoded.modifier_bit(name), fact));
        let mut kept: Vec<TokenFact> = decoded
            .tokens
            .iter()
            .filter_map(|t| {
                let flags = facts
                    .iter()
                    .filter(|(bit, _)| t.modifiers & bit != 0)
                    .fold(0, |f, (_, fact)| f | fact);
                (flags != 0).then(|| TokenFact {
                    pos: CharPos::new(t.line, t.start_col),
                    len: t.len,
                    flags,
                })
            })
            .collect();
        kept.sort_by_key(|t| t.pos);
        TypeFacts {
            tokens: kept,
            type_hints: Vec::new(),
        }
    }

    /// The flags of the token holding `pos` (0 when none).
    pub fn flags_at(&self, pos: CharPos) -> u8 {
        self.tokens
            .iter()
            .find(|t| t.pos.line == pos.line && t.pos.col <= pos.col && pos.col < t.pos.col + t.len)
            .map_or(0, |t| t.flags)
    }

    /// The type of a `: T` hint drawn at `pos`, without the `: `.
    pub fn type_hint_at(&self, pos: CharPos) -> Option<&str> {
        self.type_hints
            .iter()
            .find(|(p, _)| *p == pos)
            .map(|(_, h)| h.trim_start_matches(':').trim_start())
    }
}
