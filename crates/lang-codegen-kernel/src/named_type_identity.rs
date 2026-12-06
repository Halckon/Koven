//! Pure named SSA type identity validation rules.

/// Structured validation outcome for a named SSA type entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamedIdentityReport {
    /// True when the type name is empty.
    pub empty_name: bool,
    /// True when the type name already appeared in the module.
    pub duplicate_name: bool,
    /// True when `module.named_type_ids` does not map the name back to this type ID.
    pub index_mismatch: bool,
}

impl NamedIdentityReport {
    /// Returns `true` iff all three named identity invariants hold.
    pub const fn is_valid(self) -> bool {
        !self.empty_name && !self.duplicate_name && !self.index_mismatch
    }

    /// Returns the number of violated named identity invariants (`0..=3`).
    pub const fn error_count(self) -> u8 {
        self.empty_name as u8 + self.duplicate_name as u8 + self.index_mismatch as u8
    }
}

/// Checks named SSA type identity invariants from pure boolean/length observations.
pub const fn check_named_identity(
    name_len: usize,
    already_seen: bool,
    index_matches: bool,
) -> NamedIdentityReport {
    NamedIdentityReport {
        empty_name: name_len == 0,
        duplicate_name: already_seen,
        index_mismatch: !index_matches,
    }
}
