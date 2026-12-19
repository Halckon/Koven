//! Exact producer, independent callback, and post-loan expression checks.
use super::*;

pub(super) fn trusted_receiver_borrow(
    callable: &UnitCallableSignature,
    contract: lang_frontend::type_checking::BorrowReturnContract,
) -> bool {
    contract.origin() == BorrowReturnOrigin::Receiver
        && callable
            .trusted_extension()
            .is_some_and(|ext| ext.receiver_mode() == ParameterMode::Borrow)
}

pub(super) fn checked_indexed_declaration(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    callable: &UnitCallableSignature,
    prepared: &lang_frontend::ownership_checking::IndexedBorrowPreparation,
) -> bool {
    use lang_frontend::parser::NameMarker;

    let Some(contract) = callable.borrow_return() else {
        return false;
    };
    let BorrowReturnOrigin::Parameter(index) = contract.origin() else {
        return false;
    };
    let producer = prepared.producer();
    let (_, _, leaf) = prepared.ordered_projection();
    prepared.matches_analysis(typed)
        && callable.target() == UnitCallableTarget::Declaration(prepared.callee())
        && callable.has_body()
        && contract.marker_span().source_id() == file.source_id()
        && names
            .names()
            .index()
            .source_units()
            .get(producer.source_unit().index())
            .is_some_and(|source| source.source_id() == file.source_id())
        && names
            .names()
            .index()
            .declarations()
            .get(prepared.callee().index())
            .is_some_and(|row| {
                row.source_unit() == producer.source_unit()
                    && row.name_span() == callable.name_span()
                    && file.ast().items().get(producer.item()).is_ok_and(|item| {
                        matches!(
                            item.payload(),
                            Item::Function {
                                name: NameMarker::Present(name),
                                form: FunctionForm::Explicit {
                                    result_source: Some(
                                        lang_frontend::parser::FunctionResultSource::Borrow(syntax)
                                    ),
                                    ..
                                },
                                ..
                            } if *name == row.name_span()
                                && syntax.borrow_span == contract.marker_span()
                        )
                    })
            })
        && callable.parameters().get(index).is_some_and(|parameter| {
            parameter.mode() == ParameterMode::Borrow && parameter.symbol() == Some(prepared.root())
        })
        && leaf.expression().source_unit() == producer.source_unit()
        && leaf.ty() == callable.return_type()
        && typed.aggregate_projection(leaf.expression()) == Some(leaf)
}

/// Scope separation granted only by a declared, exact direct-callback ABI.
#[derive(Default)]
pub(in crate::ssa) struct IndependentCallbackBodies {
    by_source: std::collections::BTreeMap<SourceUnitId, Vec<(Span, Vec<UnitSymbolId>)>>,
}

impl IndependentCallbackBodies {
    pub(in crate::ssa) fn add(
        &mut self,
        files: &[&ParsedFile],
        formation: UnitExpressionId,
        custody: &crate::ssa::unit_plan::BorrowedCallbackCustody,
        owned: &dyn lang_frontend::ownership_checking::UnitLoweringFacts,
    ) -> Result<(), LoweringError> {
        let missing = || LoweringError {
            kind: LoweringErrorKind::MissingFact,
            span: None,
        };
        let unit = formation.source_unit();
        let file = files.get(unit.index()).ok_or_else(missing)?;
        let node = file
            .ast()
            .expressions()
            .get(formation.expression())
            .map_err(|_| missing())?;
        let Expression::Lambda { body, .. } = node.payload() else {
            return Err(missing());
        };
        if custody.formation != formation || node.span().source_id() != file.source_id() {
            return Err(missing());
        }
        let bindings = owned.borrow_results().bindings();
        let captures: Vec<_> = custody.captures.keys().copied().collect();
        // Capturing a borrowed binding could relay a caller loan even when the
        // raw captured symbol is not the root. No owned alias inference here.
        if captures.iter().any(|symbol| {
            symbol.source_unit() != unit
                || bindings
                    .binary_search_by_key(symbol, |row| row.binding())
                    .is_ok()
        }) {
            return Ok(());
        }
        let body = file
            .ast()
            .statements()
            .get(*body)
            .map_err(|_| missing())?
            .span();
        if !span_contains(node.span(), body) {
            return Err(missing());
        }
        self.by_source
            .entry(unit)
            .or_default()
            .push((body, captures));
        Ok(())
    }

    pub(super) fn disjoint<'a>(
        &'a self,
        binding: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    ) -> impl Iterator<Item = Span> + 'a {
        let symbol = binding.binding();
        let marker = binding.marker_span();
        let root = match binding.origin() {
            UnitLoanTarget::Place(place) => Some(place.root()),
            _ => None,
        };
        self.by_source
            .get(&symbol.source_unit())
            .into_iter()
            .flatten()
            .filter_map(move |(body, captures)| {
                (root.is_some_and(|root| {
                    root.source_unit() == symbol.source_unit()
                        && captures.binary_search(&root).is_err()
                }) && captures.binary_search(&symbol).is_err()
                    && !span_contains(*body, marker))
                .then_some(*body)
            })
    }
}

/// Only the suffix of the exact straight-line block where this loan ended.
pub(super) fn disjoint_scalar_elvis(
    file: &lang_frontend::parser::ParsedFile,
    typed: &CompilationUnitTypes,
    marker: Span,
    end: UnitStatementId,
) -> Vec<usize> {
    use lang_frontend::{
        parser::{BinaryOperator, Item, StringPart},
        type_checking::Copyability,
    };
    let Some(scope) = crate::ssa::borrow_result_support::range_scope(file, marker, |_, _| true)
    else {
        return Vec::new();
    };
    let Ok(block) = file.ast().statements().get(scope) else {
        return Vec::new();
    };
    let Statement::Block { elements } = block.payload() else {
        return Vec::new();
    };
    if !elements
        .iter()
        .any(|statement| local_if::binding_marker(file, *statement) == Some(marker))
    {
        return Vec::new();
    }
    let Some(end_index) = elements.iter().position(|id| *id == end.statement()) else {
        return Vec::new();
    };
    if !file
        .ast()
        .statements()
        .get(end.statement())
        .is_ok_and(|statement| statement.span().end() > marker.end())
    {
        return Vec::new();
    }

    let expressions = file.ast().expressions();
    let ungroup =
        |expression, span| crate::ssa::borrow_result_support::ungroup(file, expression, span).ok();
    let mut admitted = Vec::new();
    let consider = |admitted: &mut Vec<usize>, expression, span| {
        let Some(id) = ungroup(expression, span) else {
            return;
        };
        let Ok(node) = expressions.get(id) else {
            return;
        };
        let Expression::Binary {
            left,
            operator: BinaryOperator::Elvis,
            right,
            ..
        } = node.payload()
        else {
            return;
        };
        if [id, *left, *right].into_iter().all(|expr| {
            let expr = UnitExpressionId::new(end.source_unit(), expr);
            typed.expression_falls_through(expr) == Some(true)
                && typed
                    .expression_type(expr)
                    .is_some_and(|ty| typed.copyability(ty) == Copyability::Copyable)
        }) {
            admitted.push(id.index());
        }
    };
    let interpolation = |admitted: &mut Vec<usize>, expression, span| {
        let Some(id) = ungroup(expression, span) else {
            return;
        };
        let Ok(node) = expressions.get(id) else {
            return;
        };
        let Expression::String { parts } = node.payload() else {
            return;
        };
        // Only direct parts of an eagerly evaluated string. In particular, do
        // not walk into callback bodies, branch scopes, or arbitrary operands.
        for part in parts {
            if let StringPart::Interpolation { expression, .. } = part {
                consider(admitted, *expression, node.span());
            }
        }
    };
    for statement in &elements[end_index + 1..] {
        let Ok(statement) = file.ast().statements().get(*statement) else {
            continue;
        };
        match statement.payload() {
            Statement::LocalVariable { declaration } => {
                let Ok(item) = file.ast().items().get(*declaration) else {
                    continue;
                };
                if let Item::Variable { initializer, .. } = item.payload() {
                    consider(&mut admitted, *initializer, statement.span());
                    interpolation(&mut admitted, *initializer, statement.span());
                }
            }
            Statement::Expression { expression } => {
                let Some(id) = ungroup(*expression, statement.span()) else {
                    continue;
                };
                let Ok(node) = expressions.get(id) else {
                    continue;
                };
                match node.payload() {
                    Expression::String { .. } => interpolation(&mut admitted, id, node.span()),
                    Expression::Call { arguments, .. } => {
                        for argument in arguments {
                            interpolation(&mut admitted, argument.value, node.span());
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    admitted
}
