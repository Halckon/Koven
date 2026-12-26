//! Source identity of an actual selector, independent of its comparison kind.
use super::{CompilationUnitTypes, UnitExpressionId, UnitTypeId};
use crate::name_resolution::{DeclarationId, SourceUnitId, UnitSymbolId};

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
    pub(super) borrowed_formals: Option<(UnitSymbolId, UnitSymbolId)>,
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
    /// Original key source: saved Copyable value or the authenticated shared formal.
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
    /// The narrow String/Map Borrow-formal selector, as exact source symbols (key, map).
    #[must_use]
    pub const fn borrowed_formals(self) -> Option<(UnitSymbolId, UnitSymbolId)> {
        self.borrowed_formals
    }
    /// Whether the actual selector is negated.
    #[must_use]
    pub const fn negated(self) -> bool {
        self.negated
    }
}

/// SPEC-0981：subjectful `when` 条件中经过检查的顺序容器包含性。
///
/// 判定复用可信标准源的 `containsElement(source, element)`；`element` 取自 subject 的值，
/// 不对应条件内的 AST 表达式，因此不登记为普通调用。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitSequentialWhenMembershipDescriptor {
    pub(super) selector: UnitWhenSelector,
    pub(super) subject: UnitExpressionId,
    pub(super) receiver: UnitExpressionId,
    pub(super) element_type: UnitTypeId,
    pub(super) container_type: UnitTypeId,
    pub(super) helper: DeclarationId,
    pub(super) negated: bool,
}

impl UnitSequentialWhenMembershipDescriptor {
    /// 条件的源码身份：`when` 表达式、entry 与逗号位置。
    #[must_use]
    pub const fn selector(self) -> UnitWhenSelector {
        self.selector
    }

    /// `when` 的 subject 表达式；它的值作为 `element` 借用。
    #[must_use]
    pub const fn subject(self) -> UnitExpressionId {
        self.subject
    }

    /// 右侧容器表达式。
    #[must_use]
    pub const fn receiver(self) -> UnitExpressionId {
        self.receiver
    }

    /// 容器的元素类型 `T`，即比较函数的类型实参。
    #[must_use]
    pub const fn element_type(self) -> UnitTypeId {
        self.element_type
    }

    /// 右侧容器的类型。
    #[must_use]
    pub const fn container_type(self) -> UnitTypeId {
        self.container_type
    }

    /// 可信标准源中的比较函数。
    #[must_use]
    pub const fn helper(self) -> DeclarationId {
        self.helper
    }

    /// 条件是否为 `!in`。
    #[must_use]
    pub const fn negated(self) -> bool {
        self.negated
    }
}

impl CompilationUnitTypes {
    /// 查询实际 `when` 条件上的顺序容器包含性。
    #[must_use]
    pub fn sequential_when_membership(
        &self,
        control: UnitExpressionId,
        entry: usize,
        alternative: usize,
    ) -> Option<&UnitSequentialWhenMembershipDescriptor> {
        self.sequential_when_memberships
            .get(&UnitWhenSelector::new(control, entry, alternative))
    }

    /// 一个源单元内的全部顺序容器 `when` 条件，按源码身份排序。
    pub fn sequential_when_memberships_in(
        &self,
        source: SourceUnitId,
    ) -> impl Iterator<Item = &UnitSequentialWhenMembershipDescriptor> {
        self.sequential_when_memberships
            .values()
            .filter(move |fact| fact.selector.control().source_unit() == source)
    }

    /// Map 或顺序容器 `when` 条件的右侧操作数：它只被借用，临时值在判定完成点析构。
    pub(crate) fn when_membership_receiver(
        &self,
        control: UnitExpressionId,
        entry: usize,
        alternative: usize,
    ) -> Option<UnitExpressionId> {
        self.map_when_membership(control, entry, alternative)
            .map(|fact| fact.receiver())
            .or_else(|| {
                self.sequential_when_membership(control, entry, alternative)
                    .map(|fact| fact.receiver())
            })
    }
}
