//! SPEC-1491: actual callee's closed field-return source evidence, once per declaration.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitReferenceTarget,
    ownership_checking::{BorrowReturnOriginFact, UnitLoanTarget},
    parser::{FunctionBody, FunctionForm},
    type_checking::{BorrowReturnOrigin, UnitAggregateProjectionReceiver},
};
use std::collections::{HashMap, HashSet};

type Fact = BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>;
type Paths = HashMap<UnitExpressionId, Vec<UnitSymbolId>>;

impl UnitCallablePlan {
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
            .filter_map(|fact| {
                let call = self.typed.call(fact.source_loan()?.call())?;
                match call.target() {
                    UnitCallTarget::Declaration(id) => Some(id),
                    _ => None,
                }
            })
            .collect();
        if targets.is_empty() {
            return;
        }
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
                self.typed,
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
            }
        }
    }
}

// AST, typed receiver/field identity and complete published marker rows agree exactly.
fn expected_paths(
    parsed: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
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
        let path = field_path(parsed, names, typed, actual, formal)?;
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
    typed: &CompilationUnitTypes,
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
                let projection = typed.aggregate_projection(current)?;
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
            let expected = expected_paths(
                unit.parsed(),
                unit.names(),
                unit.types(),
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
}
