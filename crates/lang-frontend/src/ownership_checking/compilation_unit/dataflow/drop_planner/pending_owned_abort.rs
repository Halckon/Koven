//! Private checked-side witness of guarded owning operand disposal; not a callable ABI.
use super::*;
#[cfg(test)]
use crate::ownership_checking::UnitDropPoint;
use crate::{
    name_resolution::{DeclarationId, SymbolKind},
    ownership_checking::UnitDropTarget,
    parser::LiteralKind,
    type_checking::{
        BuiltinType, IntrinsicTypeConstructor, ParameterMode, UnitCallTarget, UnitTypeKind,
    },
};
use std::sync::Arc;

#[derive(Debug, PartialEq, Eq)]
struct Slot {
    formation: UnitExpressionId,
    moved: OwnedValue,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Carrier {
    call: UnitExpressionId,
    operand: UnitExpressionId,
    target: DeclarationId,
    scalar: UnitExpressionId,
    exit: UnitExpressionId,
    slots: [Slot; 2],
}

/// Exact typed handoff for two concrete owning callback arms and a later bare return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitPendingOwnedCallable {
    carrier: Arc<Carrier>,
    environment: UnitDropFact,
}

impl UnitPendingOwnedCallable {
    /// Outer call, selecting If, its first operand, second operand, and bare Return.
    pub fn points(
        &self,
    ) -> (
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
        UnitExpressionId,
    ) {
        let c = &self.carrier;
        (c.call, c.operand, c.operand, c.scalar, c.exit)
    }

    /// Concrete formations and the actual captured owner moved in each (then, else).
    pub fn arms(&self) -> [(UnitExpressionId, UnitSymbolId); 2] {
        self.carrier
            .slots
            .each_ref()
            .map(|slot| (slot.formation, slot.moved.symbol))
    }

    /// Exact selected direct declaration; neither a guessed lambda nor a view ABI.
    pub fn target(&self) -> DeclarationId {
        self.carrier.target
    }

    /// Original whole pending owner at the real Return; no reconstructed slot rows.
    pub const fn early_drop(&self) -> &UnitDropFact {
        &self.environment
    }
}

struct Reaching {
    call: UnitExpressionId,
    operand: UnitExpressionId,
    target: DeclarationId,
    scalar: UnitExpressionId,
    exit: UnitExpressionId,
    formations: [UnitExpressionId; 2],
    symbols: [UnitSymbolId; 2],
    takes: [Option<OwnedValue>; 2],
    committed: [bool; 2],
    invalid: bool,
}

#[derive(Default)]
pub(super) struct Tracker {
    recovering: Option<Reaching>,
    abort: BTreeMap<UnitExpressionId, Option<UnitPendingOwnedCallable>>,
    normal: BTreeMap<UnitExpressionId, Option<Arc<Carrier>>>,
}

fn literal(checker: &Checker<'_>, mut expression: ExpressionId) -> Option<ExpressionId> {
    loop {
        match checker
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .ok()?
            .payload()
        {
            Expression::Lambda { .. } => return Some(expression),
            Expression::Group { expression: inner } => expression = *inner,
            _ => return None,
        }
    }
}

impl Tracker {
    pub(super) fn begin(
        &mut self,
        checker: &Checker<'_>,
        call: ExpressionId,
        operand: ExpressionId,
    ) -> bool {
        let site = || {
            let call = checker.unit_expression(call);
            let typed = checker.typed.call(call)?;
            let UnitCallTarget::Declaration(target) = typed.target() else {
                return None;
            };
            let [first, second] = typed.arguments() else {
                return None;
            };
            let kind = |type_id| checker.typed.types().get(type_id);
            let unit = |type_id| {
                matches!(
                    kind(type_id),
                    Some(UnitTypeKind::Builtin(BuiltinType::Unit))
                )
            };
            if typed.aborts()
                || !typed.instance().type_arguments().is_empty()
                || typed.receiver().is_some()
                || !unit(typed.return_type())
                || first.argument_index() != 0
                || first.parameter_index() != 0
                || second.argument_index() != 1
                || second.parameter_index() != 1
                || first.mode() != ParameterMode::Value
                || second.mode() != ParameterMode::Borrow
                || !matches!(kind(first.parameter_type()), Some(UnitTypeKind::Function { move_only: true, parameters, return_type }) if parameters.is_empty() && unit(*return_type))
                || !matches!(
                    kind(second.parameter_type()),
                    Some(UnitTypeKind::Builtin(BuiltinType::Int))
                )
            {
                return None;
            }
            let ast = checker.parsed.ast();
            let Expression::Call { arguments, .. } =
                ast.expressions().get(call.expression()).ok()?.payload()
            else {
                return None;
            };
            let [arg0, arg1] = arguments.as_slice() else {
                return None;
            };
            if arg0.named_prefix.is_some()
                || arg1.named_prefix.is_some()
                || arg0.mode_marker.is_some()
                || arg1.mode_marker.is_some()
                || arg0.value != operand
            {
                return None;
            }
            let tail = |id| {
                let node = ast.statements().get(id).ok()?;
                let element = match node.payload() {
                    Statement::ControlBody { elements } => {
                        let [one] = elements.as_slice() else {
                            return None;
                        };
                        ast.statements().get(*one).ok()?.payload()
                    }
                    other => other,
                };
                let Statement::Expression { expression } = element else {
                    return None;
                };
                Some(*expression)
            };
            let Expression::If {
                condition: early_guard,
                then_branch: early,
                else_branch: Some(normal),
                ..
            } = ast.expressions().get(arg1.value).ok()?.payload()
            else {
                return None;
            };
            let exit = tail(*early)?;
            if !matches!(
                ast.expressions().get(exit).ok()?.payload(),
                Expression::Return { value: None, .. }
            ) || !matches!(
                ast.expressions().get(tail(*normal)?).ok()?.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            ) {
                return None;
            }
            let parameter = |id| {
                let node = ast.expressions().get(id).ok()?;
                if !matches!(node.payload(), Expression::Name) {
                    return None;
                }
                let symbol = checker.reference_symbol(node.span())?;
                (checker.symbol_kind(symbol) == Some(SymbolKind::ValueParameter)
                    && checker.typed.symbol_type(symbol).is_some_and(|ty| {
                        matches!(kind(ty), Some(UnitTypeKind::Builtin(BuiltinType::Boolean)))
                    }))
                .then_some(symbol)
            };
            let Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            } = ast.expressions().get(operand).ok()?.payload()
            else {
                return None;
            };
            if parameter(*condition)? == parameter(*early_guard)? {
                return None;
            }
            let arm = |id| {
                let statement = ast.statements().get(id).ok()?;
                let element = match statement.payload() {
                    Statement::Block { elements } | Statement::ControlBody { elements } => {
                        let [one] = elements.as_slice() else {
                            return None;
                        };
                        ast.statements().get(*one).ok()?.payload()
                    }
                    other => other,
                };
                let Statement::Expression { expression } = element else {
                    return None;
                };
                let formation = literal(checker, *expression)?;
                let mut captures = checker.captures_of(formation);
                let fact = captures.next()?;
                let UnitClosureCaptureSource::Symbol(source) = fact.source() else {
                    return None;
                };
                if captures.next().is_some()
                    || !matches!(kind(fact.ty()), Some(UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::List, arguments
                    }) if matches!(arguments.as_slice(), [element] if matches!(kind(*element), Some(UnitTypeKind::Builtin(BuiltinType::Int)))))
                    || fact.mode() != ClosureCaptureMode::Owned
                    || fact.effect() != ClosureCaptureEffect::Move
                {
                    return None;
                }
                Some((checker.unit_expression(formation), source))
            };
            let [(first, xs), (second, ys)] = [arm(*then_branch)?, arm(*other)?];
            if first == second || xs == ys {
                return None;
            }
            Some(Reaching {
                call,
                operand: checker.unit_expression(operand),
                target,
                scalar: checker.unit_expression(arg1.value),
                exit: checker.unit_expression(exit),
                formations: [first, second],
                symbols: [xs, ys],
                takes: [None, None],
                committed: [false, false],
                invalid: false,
            })
        };
        if self.recovering.is_some() {
            return false;
        }
        self.recovering = site();
        self.recovering.is_some()
    }

    pub(super) fn take(&mut self, formation: ExpressionId, slot: usize, moved: &OwnedValue) {
        let Some(active) = &mut self.recovering else {
            return;
        };
        let Some(arm) = active
            .formations
            .iter()
            .position(|id| id.expression() == formation)
        else {
            active.invalid = true;
            return;
        };
        if slot != 0 || moved.symbol != active.symbols[arm] || active.takes[arm].is_some() {
            active.invalid = true;
        } else {
            active.takes[arm] = Some(moved.clone());
        }
    }

    pub(super) fn edge(
        &mut self,
        checker: &Checker<'_>,
        branch: ExpressionId,
        side: usize,
        tail: Option<ExpressionId>,
        state: &ValueState,
    ) {
        let Some(active) = self
            .recovering
            .as_mut()
            .filter(|active| active.operand.expression() == branch)
        else {
            return;
        };
        if side >= active.formations.len() {
            active.invalid = true;
            return;
        }
        if literal(checker, tail.unwrap_or(branch)) != Some(active.formations[side].expression())
            || active.takes[side].is_none()
            || state.position(active.symbols[side]).is_some()
            || active.committed[side]
        {
            active.invalid = true;
        } else {
            active.committed[side] = true;
        }
    }

    pub(super) fn attach(&mut self, continues: bool) -> Option<Arc<Carrier>> {
        let observed = self.recovering.take()?;
        if !continues || observed.invalid || observed.committed != [true, true] {
            return None;
        }
        let [Some(xs), Some(ys)] = observed.takes else {
            return None;
        };
        Some(Arc::new(Carrier {
            call: observed.call,
            operand: observed.operand,
            target: observed.target,
            scalar: observed.scalar,
            exit: observed.exit,
            slots: [
                Slot {
                    formation: observed.formations[0],
                    moved: xs,
                },
                Slot {
                    formation: observed.formations[1],
                    moved: ys,
                },
            ],
        }))
    }

    pub(super) fn abandoned(
        &mut self,
        checker: &Checker<'_>,
        call: ExpressionId,
        operand: ExpressionId,
        point: PlannerDropPoint,
        carrier: &Arc<Carrier>,
        appended: &[PlannerDropFact],
    ) {
        let PlannerDropPoint::ControlTransfer(at) = point else {
            return;
        };
        if !checker
            .parsed
            .ast()
            .expressions()
            .get(at)
            .is_ok_and(|node| matches!(node.payload(), Expression::Return { value: None, .. }))
            || checker.unit_expression(at) != carrier.exit
            || checker.unit_expression(call) != carrier.call
            || checker.unit_expression(operand) != carrier.operand
        {
            return;
        }
        let [row] = appended else {
            return;
        };
        let row = row.into_unit(checker.source_unit);
        if row.point() != point.into_unit(checker.source_unit)
            || row.target() != UnitDropTarget::Temporary(carrier.operand)
        {
            return;
        }
        self.abort
            .entry(carrier.call)
            .and_modify(|prior| *prior = None)
            .or_insert_with(|| {
                Some(UnitPendingOwnedCallable {
                    carrier: carrier.clone(),
                    environment: row,
                })
            });
    }

    pub(super) fn delivered(
        &mut self,
        checker: &Checker<'_>,
        call: ExpressionId,
        operand: ExpressionId,
        point: PlannerDropPoint,
        carrier: &Arc<Carrier>,
    ) {
        if point == PlannerDropPoint::CallReturn(call)
            && checker.unit_expression(call) == carrier.call
            && checker.unit_expression(operand) == carrier.operand
        {
            self.normal
                .entry(carrier.call)
                .and_modify(|prior| *prior = None)
                .or_insert_with(|| Some(carrier.clone()));
        }
    }

    pub(super) fn into_plans(self) -> Vec<UnitPendingOwnedCallable> {
        self.abort
            .into_iter()
            .filter_map(|(call, plan)| {
                let plan = plan?;
                let delivered = self.normal.get(&call)?.as_ref()?;
                Arc::ptr_eq(&plan.carrier, delivered).then_some(plan)
            })
            .collect()
    }
}

#[test]
fn validated_unit_seals_actual_pending_owned_dispatch_and_abandonment() {
    use crate::ownership_checking::{UnitLoweringFacts, compilation_unit::formed_tests::Fixture};
    const TEXT: &str = "fun read(xs: List<Int>) {}\nfun invoke(own f: move () -> Unit, n: Int) { val used = f() }\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, early: Boolean) { val used = invoke(if (flag) (move { read(xs) }) else (move { read(ys) }), if (early) return else 0) }";
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("pending-owned-abort.ko", TEXT, rooted);
        let q = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        let facts = fixture.shared();
        let validated = facts
            .validate()
            .expect("valid source and ownership; backend ABI separate");
        let owned = validated.ownership();
        let plans: Vec<_> = owned.pending_owned_aborts.values().collect();
        let [plan] = plans.as_slice() else {
            panic!(
                "one complete validated pending-owned handoff: {:?}",
                owned.pending_owned_aborts
            );
        };
        let call = q(
            "invoke(if (flag) (move { read(xs) }) else (move { read(ys) }), if (early) return else 0)",
        );
        let argument = q("if (flag) (move { read(xs) }) else (move { read(ys) })");
        let scalar = q("if (early) return else 0");
        assert_eq!(owned.pending_owned_callable_at(call), Some(*plan),);
        assert_eq!(
            plan.points(),
            (call, argument, argument, scalar, q("return"))
        );
        assert!(owned.pending_owned_callable_at(scalar).is_none());

        let typed_call = fixture
            .typed
            .types()
            .call(call)
            .expect("actual selected invoke");
        assert_eq!(
            typed_call.target(),
            UnitCallTarget::Declaration(plan.target())
        );
        let [first, _] = typed_call.arguments() else {
            panic!("actual callable plus scalar argument mapping");
        };
        assert_eq!((first.argument_index(), first.parameter_index()), (0, 0));
        assert_eq!(first.mode(), crate::type_checking::ParameterMode::Value);
        assert!(owned.call_site_was_entered(call));
        assert!(owned.call_argument_completed(argument));
        assert_eq!(owned.call_may_dispatch(call), Some(true));
        assert_eq!(plan.carrier.call, call);
        assert_eq!(plan.carrier.operand, argument);
        assert_eq!(
            plan.environment.point(),
            UnitDropPoint::ControlTransfer(q("return"))
        );
        assert_eq!(
            plan.environment.target(),
            UnitDropTarget::Temporary(argument)
        );
        for (side, (text, name)) in [("move { read(xs) }", "xs"), ("move { read(ys) }", "ys")]
            .into_iter()
            .enumerate()
        {
            let formation = q(text);
            let captures: Vec<_> = owned.captures_of(formation).collect();
            let [capture] = captures.as_slice() else {
                panic!("one actual slot");
            };
            let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
                panic!("actual typed owner");
            };
            assert_eq!(plan.arms()[side], (formation, symbol));
            let moved = &plan.carrier.slots[side].moved;
            assert_eq!(fixture.sources.slice(moved.origin), Ok(name));
            assert_eq!(
                moved.declaration.start(),
                TEXT.find(&format!("own {name}")).unwrap() + 4
            );
        }
        for (side, (_, unselected)) in plan.arms().into_iter().rev().enumerate() {
            let rows = owned
                .drops()
                .iter()
                .filter(|row| {
                    row.point()
                        == UnitDropPoint::BranchExit {
                            control: argument,
                            branch: side,
                        }
                })
                .collect::<Vec<_>>();
            let [row] = rows.as_slice() else {
                panic!("exactly one real unselected owner drop: {rows:?}")
            };
            assert_eq!(row.target(), UnitDropTarget::Named(unselected));
            assert!(!owned.drops().iter().any(|row| row.point()
                == UnitDropPoint::BranchEntry {
                    control: argument,
                    branch: side
                }));
        }
        assert!(
            !owned
                .drops()
                .iter()
                .any(|row| row.point() == UnitDropPoint::CallReturn(call))
        );
        assert_eq!(
            owned
                .drops()
                .iter()
                .filter(|row| row.point() == plan.environment.point())
                .collect::<Vec<_>>(),
            [&plan.environment]
        );

        let normal_only = TEXT.replace("if (early) return else 0", "0");
        let normal_only =
            Fixture::standard_source("pending-owned-normal.ko", &normal_only, rooted).shared();
        assert!(
            normal_only
                .validate()
                .unwrap()
                .ownership()
                .pending_owned_aborts
                .is_empty()
        );

        let own_scalar = TEXT.replace("n: Int", "own n: Int");
        let own_scalar =
            Fixture::standard_source("pending-owned-own-scalar.ko", &own_scalar, rooted).shared();
        assert!(
            own_scalar
                .validate()
                .unwrap()
                .ownership()
                .pending_owned_aborts
                .is_empty()
        );

        let invalid = TEXT.replace(
            "if (early) return else 0) }",
            "if (early) return else 0)\nread(xs) }",
        );
        let invalid =
            Fixture::standard_source("pending-owned-invalid.ko", &invalid, rooted).shared();
        assert!(!invalid.diagnostics().is_empty());
        assert!(invalid.pending_owned_aborts.is_empty());
        assert!(invalid.validate().is_err());
    }
}
