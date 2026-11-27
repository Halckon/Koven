//! Exact named-provider Break scope. A match is not ownership permission.
use super::*;
use crate::ownership_checking::{UnitDropPoint, UnitDropTarget};
use crate::{
    parser::{AssignmentOperator, Statement},
    type_checking::{
        IterationProvider, ParameterMode, SequentialContainerKind, UnitSequentialIterationBinding,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct BreakSite {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) producer: Site,
    pub(super) provider: UnitStatementId,
    pub(super) body: StatementId,
    pub(super) element: UnitSymbolId,
    pub(super) source: UnitSymbolId,
    pub(super) initial: ExpressionId,
    pub(super) holder: UnitSymbolId,
    pub(super) assignment: ExpressionId,
    rhs: ExpressionId,
    pub(super) taken: ExpressionId,
}

impl BreakSite {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn recognize(
        checker: &Checker<'_>,
        scope: StatementId,
    ) -> Option<Self> {
        let ast = checker.parsed.ast();
        let statement = |id| ast.statements().get(id).ok().map(|node| node.payload());
        let expression = |id| ast.expressions().get(id).ok();
        let local = |id, expected| {
            let Statement::LocalVariable { declaration } = statement(id)? else {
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
            (*kind == expected)
                .then(|| {
                    checker
                        .marker_symbol(*name)
                        .copied()
                        .map(|symbol| (symbol, *initializer))
                })
                .flatten()
        };
        let symbol = |id| {
            let node = expression(id)?;
            matches!(node.payload(), Expression::Name)
                .then(|| {
                    checker
                        .reference_symbol(node.span())
                        .map(|symbol| (symbol, node.span()))
                })
                .flatten()
        };
        let qualified = |id| checker.unit_expression(id);
        let Statement::Block { elements } = statement(scope)? else {
            return None;
        };
        let [initial, provider, terminal] = elements.as_slice() else {
            return None;
        };
        let (holder, initial) = local(*initial, VariableKind::Var)?;
        let Expression::Lambda {
            parameters,
            move_span,
            ..
        } = expression(initial)?.payload()
        else {
            return None;
        };
        if !parameters.is_empty()
            || !checker.is_move_only_variable(holder)
            || move_span.is_none()
            || checker.captures_of(initial).next().is_some()
        {
            return None;
        }
        let Statement::For { source, body, .. } = statement(*provider)? else {
            return None;
        };
        let provider = UnitStatementId::new(checker.source_unit, *provider);
        let typed = checker.typed.sequential_iteration(provider)?;
        let UnitSequentialIterationBinding::Name(element) = typed.binding() else {
            return None;
        };
        let place = checker.place(*source).ok()??;
        if typed.source() != qualified(*source)
            || !place.is_root()
            || typed.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
            || typed.delivery() != ParameterMode::Borrow
            || checker.typed.types().get(typed.element_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        {
            return None;
        }
        let Statement::Block { elements } = statement(*body)? else {
            return None;
        };
        let [first, second, wrapper, assignment, taken] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression {
            expression: assignment,
        } = statement(*assignment)?
        else {
            return None;
        };
        let Statement::Expression { expression: taken } = statement(*taken)? else {
            return None;
        };
        let Expression::Assignment {
            target,
            operator: AssignmentOperator::Assign,
            value,
            ..
        } = expression(*assignment)?.payload()
        else {
            return None;
        };
        if !matches!(expression(*taken)?.payload(), Expression::Break { .. })
            || symbol(*target)?.0 != holder
        {
            return None;
        }
        let (moved, use_span) = symbol(*value)?;
        let producer = Site::recognize_producers(
            checker,
            scope,
            [*first, *second, *wrapper, *terminal],
            Some((holder, use_span)),
        )?;
        if producer.holder != moved
            || symbol(producer.condition)?.0 != *element
            || [
                producer.root,
                producer.child,
                producer.holder,
                holder,
                *element,
            ]
            .contains(&place.root())
        {
            return None;
        }
        let descriptor = checker.indexed_break_assignment(qualified(*assignment))?;
        if !descriptor.falls_through()
            || descriptor.target() != qualified(*target)
            || descriptor.value() != qualified(*value)
        {
            return None;
        }
        Some(Self {
            producer,
            provider,
            body: *body,
            element: *element,
            source: place.root(),
            initial,
            holder,
            assignment: *assignment,
            rhs: *value,
            taken: *taken,
        })
    }
}

use crate::ownership_checking::{
    UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
};

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct BreakTransaction
{
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) site: BreakSite,
    start: usize,
    thin: Option<OwnedValue>,
    next: Option<OwnedValue>,
    replaced: Option<OwnedValue>,
    phase: u8,
    poisoned: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct BreakCompleted {
    site: BreakSite,
    source_unit: crate::name_resolution::SourceUnitId,
    drops: [UnitDropFact; 4],
}

impl BreakTransaction {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn new(
        site: BreakSite,
        start: usize,
    ) -> Self {
        Self {
            site,
            start,
            thin: None,
            next: None,
            replaced: None,
            phase: 0,
            poisoned: false,
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn bound(
        &mut self,
        stmt: StatementId,
        symbol: UnitSymbolId,
        state: &ValueState,
    ) {
        let value = state
            .position(symbol)
            .and_then(|index| state.values.get(index));
        if symbol == self.site.holder {
            self.poisoned |= self.phase != 0 || value.is_none() || self.thin.is_some();
            self.thin = value.cloned();
        } else if stmt == self.site.producer.statements[2] {
            self.poisoned |=
                self.phase != 0 || symbol != self.site.producer.holder || value.is_none();
            self.next = value.cloned();
            self.phase = 1;
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn taken(
        &mut self,
        expression: ExpressionId,
        value: Option<&OwnedValue>,
    ) {
        if value.is_some_and(|v| v.symbol == self.site.producer.holder) {
            self.poisoned |=
                self.phase != 1 || expression != self.site.rhs || value != self.next.as_ref();
            self.phase = 2;
        }
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn committed(
        &mut self,
        id: ExpressionId,
        symbol: UnitSymbolId,
        old: Option<&OwnedValue>,
        state: &ValueState,
    ) {
        if id != self.site.assignment {
            return;
        }
        let installed = state
            .position(symbol)
            .and_then(|index| state.values.get(index));
        self.poisoned |= self.phase != 2
            || symbol != self.site.holder
            || old.is_some()
            || installed.is_none()
            || self.thin.is_none()
            || installed == self.thin.as_ref()
            || state.position(self.site.producer.holder).is_some();
        self.replaced = installed.cloned();
        self.phase = 3;
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn exited<'a>(
        &mut self,
        provider: UnitStatementId,
        exit: Exit,
        point: PlannerDropPoint,
        state: &ValueState,
        actions: impl Iterator<Item = &'a (PlannerDropPoint, Action)>,
    ) {
        if provider != self.site.provider {
            return;
        }
        let actual = state
            .position(self.site.holder)
            .and_then(|index| state.values.get(index));
        let end = [
            Action::FinishProvider(provider),
            Action::EndSource(provider),
        ];
        let expected = match exit {
            Exit::Break(jump)
                if jump.expression() == self.site.taken
                    && jump.source_unit() == provider.source_unit() =>
            {
                self.poisoned |= self.phase != 3 || actual != self.replaced.as_ref();
                self.phase = 4;
                vec![
                    Action::EndBinding {
                        statement: provider,
                        symbol: self.site.element,
                    },
                    Action::EndElement(provider),
                    end[0].clone(),
                    end[1].clone(),
                ]
            }
            Exit::Exhaustion => {
                self.poisoned |= self.phase != 4 || actual != self.thin.as_ref();
                self.phase = 5;
                end.into()
            }
            _ => {
                self.poisoned = true;
                return;
            }
        };
        self.poisoned |= !actions
            .map(|(at, op)| (*at, op))
            .eq(expected.iter().map(|op| (point, op)))
            || [
                self.site.producer.root,
                self.site.producer.child,
                self.site.producer.holder,
            ]
            .iter()
            .any(|s| state.position(*s).is_some());
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn finish(
        self,
        prefix: Transaction,
        checker: &Checker<'_>,
        facts: &[PlannerDropFact],
    ) -> Option<BreakCompleted> {
        if self.poisoned || self.phase != 5 || !prefix.completed_break_prefix() {
            return None;
        }
        let q = |id| checker.unit_expression(id);
        let raw = facts.get(self.start..)?;
        let [a, b, c, d] = raw else {
            return None;
        };
        let split = q(self.site.producer.split);
        let expected = [
            (
                UnitDropPoint::BranchExit {
                    control: split,
                    branch: 0,
                },
                self.site.holder,
                self.thin.as_ref()?.origin,
            ),
            (
                UnitDropPoint::BranchExit {
                    control: split,
                    branch: 1,
                },
                self.site.producer.root,
                prefix.list_value.as_ref()?.origin,
            ),
            (
                UnitDropPoint::BranchExit {
                    control: split,
                    branch: 1,
                },
                self.site.holder,
                self.thin.as_ref()?.origin,
            ),
            (
                UnitDropPoint::CallReturn(q(self.site.producer.terminal)),
                self.site.holder,
                self.thin.as_ref()?.declaration,
            ),
        ];
        let drops = [a, b, c, d].map(|fact| fact.into_unit(checker.source_unit));
        if !drops
            .iter()
            .zip(expected)
            .all(|(fact, (point, symbol, origin))| {
                fact.point() == point
                    && fact.target() == UnitDropTarget::Named(symbol)
                    && fact.value_origin() == origin
                    && !fact.is_conditional_temporary()
            })
        {
            return None;
        }
        Some(BreakCompleted {
            site: self.site,
            source_unit: checker.source_unit,
            drops,
        })
    }
}

impl BreakCompleted {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn origins(
        &self,
    ) -> [UnitExpressionId; 2] {
        [self.site.producer.formation, self.site.producer.factory]
            .map(|id| UnitExpressionId::new(self.source_unit, id))
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn seal(
        self,
        facts: &crate::ownership_checking::callable_provenance::UnitCallableFacts,
        typed: &crate::type_checking::CompilationUnitTypes,
        origins: &std::collections::BTreeMap<
            UnitExpressionId,
            Option<crate::ownership_checking::UnitCallableOrigin>,
        >,
    ) -> Option<crate::ownership_checking::UnitMixedOwnedBreak> {
        let site = self.site;
        let returned = qualified_variants(site.producer, self.source_unit, facts, typed, origins)?;
        let q = |id| UnitExpressionId::new(self.source_unit, id);
        Some(crate::ownership_checking::UnitMixedOwnedBreak {
            scope: UnitStatementId::new(self.source_unit, site.producer.scope),
            provider: site.provider,
            body: UnitStatementId::new(self.source_unit, site.body),
            element: site.element,
            source: site.source,
            initial: q(site.initial),
            holder: site.holder,
            assignment: q(site.assignment),
            taken: q(site.taken),
            selection: q(site.producer.split),
            condition: q(site.producer.condition),
            producers: self.origins(),
            factory: (site.producer.factory_target, returned),
            wrapper: q(site.producer.wrapper),
            bindings: [
                site.producer.root,
                site.producer.child,
                site.producer.holder,
            ],
            terminal: q(site.producer.terminal),
            drops: self.drops,
        })
    }
}
