//! Pure definition-before-use and CFG dominance verdict logic.

/// Outcome of checking whether a definition dominates a specific entity use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DominanceVerdict {
    /// Definition strictly precedes the use (intra-block) or dominates the use block.
    Valid,
    /// Intra-block instruction use occurs at or before the defining instruction.
    UseBeforeDefinition,
    /// Cross-block use occurs in a block not dominated by the definition block.
    NonDominatingUse,
}

/// Evaluates SSA dominance for one `(definition, use)` pair.
pub const fn check_entity_dominance(
    same_block: bool,
    def_pos: Option<usize>,
    use_pos: Option<usize>,
    def_dominates_use: bool,
) -> DominanceVerdict {
    if same_block {
        match (def_pos, use_pos) {
            (Some(def_p), Some(use_p)) if def_p >= use_p => DominanceVerdict::UseBeforeDefinition,
            _ => DominanceVerdict::Valid,
        }
    } else if !def_dominates_use {
        DominanceVerdict::NonDominatingUse
    } else {
        DominanceVerdict::Valid
    }
}
