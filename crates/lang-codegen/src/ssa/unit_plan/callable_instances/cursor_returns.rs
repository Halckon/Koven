//! SPEC-1491: actual callee's closed field-return source evidence, once per declaration.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitReferenceTarget,
    ownership_checking::{BorrowReturnOriginFact, UnitLoanTarget},
    parser::{FunctionBody, FunctionForm},
    type_checking::{
        BorrowReturnOrigin, UnitAggregateProjectionDescriptor, UnitAggregateProjectionReceiver,
    },
};
use std::collections::{HashMap, HashSet};

type Fact = BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>;
type Paths = HashMap<UnitExpressionId, Vec<UnitSymbolId>>;

// Actual immutable Unit roster, indexed once for the entire cursor-return
// freeze. Duplicate source-qualified keys are ambiguous, never first-wins.
struct ProjectionRows(HashMap<UnitExpressionId, Option<UnitAggregateProjectionDescriptor>>);

impl ProjectionRows {
    fn new(records: &[UnitAggregateProjectionDescriptor]) -> Self {
        #[cfg(test)]
        tests::record_projection_work(0);
        let mut rows = HashMap::with_capacity(records.len());
        for row in records.iter().copied() {
            #[cfg(test)]
            tests::record_projection_work(1);
            rows.entry(row.expression())
                .and_modify(|prior| *prior = None)
                .or_insert(Some(row));
        }
        Self(rows)
    }

    fn get(&self, expression: UnitExpressionId) -> Option<UnitAggregateProjectionDescriptor> {
        #[cfg(test)]
        tests::record_projection_work(2);
        self.0.get(&expression).copied().flatten()
    }
}

impl UnitCallablePlan {
    pub(in crate::ssa) fn cursor_initializer_formal(
        &self,
        declaration: DeclarationId,
    ) -> Option<UnitSymbolId> {
        self.cursor_initializer_returns.get(&declaration).copied()
    }

    pub(in crate::ssa) fn cursor_projection_formal(
        &self,
        declaration: DeclarationId,
    ) -> Option<UnitSymbolId> {
        self.cursor_projection_returns.get(&declaration).copied()
    }
}

impl CallablePlanner<'_> {
    pub(super) fn freeze_cursor_projection_returns(&mut self) {
        let targets: BTreeSet<_> = self
            .owned
            .borrow_results()
            .rebinds()
            .iter()
            .filter_map(|fact| fact.source_loan())
            .chain(self.owned.borrow_results().bindings().iter().filter(|fact| {
                fact.is_cursor() && fact.parent().is_none() && matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root() && self.owned.formed_owned_locals().binary_search(&place.root()).is_ok())
            }).filter_map(|fact| fact.source_loan()))
            .filter_map(|source| {
                let call = self.typed.call(source.call())?;
                match call.target() {
                    UnitCallTarget::Declaration(id) => Some(id),
                    _ => None,
                }
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        let projections = ProjectionRows::new(self.typed.aggregate_projections());
        let mut by_marker: HashMap<Span, Vec<&Fact>> = HashMap::new();
        for row in self.owned.borrow_return_origins() {
            by_marker
                .entry(row.declaration_span())
                .or_default()
                .push(row);
        }
        for declaration in targets {
            let target = UnitCallableTarget::Declaration(declaration);
            let Some(template) = self
                .by_target
                .get(&target)
                .and_then(|i| self.templates.get(*i))
            else {
                continue;
            };
            let Some(parsed) = self.parsed.get(template.source_unit.index()) else {
                continue;
            };
            let Some(signature) = unit_callable_signature(self.typed, target) else {
                continue;
            };
            let Some(contract) = signature.borrow_return() else {
                continue;
            };
            let [formal] = signature.parameters() else {
                continue;
            };
            let Some(symbol) = formal.symbol() else {
                continue;
            };
            if signature.receiver().is_some()
                || !signature.type_parameters().is_empty()
                || formal.mode() != ParameterMode::Borrow
                || symbol.source_unit() != template.source_unit
                || contract.origin() != BorrowReturnOrigin::Parameter(0)
            {
                continue;
            }
            let Some(expected) = expected_paths(
                parsed,
                self.names,
                &projections,
                template.source_unit,
                template.item,
                symbol,
            ) else {
                continue;
            };
            if by_marker.get(&contract.marker_span()).is_some_and(|rows| {
                exact_rows(
                    &expected,
                    symbol,
                    rows.iter().map(|row| (row.expression(), row.origin())),
                )
            }) {
                self.plan
                    .cursor_projection_returns
                    .insert(declaration, symbol);
                // The initializer slice is narrower than rebind: one unwrapped
                // direct expression-body field from the already checked formal.
                if expected.len() == 1
                    && expected.values().all(|path| path.len() == 1)
                    && parsed
                        .ast()
                        .items()
                        .get(template.item)
                        .ok()
                        .is_some_and(|node| {
                            matches!(
                                node.payload(),
                                Item::Function {
                                    form: FunctionForm::Explicit {
                                        body: FunctionBody::Expression { .. },
                                        ..
                                    },
                                    ..
                                }
                            )
                        })
                {
                    self.plan
                        .cursor_initializer_returns
                        .insert(declaration, symbol);
                }
            }
        }
    }
}

// AST, typed receiver/field identity and complete published marker rows agree exactly.
fn expected_paths(
    parsed: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    projections: &ProjectionRows,
    unit: SourceUnitId,
    mut item: ItemId,
    formal: UnitSymbolId,
) -> Option<Paths> {
    let ast = parsed.ast();
    let body = loop {
        match ast.items().get(item).ok()?.payload() {
            Item::Modified { declaration, .. } => item = *declaration,
            Item::Function {
                form: FunctionForm::Explicit { body, .. },
                ..
            } => break *body,
            _ => return None,
        }
    };
    let operands = match body {
        FunctionBody::Expression { expression, .. } => vec![expression],
        FunctionBody::Block(block) => explicit_returns(parsed, block)?,
        FunctionBody::Absent => return None,
    };
    let mut paths = HashMap::new();
    for operand in operands {
        let actual = UnitExpressionId::new(unit, operand);
        let path = field_path(parsed, names, projections, actual, formal)?;
        if paths.insert(actual, path).is_some() {
            return None;
        }
    }
    (!paths.is_empty()).then_some(paths)
}

// Direct expression returns and explicit returns in closed ordinary blocks/ifs.
// Other bodies cannot hide an unevidenced return in this narrow source proof.
fn explicit_returns(parsed: &ParsedFile, body: StatementId) -> Option<Vec<ExpressionId>> {
    let ast = parsed.ast();
    let mut pending = vec![body];
    let mut returns = Vec::new();
    while let Some(statement) = pending.pop() {
        match ast.statements().get(statement).ok()?.payload() {
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                pending.extend(elements.iter().rev().copied());
            }
            Statement::Expression { expression } => {
                match ast.expressions().get(*expression).ok()?.payload() {
                    Expression::Return {
                        value: Some(value), ..
                    } => returns.push(*value),
                    Expression::If {
                        condition,
                        then_branch,
                        else_branch,
                        ..
                    } if closed_condition(parsed, *condition) => {
                        pending.extend(else_branch.iter().copied());
                        pending.push(*then_branch);
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    Some(returns)
}

fn closed_condition(parsed: &ParsedFile, condition: ExpressionId) -> bool {
    let ast = parsed.ast();
    let mut pending = vec![condition];
    while let Some(id) = pending.pop() {
        let Ok(node) = ast.expressions().get(id) else {
            return false;
        };
        match node.payload() {
            Expression::Name | Expression::Literal(_) => {}
            Expression::Member {
                receiver,
                safe: false,
                ..
            } => pending.push(*receiver),
            Expression::Group { expression }
            | Expression::Prefix {
                operand: expression,
                ..
            } => pending.push(*expression),
            Expression::Binary { left, right, .. } => pending.extend([*left, *right]),
            _ => return false,
        }
    }
    true
}

fn field_path(
    parsed: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    projections: &ProjectionRows,
    mut current: UnitExpressionId,
    formal: UnitSymbolId,
) -> Option<Vec<UnitSymbolId>> {
    let ast = parsed.ast();
    let mut path = Vec::new();
    loop {
        let node = ast.expressions().get(current.expression()).ok()?;
        match node.payload() {
            Expression::Member {
                receiver,
                safe: false,
                ..
            } => {
                let projection = projections.get(current)?;
                let next = UnitExpressionId::new(current.source_unit(), *receiver);
                if projection.expression() != current
                    || projection.receiver() != UnitAggregateProjectionReceiver::Expression(next)
                {
                    return None;
                }
                path.push(projection.field());
                current = next;
            }
            Expression::Name => {
                let [reference] = names
                    .names()
                    .references_at(current.source_unit(), node.span())
                else {
                    return None;
                };
                if *reference.target() != UnitReferenceTarget::Symbol(formal) || path.is_empty() {
                    return None;
                }
                path.reverse();
                return Some(path);
            }
            _ => return None,
        }
    }
}

fn exact_rows<'a>(
    expected: &Paths,
    formal: UnitSymbolId,
    actual: impl IntoIterator<Item = (UnitExpressionId, &'a UnitLoanTarget)>,
) -> bool {
    let mut observed = HashSet::new();
    for (expression, origin) in actual {
        let UnitLoanTarget::Place(place) = origin else {
            return false;
        };
        let Some(path) = expected.get(&expression) else {
            return false;
        };
        if place.root() != formal
            || Some(path.as_slice()) != place.as_field_path()
            || !observed.insert(expression)
        {
            return false;
        }
    }
    !expected.is_empty() && observed.len() == expected.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::name_resolution::SymbolKind;
    use std::cell::Cell;

    // Opt-in thread-local counters, scoped to a single actual production
    // planner invocation. Other tests (including parallel test threads)
    // neither contribute nor receive counts.
    thread_local! {
        static PROJECTION_WORK: Cell<Option<[usize; 3]>> = const { Cell::new(None) };
    }

    pub(super) fn record_projection_work(slot: usize) {
        PROJECTION_WORK.with(|cell| {
            if let Some(mut counts) = cell.get() {
                counts[slot] += 1;
                cell.set(Some(counts));
            }
        });
    }

    fn observe_projection_work<T>(operation: impl FnOnce() -> T) -> (T, [usize; 3]) {
        PROJECTION_WORK.with(|cell| assert!(cell.replace(Some([0; 3])).is_none()));
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                PROJECTION_WORK.with(|cell| cell.set(None));
            }
        }
        let _reset = Reset;
        let actual = operation();
        let counts = PROJECTION_WORK.with(|cell| cell.replace(None).unwrap());
        (actual, counts)
    }

    #[test]
    fn real_return_rows_refuse_missing_duplicate_or_wrong_operand() {
        let text = "package p\nclass Node(val value: Int, var next: Node?)\nfun next(node: Node): borrow Node? from node = node.next";
        for rooted in [false, true] {
            let unit = if rooted {
                UnitSource::analyze_rooted("p/main.ko", text)
            } else {
                UnitSource::analyze("p/main.ko", text)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let declaration = unit.declaration("next", SymbolKind::Function);
            let target = UnitCallableTarget::Declaration(declaration);
            let signature = unit_callable_signature(unit.types(), target).unwrap();
            let formal = signature.parameters()[0].symbol().unwrap();
            let row = &unit.names().names().index().declarations()[declaration.index()];
            let projections = ProjectionRows::new(unit.types().aggregate_projections());
            let expected = expected_paths(
                unit.parsed(),
                unit.names(),
                &projections,
                row.source_unit(),
                row.root(),
                formal,
            )
            .unwrap();
            let [actual] = unit.ownership().borrow_return_origins() else {
                panic!("one original return row");
            };
            let operand = actual.expression();
            let projection = unit.types().aggregate_projection(operand).unwrap();
            assert_eq!(projections.get(operand), Some(projection));
            let duplicate = ProjectionRows::new(&[projection, projection]);
            assert_eq!(duplicate.get(operand), None);
            assert!(
                expected_paths(
                    unit.parsed(),
                    unit.names(),
                    &duplicate,
                    row.source_unit(),
                    row.root(),
                    formal
                )
                .is_none()
            );
            assert!(
                expected_paths(
                    unit.parsed(),
                    unit.names(),
                    &ProjectionRows::new(&[]),
                    row.source_unit(),
                    row.root(),
                    formal
                )
                .is_none()
            );
            let UnitAggregateProjectionReceiver::Expression(wrong) = projection.receiver() else {
                panic!("real but wrong identity");
            };
            assert_ne!(operand, wrong);
            let pair = (operand, actual.origin());
            assert!(exact_rows(&expected, formal, [pair]));
            assert!(!exact_rows(&expected, formal, []));
            assert!(!exact_rows(&expected, formal, [pair, pair]));
            assert!(!exact_rows(&expected, formal, [(wrong, actual.origin())]));
            assert!(!exact_rows(
                &expected,
                formal,
                [pair, (wrong, actual.origin())]
            ));
        }
    }

    #[test]
    fn one_projection_index_serves_many_real_cursor_rebind_targets() {
        const N: usize = 64;
        // Same original SPEC-1491 source shape: owning Chain, same-root
        // guarded cursor, and direct field-return call assignment.
        let mut text = String::from(
            "package p\nclass Node(val value: Int, var next: Node?)\nclass Chain(var head: Node?, var other: Node?)\nfun make(): Chain = Chain(Node(1, Node(2, null)), null)\n",
        );
        for n in 0..N {
            text.push_str(&format!(
                "fun next{n}(node: Node): borrow Node? from node = node.next\n"
            ));
            text.push_str(&format!("fun walk{n}() {{ val list = make(); borrow var cur = list.head; while (cur != null) {{ cur = next{n}(cur) }} }}\n"));
        }
        text.push_str("fun main() { ");
        for n in 0..N {
            text.push_str(&format!("walk{n}(); "));
        }
        text.push_str("}\n");
        for rooted in [false, true] {
            let unit = if rooted {
                UnitSource::analyze_rooted("p/main.ko", &text)
            } else {
                UnitSource::analyze("p/main.ko", &text)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let actual = unit.ownership().borrow_results().rebinds();
            assert_eq!(actual.len(), N);
            let declarations = actual
                .iter()
                .map(|rebind| {
                    let source = rebind
                        .source_loan()
                        .expect("real cursor rebind source loan");
                    let call = unit.types().call(source.call()).unwrap();
                    let UnitCallTarget::Declaration(target) = call.target() else {
                        panic!("actual declared return target");
                    };
                    target
                })
                .collect::<BTreeSet<_>>();
            assert_eq!(declarations.len(), N);
            let entry = unit.declaration("main", SymbolKind::Function);
            // Invoke the same real planner/freeze used by the ordinary
            // lowering path, with the actual clean source facts.
            let (plan, work) = observe_projection_work(|| {
                super::super::super::plan_unit_instances_from_facts(
                    &[unit.parsed()],
                    unit.names(),
                    unit.types(),
                    unit.ownership(),
                    entry,
                    super::super::super::MAX_UNIT_GENERIC_INSTANCES,
                )
            });
            let plan = plan.expect("ordinary real cursor instance plan");
            for n in 0..N {
                let declaration = unit.declaration(&format!("next{n}"), SymbolKind::Function);
                assert!(declarations.contains(&declaration));
                let target = UnitCallableTarget::Declaration(declaration);
                let signature = unit_callable_signature(unit.types(), target).unwrap();
                let formal = signature.parameters()[0].symbol().unwrap();
                assert_eq!(
                    plan.callable_plan().cursor_projection_formal(declaration),
                    Some(formal)
                );
            }
            // One roster construction, exactly one visit per actual projection
            // row, one indexed lookup per authored one-field return. Moving
            // construction back into the target loop fails this assertion.
            assert_eq!(
                work,
                [1, unit.types().aggregate_projections().len(), N],
                "rooted={rooted}"
            );
        }
    }
}
