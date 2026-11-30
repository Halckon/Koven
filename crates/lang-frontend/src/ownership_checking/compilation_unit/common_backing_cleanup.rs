//! Read-only projection of exact same-root capture retirement, not SSA route authority.
use super::dataflow::drop_planner::replacement_choice::common_backing::{Receipt, Row};
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::UnitDropFact,
    type_checking::{UnitExpressionId, UnitStatementId},
};

/// A sealed two-arm projection. Concrete environments remain distinct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitCommonBackingCleanup {
    scope: UnitStatementId,
    statements: [UnitStatementId; 3],
    binder: UnitSymbolId,
    source: UnitSymbolId,
    points: [UnitExpressionId; 3],
    earlier: UnitExpressionId,
    arms: [[UnitExpressionId; 3]; 2],
    rows: [Row; 3],
}

impl UnitCommonBackingCleanup {
    pub(super) fn project(receipt: Receipt, drops: &[UnitDropFact]) -> Option<Self> {
        let source = receipt.proof.common_backing()?;
        let site = receipt.proof.site;
        let unit = site.rhs.source_unit();
        let points = [site.assignment, site.rhs, site.final_call];
        let arms = site
            .arms
            .map(|arm| [arm.replacement.formation, arm.old_call, arm.result]);
        if site.root.source_unit() != unit
            || source.source_unit() != unit
            || points
                .iter()
                .chain(arms.iter().flatten())
                .chain([&site.old.formation])
                .any(|id| id.source_unit() != unit)
            || arms[0][0] == arms[1][0]
            || arms.iter().any(|arm| arm[0] == site.old.formation)
            || receipt
                .rows
                .iter()
                .any(|(ordinal, row)| drops.get(*ordinal) != Some(row))
        {
            return None;
        }
        let statement = |id| UnitStatementId::new(unit, id);
        Some(Self {
            scope: statement(site.scope),
            statements: site.statements.map(statement),
            binder: site.root,
            source,
            points,
            earlier: site.old.formation,
            arms,
            rows: receipt.rows,
        })
    }

    /// Original callable-body scope.
    pub const fn scope(&self) -> UnitStatementId {
        self.scope
    }
    /// Original initializer, assignment, and last call statements.
    pub const fn statements(&self) -> [UnitStatementId; 3] {
        self.statements
    }
    /// Local callable binder and the original backing parameter.
    pub const fn owners(&self) -> (UnitSymbolId, UnitSymbolId) {
        (self.binder, self.source)
    }
    /// Assignment, its conditional RHS, and the final invocation.
    pub const fn points(&self) -> [UnitExpressionId; 3] {
        self.points
    }
    /// Initial closure formation.
    pub const fn earlier(&self) -> UnitExpressionId {
        self.earlier
    }
    /// Real formation, old call, and result move for each normal branch.
    pub const fn branches(&self) -> [[UnitExpressionId; 3]; 2] {
        self.arms
    }
    /// Actual ordered rows, each with its ordinal in the validated drop slice.
    pub const fn rows(&self) -> &[(usize, UnitDropFact); 3] {
        &self.rows
    }
}
