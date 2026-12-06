//! Pure column-reuse vs. append resolution for SSA carry columns and source slots.

/// Choice made when associating an incoming role or source with existing carry columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarryColumnChoice {
    /// Appended a new column at the returned index.
    Added(usize),
    /// Reused an existing matching column at the returned index.
    Reused(usize),
}

impl CarryColumnChoice {
    /// Returns the column index selected by this choice.
    pub const fn index(self) -> usize {
        match self {
            Self::Added(idx) | Self::Reused(idx) => idx,
        }
    }
}

/// Resolves whether to reuse `matched_index` or append a new column at `current_len`.
pub const fn resolve_carry_column_choice(
    matched_index: Option<usize>,
    current_len: usize,
) -> CarryColumnChoice {
    match matched_index {
        Some(idx) => CarryColumnChoice::Reused(idx),
        None => CarryColumnChoice::Added(current_len),
    }
}

/// Returns the updated column count after applying `choice` to `current_len`.
pub const fn next_column_count(choice: CarryColumnChoice, current_len: usize) -> usize {
    match choice {
        CarryColumnChoice::Reused(_) => current_len,
        CarryColumnChoice::Added(_) => current_len + 1,
    }
}
