//! Exact guarded terminal for the side-effecting Boolean alternative and pure callable delivery.
use super::{OwnedValue, PlannerDropFact, ValueState};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropFact, UnitDropPoint, UnitDropTarget},
    parser::{Expression, Statement, WhenCondition},
    type_checking::{UnitExpressionId, UnitStatementId},
};

#[derive(Clone, Copy)]
struct Site {
    control: UnitExpressionId,
    selectors: [UnitExpressionId; 2],
    owner: UnitSymbolId,
    backing: [UnitSymbolId; 2],
    destination: UnitSymbolId,
    binding: StatementId,
    call: UnitExpressionId,
    scope: UnitStatementId,
    statements: [StatementId; 3],
}

#[derive(Debug)]
struct Taken {
    formation: ExpressionId,
    selected: OwnedValue,
    backing: OwnedValue,
}

struct Transaction {
    site: Site,
    first: Option<ValueState>,
    gate: Option<[ValueState; 2]>,
    result: Option<[Taken; 3]>,
    duplicate: bool,
    begin_gate: Option<usize>,
    gate_cleanup: Option<[[Option<Row>; 2]; 2]>,
    first_unused: Option<Row>,
    destination: Option<OwnedValue>,
    scoped: Option<ScopedCleanup>,
}

fn exact_site(
    checker: &super::Checker<'_>,
    scope: StatementId,
    elements: &[StatementId],
) -> Option<Site> {
    use crate::{
        name_resolution::SymbolKind,
        parser::{AssignmentOperator, Item, LiteralKind, VariableKind},
    };
    let ast = checker.parsed.ast();
    let expr = |id| ast.expressions().get(id).ok().map(|n| n.payload());
    let stat = |id| ast.statements().get(id).ok().map(|n| n.payload());
    let name = |id| {
        let node = ast.expressions().get(id).ok()?;
        matches!(node.payload(), Expression::Name).then(|| checker.reference_symbol(node.span()))?
    };
    let leaf = |id| match stat(id)? {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let binding = |id| {
        let Statement::LocalVariable { declaration } = stat(id)? else {
            return None;
        };
        let Item::Variable {
            kind,
            name,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        Some((*kind, *checker.marker_symbol(*name)?, *initializer))
    };
    let &[initial, selected, last] = elements else {
        return None;
    };
    let (VariableKind::Var, old_symbol, old) = binding(initial)? else {
        return None;
    };
    let (VariableKind::Val, destination, id) = binding(selected)? else {
        return None;
    };
    let (VariableKind::Val, _, call) = binding(last)? else {
        return None;
    };
    let Expression::Call {
        callee, arguments, ..
    } = expr(call)?
    else {
        return None;
    };
    if name(*callee)? != destination || !arguments.is_empty() {
        return None;
    }
    let source = |id| {
        let mut captures = checker.captures_of(id);
        let captured = captures.next()?;
        let crate::ownership_checking::UnitClosureCaptureSource::Symbol(root) = captured.source()
        else {
            return None;
        };
        (matches!(expr(id)?, Expression::Lambda { .. })
            && captured.borrow_kind() == Some(crate::ownership_checking::LoanKind::Shared)
            && captures.next().is_none()
            && checker.is_move_only_variable(root))
        .then_some(root)
    };
    let Expression::When {
        subject: None,
        entries,
        ..
    } = expr(id)?
    else {
        return None;
    };
    let [entry, other] = entries.as_slice() else {
        return None;
    };
    if entry.else_span.is_some() || other.else_span.is_none() {
        return None;
    }
    let [
        WhenCondition::Expression(first),
        WhenCondition::Expression(gate),
    ] = entry.conditions.as_slice()
    else {
        return None;
    };
    let owner = name(leaf(entry.body)?)?;
    if name(leaf(other.body)?)? != owner || old_symbol != owner {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(no),
        ..
    } = expr(*gate)?
    else {
        return None;
    };
    let first_name = name(*first)?;
    let gate_name = name(*condition)?;
    if first_name == gate_name
        || [first_name, gate_name]
            .into_iter()
            .any(|s| checker.symbol_kind(s) != Some(SymbolKind::ValueParameter))
    {
        return None;
    }
    let Statement::ControlBody { elements } = stat(*then_branch)? else {
        return None;
    };
    let [block, yes] = elements.as_slice() else {
        return None;
    };
    let Statement::Block { elements } = stat(*block)? else {
        return None;
    };
    let [assign] = elements.as_slice() else {
        return None;
    };
    let Expression::Assignment {
        operator: AssignmentOperator::Assign,
        target,
        value,
        ..
    } = expr(leaf(*assign)?)?
    else {
        return None;
    };
    if name(*target)? != owner
        || !matches!(
            expr(leaf(*yes)?)?,
            Expression::Literal(LiteralKind::Boolean(true))
        )
        || !matches!(
            expr(leaf(*no)?)?,
            Expression::Literal(LiteralKind::Boolean(false))
        )
    {
        return None;
    }
    let mut new = *value;
    while let Expression::Group { expression } = expr(new)? {
        new = *expression;
    }
    let new_source = source(new)?;
    let old_source = source(old)?;
    if old_source == new_source {
        return None;
    }
    let q = |id| checker.unit_expression(id);
    Some(Site {
        control: q(id),
        selectors: [q(*first), q(*gate)],
        owner,
        backing: [old_source, new_source],
        destination,
        binding: selected,
        call: q(call),
        scope: UnitStatementId::new(q(id).source_unit(), scope),
        statements: [initial, selected, last],
    })
}

type Row = (usize, UnitDropFact);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reaching {
    FirstMatch,
    GateMatch,
    GateMiss,
}

#[derive(Debug)]
struct Path {
    reaching: Reaching,
    taken: Taken,
    early: Vec<Row>,
}

#[derive(Debug)]
struct ScopedCleanup {
    common_terminal: Row,
    paths: [Path; 3],
}

#[derive(Debug)]
enum TerminalStep {
    Environment(ExpressionId, OwnedValue),
    // A genuine path-local owner with no corresponding ordinary flat row.
    DeferredBacking(OwnedValue),
}

impl Path {
    fn plan(
        reaching: Reaching,
        taken: Taken,
        early: Vec<Row>,
        common_terminal: Row,
    ) -> Option<Self> {
        if early.last().is_none_or(|row| row.0 >= common_terminal.0)
            || early.windows(2).any(|rows| rows[0].0 >= rows[1].0)
            || early
                .iter()
                .any(|(_, row)| row.target() == UnitDropTarget::Named(taken.backing.symbol))
        {
            return None;
        }
        Some(Self {
            reaching,
            taken,
            early,
        })
    }

    fn into_terminal(self) -> [TerminalStep; 2] {
        [
            TerminalStep::Environment(self.taken.formation, self.taken.selected),
            TerminalStep::DeferredBacking(self.taken.backing),
        ]
    }
}

impl Transaction {
    fn finish_paths(&mut self, common_terminal: Row) -> Option<ScopedCleanup> {
        if self.duplicate || self.scoped.is_some() {
            return None;
        }
        let [first, hit, miss] = self.result.take()?;
        let first_unused = self.first_unused?;
        let [[Some(old), Some(xs)], [Some(miss_unused), None]] = self.gate_cleanup? else {
            return None;
        };
        Some(ScopedCleanup {
            common_terminal,
            paths: [
                Path::plan(
                    Reaching::FirstMatch,
                    first,
                    vec![first_unused],
                    common_terminal,
                )?,
                Path::plan(Reaching::GateMatch, hit, vec![old, xs], common_terminal)?,
                Path::plan(Reaching::GateMiss, miss, vec![miss_unused], common_terminal)?,
            ],
        })
    }
}

fn same_named(row: UnitDropFact, point: UnitDropPoint, value: &OwnedValue) -> bool {
    row.point() == point
        && row.target() == UnitDropTarget::Named(value.symbol)
        && row.value_origin() == value.origin
}

// Consume an actual state snapshot; never recover a candidate from the merged map.
fn take(mut state: ValueState, owner: UnitSymbolId, backing: UnitSymbolId) -> Option<Taken> {
    // The experiment does not transport expression-frame obligations.
    if !state.pending_temporaries.is_empty()
        || !state.pending_loans.is_empty()
        || !state.pending_borrows.is_empty()
        || !state.pending_capture_borrows.is_empty()
        || !state.pending_borrow_results.is_empty()
        || !state.replacements.is_empty()
        || !state.iterations.is_empty()
        || state.replace_consumer.is_some()
    {
        return None;
    }
    let formation = state.take_closure(owner)?;
    let selected = state.remove_value(owner)?;
    let backing = state.take(backing)?;
    if state.position(owner).is_some() || state.position(backing.symbol).is_some() {
        return None;
    }
    Some(Taken {
        formation,
        selected,
        backing,
    })
}

#[derive(Default)]
pub(super) struct Plans {
    active: Option<Box<Transaction>>,
    ready: Vec<crate::ownership_checking::UnitCommaWhenCleanup>,
}

impl Plans {
    pub(super) fn begin(
        &mut self,
        checker: &super::Checker<'_>,
        id: StatementId,
        elements: &[StatementId],
    ) -> bool {
        if self.active.is_some() {
            return false;
        }
        let Some(site) = exact_site(checker, id, elements) else {
            return false;
        };
        self.active = Some(Box::new(Transaction {
            site,
            first: None,
            gate: None,
            result: None,
            duplicate: false,
            begin_gate: None,
            gate_cleanup: None,
            first_unused: None,
            destination: None,
            scoped: None,
        }));
        true
    }

    pub(super) fn watches_terminal(&self, point: UnitDropPoint, symbol: UnitSymbolId) -> bool {
        self.active.as_ref().is_some_and(|tx| {
            point == UnitDropPoint::CallReturn(tx.site.call) && symbol == tx.site.destination
        })
    }

    pub(super) fn end(&mut self, armed: bool, continues: bool) {
        if !armed {
            return;
        }
        let Some(tx) = self.active.take() else {
            return;
        };
        if tx.duplicate || !continues {
            return;
        }
        let Some(plan) = tx.scoped else {
            return;
        };
        let at = tx.site.scope.source_unit();
        let args = tx.site.statements.map(|id| UnitStatementId::new(at, id));
        let paths = plan.paths.map(|path| {
            let expected = path.reaching;
            let early = path.early.iter().map(|row| row.1).collect();
            let [
                TerminalStep::Environment(formation, owner),
                TerminalStep::DeferredBacking(backing),
            ] = path.into_terminal()
            else {
                unreachable!("path invariant")
            };
            (
                expected,
                UnitExpressionId::new(at, formation),
                owner.symbol,
                backing.symbol,
                early,
            )
        });
        if matches!(
            paths.each_ref().map(|p| p.0),
            [
                Reaching::FirstMatch,
                Reaching::GateMatch,
                Reaching::GateMiss
            ]
        ) && paths.iter().all(|p| p.2 == tx.site.owner)
        {
            self.ready
                .push(crate::ownership_checking::UnitCommaWhenCleanup::new(
                    tx.site.scope,
                    args,
                    tx.site.selectors,
                    tx.site.call,
                    tx.site.owner,
                    plan.common_terminal.1,
                    paths.map(|(_, formation, _, backing, early)| (formation, backing, early)),
                ));
        }
    }

    pub(super) fn into_receipts(self) -> Vec<crate::ownership_checking::UnitCommaWhenCleanup> {
        self.ready
    }

    pub(super) fn gate_edges(
        &mut self,
        gate: UnitExpressionId,
        states: &[ValueState],
        continued: bool,
        facts: &[PlannerDropFact],
    ) {
        let Some(tx) = self
            .active
            .as_mut()
            .filter(|tx| gate == tx.site.selectors[1])
        else {
            return;
        };
        let [matched, missed] = states else {
            tx.duplicate = true;
            return;
        };
        tx.duplicate |= !continued || tx.gate.replace([matched.clone(), missed.clone()]).is_some();
        let (Some(base), Some(first)) = (tx.begin_gate, tx.first.as_ref()) else {
            return;
        };
        let value = |symbol| first.position(symbol).map(|index| &first.values[index]);
        let (Some(old), Some(xs), Some(ys)) = (
            value(tx.site.owner),
            value(tx.site.backing[0]),
            value(tx.site.backing[1]),
        ) else {
            return;
        };
        let Some([a, b, c]) = facts.get(base..) else {
            return;
        };
        let [a, b, c] = [a, b, c].map(|row| row.into_unit(gate.source_unit()));
        let old_point = UnitDropPoint::BranchEntry {
            control: gate,
            branch: 0,
        };
        let miss_point = UnitDropPoint::BranchExit {
            control: gate,
            branch: 1,
        };
        if !same_named(a, old_point, old)
            || !same_named(b, old_point, xs)
            || !same_named(c, miss_point, ys)
            || matched.position(xs.symbol).is_some()
            || missed.position(ys.symbol).is_some()
        {
            return;
        }
        tx.duplicate |= tx
            .gate_cleanup
            .replace([
                [Some((base, a)), Some((base + 1, b))],
                [Some((base + 2, c)), None],
            ])
            .is_some();
    }

    pub(super) fn selector_evaluated(
        &mut self,
        control: UnitExpressionId,
        entry: usize,
        alternative: usize,
        selector: UnitExpressionId,
        state: &ValueState,
        fact_count: usize,
    ) {
        let Some(tx) = self.active.as_mut().filter(|tx| tx.site.control == control) else {
            return;
        };
        if entry != 0 || tx.site.selectors.get(alternative) != Some(&selector) {
            tx.duplicate = true;
            return;
        }
        if alternative == 0 {
            tx.duplicate |= tx.first.replace(state.clone()).is_some()
                || tx.begin_gate.replace(fact_count).is_some();
            return;
        }
        let Some(first) = tx.first.take() else {
            return;
        };
        let Some([hit, miss]) = tx.gate.take() else {
            return;
        };
        if tx.duplicate || tx.result.is_some() {
            return;
        }
        let owner = tx.site.owner;
        let [xs, ys] = tx.site.backing;
        let (Some(first), Some(hit), Some(miss)) = (
            take(first, owner, xs),
            take(hit, owner, ys),
            take(miss, owner, xs),
        ) else {
            return;
        };
        if first.formation == hit.formation
            || first.formation != miss.formation
            || first.selected != miss.selected
            || first.backing != miss.backing
        {
            return;
        }
        tx.result = Some([first, hit, miss]);
    }

    pub(super) fn alternative_rows(
        &mut self,
        control: UnitExpressionId,
        entry: usize,
        base: usize,
        facts: &[PlannerDropFact],
    ) {
        let Some(tx) = self
            .active
            .as_mut()
            .filter(|tx| tx.site.control == control && entry == 0)
        else {
            return;
        };
        let (Some([_, hit, _]), Some([row])) = (tx.result.as_ref(), facts.get(base..)) else {
            return;
        };
        let row = row.into_unit(control.source_unit());
        let point = UnitDropPoint::WhenAlternativeMatch {
            control,
            entry,
            alternative: 0,
        };
        // Same input ys that remains live through the gate-true transfer.
        if same_named(row, point, &hit.backing) {
            tx.duplicate |= tx.first_unused.replace((base, row)).is_some();
        }
    }

    pub(super) fn binding_installed(
        &mut self,
        id: StatementId,
        symbol: UnitSymbolId,
        state: &ValueState,
    ) {
        let Some(tx) = self
            .active
            .as_mut()
            .filter(|tx| tx.site.binding == id && tx.site.destination == symbol)
        else {
            return;
        };
        if tx.gate_cleanup.is_none()
            || tx.first_unused.is_none()
            || state.position(tx.site.owner).is_some()
        {
            return;
        }
        let Some(index) = state.position(symbol) else {
            return;
        };
        tx.duplicate |= tx
            .destination
            .replace(state.values[index].clone())
            .is_some();
    }

    pub(super) fn terminal(
        &mut self,
        point: UnitDropPoint,
        value: &OwnedValue,
        base: usize,
        facts: &[PlannerDropFact],
        actual_unit_call: bool,
    ) {
        let Some(tx) = self.active.as_mut().filter(|tx| {
            actual_unit_call
                && point == UnitDropPoint::CallReturn(tx.site.call)
                && value.symbol == tx.site.destination
        }) else {
            return;
        };
        let Some([row]) = facts.get(base..) else {
            return;
        };
        let row = row.into_unit(tx.site.call.source_unit());
        // Flat terminal currently owns only the actual merged g, not any particular backing.
        if tx.destination.as_ref() == Some(value) && same_named(row, point, value) {
            if tx.scoped.is_some() {
                tx.duplicate = true;
                return;
            }
            tx.scoped = tx.finish_paths((base, row));
        }
    }
}
