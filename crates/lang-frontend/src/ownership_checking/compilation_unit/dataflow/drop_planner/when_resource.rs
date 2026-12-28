//! Read-only account of a conditional enum obligation on the rejected product.
//! Not a call receipt, not a replacement drop, and never authority to lower.
use super::*;
use crate::{
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{VariableKind, WhenCondition},
    source::Span,
    type_checking::{UnitItemId, UnitTypeId},
};

/// Source-qualified, two-predecessor resource observation. Ordinary drops
/// precede the optional owner at the *same* lexical exit, never at the join.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedWhenResource {
    pub(in crate::ownership_checking::compilation_unit) marker: UnitOwnershipDeferredFact,
    callable: UnitItemId,
    result_test: Option<UnitExpressionId>,
    bound_test: Option<UnitExpressionId>,
    root: UnitSymbolId,
    original: Span,
    resource: UnitTypeId,
    consumed: usize,
    retained: usize,
    payload: UnitExpressionId,
    continuation: UnitExpressionId,
    following_outputs: Box<[UnitExpressionId]>,
    exit: UnitDropPoint,
    prior: Box<[UnitDropFact]>,
    lexical_callable: Option<lexical_callable::LexicalTake>,
}

impl PreparedWhenResource {
    /// The actual function containing this direct statement.
    pub fn callable(&self) -> UnitItemId {
        self.callable
    }
    /// Actual positive Result condition for an if, never a synthetic selector.
    pub fn result_test(&self) -> Option<UnitExpressionId> {
        self.result_test
    }
    /// Optional observation of the consuming call's bound Result, after the take.
    pub fn bound_test(&self) -> Option<UnitExpressionId> {
        self.bound_test
    }
    /// Source-qualified control expression, without rewriting either form.
    pub fn control(&self) -> UnitExpressionId {
        self.marker.expression()
    }
    /// Immutable incoming parameter or sole local Result owner.
    pub fn root(&self) -> UnitSymbolId {
        self.root
    }
    /// Origin of the exact incoming owner.
    pub fn original(&self) -> Span {
        self.original
    }
    /// Enum subject type before case narrowing.
    pub fn resource(&self) -> UnitTypeId {
        self.resource
    }
    /// Actual continuing source entry which took the payload.
    pub fn consumed_entry(&self) -> usize {
        self.consumed
    }
    /// Actual continuing source entry still holding the enum.
    pub fn retained_entry(&self) -> usize {
        self.retained
    }
    /// The expression observed by take_named, not a callee inferred from the arm.
    pub fn payload(&self) -> UnitExpressionId {
        self.payload
    }
    /// First checked output between the join and the lexical exit.
    pub fn continuation(&self) -> UnitExpressionId {
        self.continuation
    }
    /// Remaining checked outputs in source order, excluding the first effect.
    pub fn following_outputs(&self) -> &[UnitExpressionId] {
        &self.following_outputs
    }
    /// Real lexical exit even when no ordinary owner precedes the optional drop.
    pub fn exit(&self) -> UnitDropPoint {
        self.exit
    }
    /// Reauthenticate the lexical payload's actual calls, projection and
    /// unique ordinary arm Drop. Existing resource rows have no such payload.
    pub(in crate::ownership_checking::compilation_unit) fn matches_lexical_callable(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        drops: &[UnitDropFact],
    ) -> bool {
        self.lexical_callable
            .as_ref()
            .is_none_or(|row| row.matches(typed, drops, self.root))
    }
    /// Identifies the sealed lexical owned-callable take subtype. This is
    /// receipt identity only; host admission must still authenticate its
    /// actual user and builtin Result sources, and validate the view first.
    pub fn has_lexical_callable_take(&self) -> bool {
        self.lexical_callable.is_some()
    }
    /// Exact ordinary facts in emission order, before the conditional owner.
    pub fn ordered_preceding(&self) -> impl Iterator<Item = UnitDropFact> + '_ {
        self.prior.iter().copied()
    }
}

pub(super) struct Candidate {
    control: ExpressionId,
    result_test: Option<UnitExpressionId>,
    bound_test: Option<UnitExpressionId>,
    consumed: usize,
    retained: usize,
    take: ExpressionId,
    root: UnitSymbolId,
    original: Span,
    later: Box<[(UnitSymbolId, Span)]>,
    lexical_callable: Option<lexical_callable::LexicalTake>,
}

impl Candidate {
    pub(super) fn observe(
        checker: &Checker<'_>,
        receiver_index: &std::cell::OnceCell<loan_region::AdmissionIndex>,
        control: ExpressionId,
        (consumed, retained, take): (usize, usize, ExpressionId),
        incoming: &OwnedValue,
        (before, missing, live): (&ValueState, &ValueState, &ValueState),
    ) -> Option<Self> {
        let (root, later) = before.values.split_first()?;
        // OwnedValue equality intentionally omits indexed generations.
        let mut symbols = BTreeSet::from([root.symbol]);
        let mut origins = std::collections::HashSet::from([root.origin]);
        if checker.constant_control
            || !checker.diagnostics.is_empty()
            || root != incoming
            || !matches!((root.scope_depth, later.is_empty()), (0, false) | (1, true))
            || live.values != before.values
            || missing.values.as_slice() != later
            || live
                .values
                .iter()
                .chain(&missing.values)
                .any(|v| v.indexed_generation.is_some())
            || later.iter().any(|v| {
                v.scope_depth != 1
                    || v.indexed_generation.is_some()
                    || !symbols.insert(v.symbol)
                    || !origins.insert(v.origin)
                    || checker
                        .typed
                        .symbol_type(v.symbol)
                        .and_then(|ty| checker.typed.is_resource_type(ty))
                        != Some(true)
            })
            || !matches!((consumed, retained), (0, 1) | (1, 0))
        {
            return None;
        }
        let place = checker.place(take).ok()??;
        if place.root() != root.symbol
            || !checker.consumes_narrowed_case_subject(&place, take)
            || checker.typed.copyability(
                checker
                    .typed
                    .expression_type(checker.unit_expression(take))?,
            ) != Copyability::MoveOnly
        {
            return None;
        }
        if lexical_callable::root_type(checker, checker.typed.symbol_type(root.symbol)?).is_some() {
            if !later.is_empty() {
                return None;
            }
            let lexical_callable =
                lexical_callable::observe(checker, control, (consumed, retained, take), root)?;
            return Some(Self {
                control,
                result_test: None,
                bound_test: None,
                consumed,
                retained,
                take,
                root: root.symbol,
                original: root.origin,
                later: Box::new([]),
                lexical_callable: Some(lexical_callable),
            });
        }
        let ast = checker.parsed.ast();
        let (take_body, retained_body, result_test) =
            match ast.expressions().get(control).ok()?.payload() {
                Expression::When { entries, .. }
                    if entries.len() == 2
                        && checker
                            .typed
                            .when_closed_after(checker.unit_expression(control))
                            == Some(2)
                        && entries.iter().all(|entry| {
                            matches!(
                                entry.conditions.as_slice(),
                                [WhenCondition::TypeTest { negated: false, .. }]
                            )
                        }) =>
                {
                    (entries[consumed].body, Some(entries[retained].body), None)
                }
                // begin_result_test authenticated the declared case and field,
                // finish_result_test observed the exact original transfer.
                Expression::If {
                    condition,
                    then_branch,
                    else_branch: Some(else_branch),
                    ..
                } if later.is_empty()
                    && (consumed, retained) == (0, 1)
                    && matches!(
                        ast.expressions().get(*condition).ok()?.payload(),
                        Expression::TypeTest { negated: false, .. }
                    ) =>
                {
                    (
                        *then_branch,
                        Some(*else_branch),
                        Some(checker.unit_expression(*condition)),
                    )
                }
                _ => return None,
            };
        // Exclude nested, conditional takes. The direct initializer itself took
        // this owner; a later call using its result is not the transfer site.
        let (Statement::Block { elements } | Statement::ControlBody { elements }) =
            ast.statements().get(take_body).ok()?.payload()
        else {
            return None;
        };
        let [binding, use_site, observation @ ..] = elements.as_slice() else {
            return None;
        };
        let Statement::LocalVariable { declaration } =
            ast.statements().get(*binding).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            initializer,
            name,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        if *initializer != take {
            return None;
        }
        let expression = |id| {
            let Statement::Expression { expression } = ast.statements().get(id).ok()?.payload()
            else {
                return None;
            };
            Some(*expression)
        };
        // This later delivery is of the extracted local, never a fabricated
        // consuming call on the enum itself. Only its bound Result may be tested below.
        let extracted = *checker.marker_symbol(*name)?;
        let mut bound_test = None;
        if later.is_empty() {
            // No ordinary drops at the join or before the lexical exit. A
            // nested arm or a different subject must never supply this take.
            let typed = checker.typed;
            let ty = typed.symbol_type(root.symbol)?;
            let UnitTypeKind::Nominal {
                declaration,
                arguments,
            } = typed.types().get(ty)?
            else {
                return None;
            };
            let [ok, _] = arguments.as_slice() else {
                return None;
            };
            let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
            let [first, _] = nominal.type_parameters() else {
                return None;
            };
            let field = typed
                .aggregate_projection(checker.unit_expression(take))?
                .field();
            if *declaration != checker.names.builtin_result_declaration()? {
                return None;
            }
            let success = Some(*ok) == typed.symbol_type(extracted)
                && nominal.enum_cases().iter().any(|case| {
                    matches!(case.payloads(), [p] if p.symbol() == field
                        && matches!(typed.types().get(p.ty()), Some(UnitTypeKind::TypeParameter(param)) if param == first))
                });
            // Keep the existing success receipt unchanged. Only a subjectful
            // when with the independently authenticated actual Err selector may
            // extend the joined local Result lane; the if proof stays Ok-only.
            if !success
                && (result_test.is_some()
                    || !observation.is_empty()
                    || !active_result::active_err_payload(
                        checker,
                        control,
                        (consumed, retained),
                        take,
                        (root.symbol, extracted),
                    ))
            {
                return None;
            }
            let Statement::LocalVariable { declaration } =
                ast.statements().get(*use_site).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                initializer,
                name,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            partial_resource::receiver_move::observe_bound_receiver_move(
                checker,
                receiver_index,
                checker.unit_expression(*initializer),
                extracted,
            )?;
            if !observation.is_empty() {
                let [test] = observation else { return None };
                bound_test = Some(bound_result::bound_result_test(
                    checker,
                    expression(*test)?,
                    *checker.marker_symbol(*name)?,
                    typed
                        .call(checker.unit_expression(*initializer))?
                        .return_type(),
                )?);
            }
        } else {
            if !observation.is_empty() {
                return None;
            }
            partial_resource::observe_normal_resource_move(
                checker,
                checker.unit_expression(expression(*use_site)?),
                extracted,
            )?;
        }
        if let Some(body) = retained_body {
            let output = match ast.statements().get(body).ok()?.payload() {
                Statement::ControlBody { elements } | Statement::Block { elements } => {
                    let [single] = elements.as_slice() else {
                        return None;
                    };
                    expression(*single)?
                }
                _ => expression(body)?,
            };
            partial_resource::static_output(checker, output)?;
        }
        Some(Self {
            control,
            result_test,
            bound_test,
            consumed,
            retained,
            take,
            root: root.symbol,
            original: root.origin,
            later: later.iter().map(|v| (v.symbol, v.origin)).collect(),
            lexical_callable: None,
        })
    }

    // Only on the rejected path, once per source and only for one exact marker.
    pub(super) fn seal(
        &self,
        checker: &Checker<'_>,
        deferred: &[UnitOwnershipDeferredFact],
        facts: &[PlannerDropFact],
    ) -> Option<PreparedWhenResource> {
        let [marker] = deferred else {
            return None;
        };
        if marker.expression() != checker.unit_expression(self.control)
            || marker.reason() != OwnershipDeferredReason::ResourceLifetime
        {
            return None;
        }
        if let Some(take) = &self.lexical_callable {
            return lexical_callable::seal(take, self, checker, *marker, facts);
        }
        let ast = checker.parsed.ast();
        let statements = ast.statements();
        let mut functions = ast.items().iter().filter_map(|(id, node)| {
            let Item::Function {
                parameters,
                form,
                name,
                ..
            } = node.payload()
            else {
                return None;
            };
            let [parameter] = parameters.as_slice() else {
                return None;
            };
            if checker.receiver_context(*name).is_some() {
                return None;
            }
            let body = match form {
                FunctionForm::ImplicitUnitBlock(body)
                | FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                } => *body,
                _ => return None,
            };
            if self.later.is_empty() {
                let Statement::Block { elements } = statements.get(body).ok()?.payload() else {
                    return None;
                };
                let [local, _, _] = elements.as_slice() else {
                    return None;
                };
                let Statement::LocalVariable { declaration } =
                    statements.get(*local).ok()?.payload()
                else {
                    return None;
                };
                let Item::Variable {
                    kind: VariableKind::Val,
                    name,
                    initializer,
                    ..
                } = ast.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                let typed = checker.typed;
                if checker.marker_symbol(*name) != Some(&self.root)
                    || marker_span(*name) != self.original
                    || typed
                        .copyability(typed.symbol_type(*checker.marker_symbol(parameter.name)?)?)
                        != Copyability::Copyable
                {
                    return None;
                }
                let call = checker.unit_expression(*initializer);
                let desc = typed.call(call)?;
                if desc.aborts()
                    || desc.receiver().is_some()
                    || desc.return_type() != typed.symbol_type(self.root)?
                    || checker.call_dispatch.get(&call) != Some(&true)
                    || !checker.entered_calls.contains(&call)
                {
                    return None;
                }
            } else if checker.marker_symbol(parameter.name) != Some(&self.root) {
                return None;
            }
            Some((id, body))
        });
        let (item, body) = functions.next()?;
        if functions.next().is_some() {
            return None;
        }
        let Statement::Block { elements } = statements.get(body).ok()?.payload() else {
            return None;
        };
        let (locals, tail) = elements.split_at_checked(self.later.len().max(1))?;
        let [statement, first, rest @ ..] = tail else {
            return None;
        };
        for (&local, &(symbol, origin)) in locals.iter().zip(&self.later) {
            let Statement::LocalVariable { declaration } = statements.get(local).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            if checker.marker_symbol(*name) != Some(&symbol)
                || marker_span(*name) != origin
                || (locals.len() > 1 && !independent_initializer(checker, *initializer, symbol))
            {
                return None;
            }
        }
        if !matches!(statements.get(*statement).ok()?.payload(), Statement::Expression {expression} if *expression == self.control)
        {
            return None;
        }
        // The original policy still requires the complete literal output suffix.
        let checked_output = |&statement: &StatementId| {
            let Statement::Expression { expression } = statements.get(statement).ok()?.payload()
            else {
                return None;
            };
            partial_resource::static_output(checker, *expression)?;
            Some(checker.unit_expression(*expression))
        };
        let continuation = checked_output(first)?;
        let following_outputs = rest
            .iter()
            .map(checked_output)
            .collect::<Option<Box<[_]>>>()?;
        let point = PlannerDropPoint::AfterStatement(body);
        let mut prior = facts.iter().filter(|fact| fact.point() == point);
        let checked = self.later.iter().rev().map(|&(symbol, origin)| {
            let fact = prior.next()?.into_unit(checker.source_unit);
            (fact
                == UnitDropFact::new(
                    UnitDropPoint::AfterStatement(UnitStatementId::new(checker.source_unit, body)),
                    UnitDropTarget::Named(symbol),
                    origin,
                ))
            .then_some(fact)
        });
        let ordered = checked.collect::<Option<Box<[_]>>>()?;
        let locals = self
            .later
            .iter()
            .map(|&(symbol, _)| symbol)
            .collect::<BTreeSet<_>>();
        if prior.next().is_some()
            || facts.iter().any(|fact| {
                matches!(fact.target(), PlannerDropTarget::Named(symbol)
                if symbol == self.root || (locals.contains(&symbol) && fact.point() != point))
            })
        {
            return None;
        }
        Some(PreparedWhenResource {
            marker: *marker,
            result_test: self.result_test,
            bound_test: self.bound_test,
            callable: UnitItemId::new(checker.source_unit, item),
            root: self.root,
            original: self.original,
            resource: checker.typed.symbol_type(self.root)?,
            consumed: self.consumed,
            retained: self.retained,
            payload: checker.unit_expression(self.take),
            continuation,
            following_outputs,
            exit: UnitDropPoint::AfterStatement(UnitStatementId::new(checker.source_unit, body)),
            prior: ordered,
            lexical_callable: None,
        })
    }
}

mod active_result;
mod bound_result;
mod lexical_callable;
pub(super) use lexical_callable::root_type as lexical_callable_root;

/// Multiple live locals must already be independently formed. No helper,
/// borrowed input, control flow or owner transfer is added to the prefix.
fn independent_initializer(checker: &Checker<'_>, id: ExpressionId, symbol: UnitSymbolId) -> bool {
    let typed = checker.typed;
    let formation = checker.unit_expression(id);
    let Some(construction) = typed.construction(formation) else {
        return false;
    };
    let ast = checker.parsed.ast().expressions();
    let Ok(node) = ast.get(id) else { return false };
    let Expression::Call {
        callee, arguments, ..
    } = node.payload()
    else {
        return false;
    };
    construction.expression() == formation
        && Some(construction.result_type()) == typed.symbol_type(symbol)
        && typed.expression_falls_through(formation) == Some(true)
        && ast
            .get(*callee)
            .is_ok_and(|node| matches!(node.payload(), Expression::Name))
        && arguments.iter().all(|arg| {
            arg.mode_marker.is_none()
                && ast.get(arg.value).is_ok_and(|node| match node.payload() {
                    Expression::Literal(_) => true,
                    Expression::String { parts, .. } => {
                        parts.iter().all(|part| matches!(part, StringPart::Text(_)))
                    }
                    _ => false,
                })
        })
}

#[cfg(test)]
mod a2_baseline_diagnostic;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    const PROGRAM: &str = r#"class R(val n: String) { deinit() { println("drop " + this.n) } }
enum class Msg { Two(a: R, b: R), Live(other: R) }
fun keep(own r: R): Unit { println("keep " + r.n) }
fun take(own m: Msg): Unit {
    val tail = R("tail")
    when (m) {
        is Msg.Two -> { val a = m.a; keep(a) }
        is Msg.Live -> println("live")
    }
    println("after when")
}
"#;

    #[test]
    fn when_resource_provenance_uses_actual_entries_and_lexical_exit_without_authority() {
        let swapped = PROGRAM.replace(
            "is Msg.Two -> { val a = m.a; keep(a) }\n        is Msg.Live -> println(\"live\")",
            "is Msg.Live -> println(\"live\")\n        is Msg.Two -> { val a = m.a; keep(a) }",
        );
        for (text, consumed) in [(PROGRAM, 0), (swapped.as_str(), 1)] {
            let fixture = Fixture::standard_source("when.ko", text, false);
            let owned = fixture.shared();
            let row = owned
                .deferred_when_resource(&fixture.typed)
                .expect("deferred typed evidence");
            assert_eq!(row.consumed_entry(), consumed);
            assert_eq!(row.retained_entry(), 1 - consumed);
            assert_eq!(row.root(), fixture.symbol(0, "m"));
            assert_eq!(
                row.payload(),
                UnitExpressionId::new(fixture.source(0), fixture.expression(0, "m.a"))
            );
            assert_eq!(
                row.continuation(),
                UnitExpressionId::new(
                    fixture.source(0),
                    fixture.expression(0, r#"println("after when")"#)
                )
            );
            assert_eq!(
                row.ordered_preceding().next().unwrap().target(),
                UnitDropTarget::Named(fixture.local(0, "tail"))
            );
            assert!(matches!(row.exit(), UnitDropPoint::AfterStatement(_)));
            assert_eq!(fixture.sources.slice(row.original()), Ok("m"));
            let foreign = Fixture::standard_source("when.ko", text, false);
            assert!(owned.deferred_when_resource(&foreign.typed).is_none());
            assert!(
                owned
                    .checked_partial_resource_callers(&fixture.typed)
                    .is_none()
            );
            assert_eq!(owned.checked_when_resource(&fixture.typed), Some(row));
            assert!(owned.validate().is_err());
        }
    }

    const LIST_HELPER: &str = r#"
fun visit(items: List<Int>): Unit {
    for (_ in items) { println("visit") }
}
"#;

    #[test]
    fn when_resource_provenance_keeps_independent_iteration_but_not_other_markers() {
        let text = format!("{PROGRAM}{LIST_HELPER}");
        let fixture = Fixture::standard_source("when.ko", &text, false);
        let owned = fixture.shared();
        assert_eq!(owned.iterations().len(), 1);
        let row = owned
            .checked_when_resource(&fixture.typed)
            .expect("sole sealed when");
        assert_eq!(owned.deferred(), &[row.marker]);
        assert!(owned.validate().is_err());

        let parts = fixture.prepublication_parts();
        let mut incomplete = fixture.dataflow(&parts);
        incomplete.deferred.clear();
        let missing = fixture.publish(parts, incomplete);
        assert!(missing.checked_when_resource(&fixture.typed).is_none());
        assert!(missing.validate().is_err());

        for extra in [false, true] {
            let parts = fixture.prepublication_parts();
            let mut flow = fixture.dataflow(&parts);
            let row = flow.when_observation.as_deref().expect("real planner row");
            assert_eq!(flow.deferred, [row.marker]);
            assert_eq!(flow.iterations.len(), 1);
            let foreign = UnitOwnershipDeferredFact::new(
                row.continuation(),
                OwnershipDeferredReason::ResourceLifetime,
            );
            if extra {
                flow.deferred.push(foreign);
            } else {
                flow.deferred[0] = foreign;
            }
            let markers = flow.deferred.clone();
            let refused = fixture.publish(parts, flow);
            assert_eq!(refused.deferred(), markers.as_slice());
            assert!(refused.iterations().is_empty());
            assert!(refused.checked_when_resource(&fixture.typed).is_none());
            assert!(refused.validate().is_err());
        }
    }

    #[test]
    fn when_resource_provenance_never_covers_two_independent_sources() {
        let left = format!("package left\n{PROGRAM}");
        let right = format!("package right\n{PROGRAM}");
        let fixture = Fixture::new(&[("left/a.ko", &left), ("right/b.ko", &right)]);
        let owned = fixture.shared();
        assert_eq!(owned.deferred().len(), 2);
        assert_ne!(
            owned.deferred()[0].expression().source_unit(),
            owned.deferred()[1].expression().source_unit()
        );
        assert!(owned.checked_when_resource(&fixture.typed).is_none());
        assert!(owned.validate().is_err());
    }

    #[test]
    fn when_resource_provenance_seals_the_entire_ordered_output_suffix() {
        let source = PROGRAM.replace(
            r#"println("after when")"#,
            r#"println("after when"); println("again"); println("last")"#,
        );
        let fixture = Fixture::standard_source("when.ko", &source, false);
        let owned = fixture.shared();
        let row = owned
            .checked_when_resource(&fixture.typed)
            .expect("sealed suffix");
        let call = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        assert_eq!(row.continuation(), call(r#"println("after when")"#));
        assert_eq!(
            row.following_outputs(),
            &[call(r#"println("again")"#), call(r#"println("last")"#)]
        );
        assert_eq!(
            row.ordered_preceding().next().unwrap().target(),
            UnitDropTarget::Named(fixture.local(0, "tail"))
        );
        assert_eq!(owned.deferred(), &[row.marker]);
        assert!(owned.validate().is_err());
    }

    #[test]
    fn when_resource_provenance_requires_every_prior_drop_in_reverse_order() {
        let text = PROGRAM.replace(
            r#"val tail = R("tail")"#,
            r#"val one = R("one"); val two = R("two"); val tail = R("tail")"#,
        );
        let fixture = Fixture::standard_source("when.ko", &text, false);
        let owned = fixture.shared();
        let row = owned
            .checked_when_resource(&fixture.typed)
            .expect("ordered exit");
        assert!(
            row.ordered_preceding()
                .map(|drop| drop.target())
                .eq(["tail", "two", "one"]
                    .map(|name| UnitDropTarget::Named(fixture.local(0, name))))
        );
        let point = row.exit();
        for damage in 0..6 {
            let parts = fixture.prepublication_parts();
            let mut flow = fixture.dataflow(&parts);
            let indices = flow
                .drops
                .iter()
                .enumerate()
                .filter_map(|(i, drop)| (drop.point() == point).then_some(i))
                .collect::<Vec<_>>();
            let &[first, second, third] = indices.as_slice() else {
                panic!("three original rows")
            };
            let original = flow.drops[first];
            match damage {
                0 => flow.drops.swap(second, third),
                1 => {
                    flow.drops.remove(second);
                }
                2 => flow.drops[second] = original,
                3 => {
                    flow.drops[second] = UnitDropFact::new(
                        point,
                        flow.drops[second].target(),
                        original.value_origin(),
                    )
                }
                4 => flow.drops.push(original),
                _ => flow.drops.push(UnitDropFact::new(
                    UnitDropPoint::AfterExpression(row.continuation()),
                    original.target(),
                    original.value_origin(),
                )),
            }
            let damaged = fixture.publish(parts, flow);
            assert!(
                damaged.checked_when_resource(&fixture.typed).is_none(),
                "{damage}"
            );
            assert!(damaged.validate().is_err());
        }
    }

    #[test]
    fn when_resource_provenance_does_not_cover_dynamic_or_mutable_extra_owners() {
        for prefix in [
            r#"var extra = R("extra")"#,
            r#"val extra = make()"#,
            r#"val extra = if (true) R("left") else R("right")"#,
        ] {
            let text = PROGRAM.replace("val tail =", &format!("{prefix}; val tail ="))
                + "\nfun make(): R = R(\"extra\")\n";
            let fixture = Fixture::standard_source("when.ko", &text, false);
            let owned = fixture.shared();
            assert!(
                owned.deferred_when_resource(&fixture.typed).is_none(),
                "{prefix}"
            );
            assert!(owned.validate().is_err());
        }
    }

    #[test]
    fn when_resource_provenance_rejects_reuse_or_unaccounted_suffix() {
        // A certified first and last statement cannot cover an unknown middle
        // call, an additional owner, a control transfer or a use after move.
        for suffix in [
            "",
            r#"println("first"); opaque(); println("last")"#,
            r#"println("first"); val extra = R("extra"); println("last")"#,
            r#"println("first"); return"#,
            r#"println("first"); take(m)"#,
        ] {
            let mut source = PROGRAM.replace(r#"println("after when")"#, suffix);
            source.push_str("\nfun opaque(): Unit { println(\"opaque\") }\n");
            let fixture = Fixture::standard_source("when.ko", &source, false);
            let owned = fixture.shared();
            assert!(
                owned.deferred_when_resource(&fixture.typed).is_none(),
                "{suffix}"
            );
            if suffix.contains("opaque()") {
                assert!(owned.diagnostics().is_empty());
                assert!(matches!(owned.deferred(), [fact]
                    if fact.reason() == OwnershipDeferredReason::ResourceLifetime));
            }
            assert!(owned.validate().is_err(), "{suffix}");
        }
    }
}

#[cfg(test)]
mod active_result_tests;
