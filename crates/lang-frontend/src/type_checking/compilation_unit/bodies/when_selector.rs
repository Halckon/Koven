//! Source identity of an actual selector, independent of its comparison kind.
use super::{UnitExpressionId, UnitTypeId};

/// A source-qualified selector in an ordinary compilation-unit `when`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UnitWhenSelector {
    control: UnitExpressionId,
    entry: usize,
    alternative: usize,
}

impl UnitWhenSelector {
    pub(crate) const fn new(control: UnitExpressionId, entry: usize, alternative: usize) -> Self {
        Self {
            control,
            entry,
            alternative,
        }
    }

    /// The original `when` expression.
    #[must_use]
    pub const fn control(self) -> UnitExpressionId {
        self.control
    }

    /// The original arm index.
    #[must_use]
    pub const fn entry(self) -> usize {
        self.entry
    }

    /// The original selector index within the arm.
    #[must_use]
    pub const fn alternative(self) -> usize {
        self.alternative
    }
}

/// Type-checked Map membership on an actual subjectful when selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitMapWhenMembershipDescriptor {
    pub(super) selector: UnitWhenSelector,
    pub(super) subject: UnitExpressionId,
    pub(super) receiver: UnitExpressionId,
    pub(super) key_type: UnitTypeId,
    pub(super) map_type: UnitTypeId,
    pub(super) negated: bool,
}

impl UnitMapWhenMembershipDescriptor {
    /// The original selector identity, not a synthetic call or binary expression.
    #[must_use]
    pub const fn selector(self) -> UnitWhenSelector {
        self.selector
    }
    /// The original when expression.
    #[must_use]
    pub const fn control(self) -> UnitExpressionId {
        self.selector.control()
    }
    /// The original arm index.
    #[must_use]
    pub const fn entry(self) -> usize {
        self.selector.entry()
    }
    /// The original selector index within the arm.
    #[must_use]
    pub const fn alternative(self) -> usize {
        self.selector.alternative()
    }
    /// Source of the already evaluated, Copyable key.
    #[must_use]
    pub const fn subject(self) -> UnitExpressionId {
        self.subject
    }
    /// The actual map operand expression.
    #[must_use]
    pub const fn receiver(self) -> UnitExpressionId {
        self.receiver
    }
    /// Exact Hashable key type.
    #[must_use]
    pub const fn key_type(self) -> UnitTypeId {
        self.key_type
    }
    /// Exact receiver type.
    #[must_use]
    pub const fn map_type(self) -> UnitTypeId {
        self.map_type
    }
    /// Whether the actual selector is negated.
    #[must_use]
    pub const fn negated(self) -> bool {
        self.negated
    }
}
