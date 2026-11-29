//! Read-only proof for a nullable entry loan returned directly or through one helper.
use super::*;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitDeclaration,
    ownership_checking::{
        BorrowReturnOriginFact, LoanKind, UnitBorrowForwardTransportFact, UnitLoanFact,
    },
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, Item, LiteralKind, Statement,
    },
};
use std::collections::HashMap;

type LocatedSpan = (SourceUnitId, usize, usize);
fn key(unit: SourceUnitId, span: Span) -> LocatedSpan {
    (unit, span.start(), span.end())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NullableEntryReturnProof {
    root: UnitSymbolId,
    direct_return: UnitExpressionId,
    direct_value: UnitExpressionId,
    forwarded_return: UnitExpressionId,
    forwarded_value: UnitExpressionId,
    source: BorrowSourceLoan<UnitExpressionId>,
    declared_operand: Option<DeclaredOperand>,
}

struct ReturnSite {
    root: UnitSymbolId,
    value: UnitExpressionId,
    forwarded: Option<BorrowSourceLoan<UnitExpressionId>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct DeclaredOperand {
    pub(in crate::ssa) argument: UnitExpressionId,
    pub(in crate::ssa) root: UnitSymbolId,
    pub(in crate::ssa) target: UnitTypeId,
}

pub(in crate::ssa) struct Plans {
    declared_operands: HashMap<UnitExpressionId, DeclaredOperand>,
    declarations: HashMap<DeclarationId, NullableEntryReturnProof>,
    returns: HashMap<UnitExpressionId, ReturnSite>,
}

impl Plans {
    pub(in crate::ssa) fn collect_for_unit(
        parsed: &[&ParsedFile],
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitPreflightFacts,
    ) -> Option<Self> {
        let declarations = collect(parsed, names, typed, owned, |_| {});
        if declarations.is_empty() {
            return None;
        }
        let mut returns = HashMap::new();
        let mut declared_operands = HashMap::new();
        for proof in declarations.values() {
            if let Some(operand) = proof.declared_operand
                && declared_operands
                    .insert(proof.forwarded_value, operand)
                    .is_some()
            {
                return None;
            }
            for (key, value, forward) in [
                (
                    proof.forwarded_return,
                    proof.forwarded_value,
                    Some(proof.source),
                ),
                (proof.direct_return, proof.direct_value, None),
            ] {
                if returns
                    .insert(
                        key,
                        ReturnSite {
                            root: proof.root,
                            value,
                            forwarded: forward,
                        },
                    )
                    .is_some()
                {
                    return None;
                }
            }
        }
        Some(Self {
            declarations,
            returns,
            declared_operands,
        })
    }

    pub(in crate::ssa) fn declared_operand(
        &self,
        call: UnitExpressionId,
    ) -> Option<DeclaredOperand> {
        self.declared_operands.get(&call).copied()
    }

    pub(in crate::ssa) fn admits(&self, declaration: DeclarationId) -> bool {
        self.declarations.contains_key(&declaration)
    }

    // Option over the entire match is important: an admitted direct return
    // has no forwarded source and must not be confused with a missing proof.
    pub(in crate::ssa) fn for_return(
        &self,
        returned: UnitExpressionId,
        value: UnitExpressionId,
        root: UnitSymbolId,
    ) -> Option<Option<BorrowSourceLoan<UnitExpressionId>>> {
        let site = self.returns.get(&returned)?;
        (site.root == root && site.value == value).then_some(site.forwarded)
    }
}

struct Candidate {
    declaration: DeclarationId,
    marker: LocatedSpan,
    names: [(LocatedSpan, UnitSymbolId); 3],
    root: UnitSymbolId,
    direct_return: UnitExpressionId,
    direct_value: UnitExpressionId,
    forwarded_return: UnitExpressionId,
    call: UnitExpressionId,
    argument: UnitExpressionId,
    leaf_operand: UnitExpressionId,
    narrowed_guard: Option<UnitExpressionId>,
    declared: UnitTypeId,
    inner: UnitTypeId,
}

fn shape(
    file: &ParsedFile,
    d: &UnitDeclaration,
    typed: &CompilationUnitTypes,
    callable: &UnitCallableSignature,
) -> Option<Candidate> {
    let contract = callable.borrow_return()?;
    let [parameter, flag] = callable.parameters() else {
        return None;
    };
    let root = parameter.symbol()?;
    let ty = parameter.ty();
    let Some(UnitTypeKind::Nullable(inner)) = typed.types().get(ty) else {
        return None;
    };
    let inner = *inner;
    if contract.origin() != BorrowReturnOrigin::Parameter(0)
        || parameter.mode() != ParameterMode::Borrow
        || flag.mode() != ParameterMode::Borrow
        || typed.types().get(flag.ty()) != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        || callable.return_type() != ty
        || callable.receiver().is_some()
        || !callable.type_parameters().is_empty()
        || typed.types().get(inner) != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
    {
        return None;
    }
    if callable.target() != UnitCallableTarget::Declaration(d.id()) {
        return None;
    }
    let declaration = d.id();
    let unit = d.source_unit();
    if unit != root.source_unit() || file.source_id() != contract.marker_span().source_id() {
        return None;
    }
    let ast = file.ast();
    let id = |expression| UnitExpressionId::new(unit, expression);
    let name_span = |expression| {
        let node = ast.expressions().get(expression).ok()?;
        matches!(node.payload(), Expression::Name).then_some(node.span())
    };
    let ungroup = |expression| {
        crate::ssa::borrow_result_support::ungroup(file, expression, contract.marker_span()).ok()
    };
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = ast.items().get(d.root()).ok()?.payload()
    else {
        return None;
    };
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [choice, direct] = elements.as_slice() else {
        return None;
    };
    let expression = |statement| match ast.statements().get(statement).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let returned =
        |expression: ExpressionId| match ast.expressions().get(expression).ok()?.payload() {
            Expression::Return {
                value: Some(value), ..
            } => Some(*value),
            _ => None,
        };
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = ast.expressions().get(expression(*choice)?).ok()?.payload()
    else {
        return None;
    };
    let flag_symbol = flag.symbol()?;
    if flag_symbol == root
        || flag_symbol.source_unit() != unit
        || typed.expression_type(id(*condition)) != Some(flag.ty())
    {
        return None;
    }
    let (guard_name, guard_symbol, narrowed_guard) =
        match ast.expressions().get(*condition).ok()?.payload() {
            Expression::Name => (*condition, flag_symbol, None),
            Expression::Binary {
                left,
                operator: BinaryOperator::NotEqual,
                right,
                ..
            } if matches!(
                ast.expressions().get(*right).ok()?.payload(),
                Expression::Literal(LiteralKind::Null)
            ) =>
            {
                (*left, root, Some(id(*condition)))
            }
            _ => return None,
        };
    let Statement::ControlBody { elements } = ast.statements().get(*then_branch).ok()?.payload()
    else {
        return None;
    };
    let [forwarded] = elements.as_slice() else {
        return None;
    };
    let forward_return = expression(*forwarded)?;
    let direct_return = expression(*direct)?;
    let direct_value = returned(direct_return)?;
    let forward_value = returned(forward_return)?;
    if typed.expression_type(id(direct_value)) != Some(ty) {
        return None;
    }
    let call = id(forward_value);
    let Expression::Call { arguments, .. } = ast.expressions().get(forward_value).ok()?.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    let checked = typed.call(call)?;
    let UnitCallTarget::Declaration(callee) = checked.target() else {
        return None;
    };
    if callee == declaration
        || checked.aborts()
        || checked.receiver().is_some()
        || checked.return_type() != ty
        || checked.borrow_return()?.origin() != BorrowReturnOrigin::Parameter(0)
        || argument.mode_marker.is_some()
        || argument.named_prefix.is_some()
        || !matches!(checked.arguments(), [mapping] if mapping.argument_index() == 0
            && mapping.parameter_index() == 0 && mapping.mode() == ParameterMode::Borrow
            && mapping.parameter_type() == ty && !mapping.crosses_thread())
    {
        return None;
    }
    let whole_operand = id(argument.value);
    let leaf_operand = id(ungroup(argument.value)?);
    let operand_type = if narrowed_guard.is_some() { inner } else { ty };
    if typed.symbol_type(root) != Some(ty)
        || typed.expression_type(whole_operand) != Some(operand_type)
        || typed.expression_type(leaf_operand) != Some(operand_type)
    {
        return None;
    }
    Some(Candidate {
        declaration,
        marker: key(unit, contract.marker_span()),
        names: [
            (key(unit, name_span(guard_name)?), guard_symbol),
            (key(unit, name_span(direct_value)?), root),
            (key(unit, name_span(leaf_operand.expression())?), root),
        ],
        root,
        direct_return: id(direct_return),
        direct_value: id(direct_value),
        forwarded_return: id(forward_return),
        call,
        argument: whole_operand,
        leaf_operand,
        narrowed_guard,
        declared: ty,
        inner,
    })
}

fn unique<K: Eq + std::hash::Hash, V>(map: &mut HashMap<K, Option<V>>, key: K, value: V) {
    map.entry(key)
        .and_modify(|row| *row = None)
        .or_insert(Some(value));
}

// These form one build for the whole Unit. Keys include the real source unit even
// when the underlying parser expression indexes are identical in multiple files.
fn collect(
    parsed: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    mut visit: impl FnMut(usize),
) -> HashMap<DeclarationId, NullableEntryReturnProof> {
    let candidates: Vec<_> = names
        .names()
        .index()
        .declarations()
        .iter()
        .filter_map(|d| {
            visit(0);
            let callable = typed.signatures().declaration(d.id())?.callable()?;
            callable.borrow_return()?;
            let file = parsed.get(d.source_unit().index())?;
            shape(file, d, typed, callable)
        })
        .collect();
    if candidates.is_empty() {
        return HashMap::new();
    }

    let mut references = HashMap::new();
    let mut origins: HashMap<
        LocatedSpan,
        Vec<&BorrowReturnOriginFact<UnitExpressionId, UnitLoanTarget>>,
    > = HashMap::new();
    let mut forwarded = HashMap::new();
    let mut loans = HashMap::new();
    let mut transports = HashMap::new();
    let candidate_names: std::collections::HashSet<_> = candidates
        .iter()
        .flat_map(|c| c.names.iter().map(|(key, _)| *key))
        .collect();
    let candidate_returns: std::collections::HashSet<_> =
        candidates.iter().map(|c| c.marker).collect();
    let candidate_calls: std::collections::HashSet<_> = candidates.iter().map(|c| c.call).collect();

    for reference in names.names().references() {
        visit(1);
        let at = key(reference.source_unit(), reference.span());
        if candidate_names.contains(&at)
            && parsed
                .get(reference.source_unit().index())
                .is_some_and(|file| file.source_id() == reference.span().source_id())
        {
            unique(&mut references, at, reference.target());
        }
    }
    for origin in owned.borrow_return_origins() {
        visit(2);
        let at = key(origin.expression().source_unit(), origin.declaration_span());
        if candidate_returns.contains(&at)
            && parsed
                .get(origin.expression().source_unit().index())
                .is_some_and(|file| file.source_id() == origin.declaration_span().source_id())
        {
            origins.entry(at).or_default().push(origin);
        }
    }
    for source in owned.borrow_results().forwarded_source_loans() {
        visit(3);
        if candidate_calls.contains(&source.call()) {
            unique(&mut forwarded, source.call(), *source);
        }
    }
    for loan in owned.loans() {
        visit(4);
        if candidate_calls.contains(&loan.call()) {
            unique(&mut loans, (loan.call(), loan.argument()), loan);
        }
    }
    for transport in owned.borrow_forward_transports() {
        visit(5);
        let call = transport.source_loan().call();
        if candidate_calls.contains(&call) {
            unique(&mut transports, call, transport);
        }
    }

    // Shape discovery must not perform a linear non_null_use lookup per
    // operand: unrelated smart casts may occupy most of this table.
    let mut narrowed_operands = HashMap::new();
    for fact in typed.non_null_uses() {
        visit(6);
        unique(&mut narrowed_operands, fact.expression(), *fact);
    }
    let mut guards = HashMap::new();
    if candidates.iter().any(|c| c.narrowed_guard.is_some()) {
        for fact in typed.null_comparisons() {
            visit(8);
            unique(&mut guards, fact.expression(), *fact);
        }
    }

    candidates
        .into_iter()
        .filter_map(|c| {
            visit(7);
            let declared_operand = if let Some(guard) = c.narrowed_guard {
                let comparison = guards.get(&guard).copied().flatten()?;
                let same_read = |id| {
                    narrowed_operands
                        .get(&id)
                        .copied()
                        .flatten()
                        .is_some_and(|row| {
                            row.symbol() == c.root
                                && row.declared_type() == c.declared
                                && row.narrowed_type() == c.inner
                        })
                };
                // Group may not itself publish a use, but cannot conflict with
                // the authenticated leaf or alter its checked effective type.
                if comparison.symbol() != c.root
                    || comparison.nullable_type() != c.declared
                    || !comparison.non_null_when_true()
                    || !same_read(c.leaf_operand)
                    || (narrowed_operands.contains_key(&c.argument) && !same_read(c.argument))
                {
                    return None;
                }
                Some(DeclaredOperand {
                    argument: c.argument,
                    root: c.root,
                    target: c.declared,
                })
            } else if narrowed_operands.contains_key(&c.argument)
                || narrowed_operands.contains_key(&c.leaf_operand)
            {
                return None;
            } else {
                None
            };
            if !c.names.iter().all(|(at, symbol)| {
                references.get(at).copied().flatten() == Some(&UnitReferenceTarget::Symbol(*symbol))
            }) {
                return None;
            }
            let same_root = |target: &UnitLoanTarget| {
                matches!(target, UnitLoanTarget::Place(place)
            if place.is_root() && place.root() == c.root)
            };
            let rows = origins.get(&c.marker)?;
            if rows.len() != 2
                || !rows.iter().all(|fact| same_root(fact.origin()))
                || ![
                    [c.forwarded_return, c.call],
                    [c.direct_return, c.direct_value],
                ]
                .iter()
                .all(|ids| {
                    rows.iter()
                        .filter(|fact| ids.contains(&fact.expression()))
                        .count()
                        == 1
                })
            {
                return None;
            }
            let source = forwarded.get(&c.call).copied().flatten()?;
            let loan: &UnitLoanFact = loans.get(&(c.call, c.argument)).copied().flatten()?;
            let transport: &UnitBorrowForwardTransportFact =
                transports.get(&c.call).copied().flatten()?;
            if source.argument() != c.argument
                || loan.kind() != LoanKind::Shared
                || !same_root(loan.target())
                || transport.source_loan() != loan
                || transport.returned_expression() != c.call
                || transport.handoff_point() != UnitDropPoint::CallReturn(c.call)
                || transport.point() != UnitDropPoint::ControlTransfer(c.forwarded_return)
            {
                return None;
            }
            Some((
                c.declaration,
                NullableEntryReturnProof {
                    root: c.root,
                    direct_return: c.direct_return,
                    direct_value: c.direct_value,
                    forwarded_return: c.forwarded_return,
                    forwarded_value: c.call,
                    source,
                    declared_operand,
                },
            ))
        })
        .collect()
}

#[cfg(test)]
fn fixture(package: &str, count: usize) -> String {
    use std::fmt::Write;
    let mut text =
        format!("package {package}\nfun view(source: Int?): borrow Int? from source = source\n");
    for item in 0..count {
        writeln!(
            text,
            "fun wrap{item}(source: Int?, flag: Boolean): borrow Int? from source {{
                if (flag) {{ return view((source)) }}
                return source
            }}"
        )
        .unwrap();
    }
    // Real unrelated narrowing rows, including in the zero-candidate case.
    for item in 0..=count {
        writeln!(
            text,
            "fun read{item}(other: Int?): Int {{
                if (other != null) {{ return other }}
                return 0
            }}"
        )
        .unwrap();
    }
    text
}

#[test]
fn nullable_entry_return_collector_reads_real_unit_rows_once() {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    let measure = |count| {
        let mut sources = SourceMap::new();
        let (id, file) = parsed(&mut sources, "p.ko", &fixture("p", count));
        let (id2, file2) = parsed(&mut sources, "q.ko", &fixture("q", count));
        let (environment, types) = lang_frontend::type_checking::standard_environments();
        let inputs = [
            SourceUnitInput::new("root", "p/probe.ko", id, &file),
            SourceUnitInput::new("root", "q/probe.ko", id2, &file2),
        ];
        let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
        let owned = owned.ownership();
        let mut visits = [0; 9];
        let parsed = crate::ssa::lowering_support::parsed_by_source_unit(&inputs, &names).unwrap();
        let proofs = collect(&parsed, &names, typed.types(), owned, |table| {
            visits[table] += 1
        });
        assert_eq!(proofs.len(), count * 2);
        assert_eq!(visits[0], names.names().index().declarations().len());
        assert_eq!(typed.types().non_null_uses().len(), (count + 1) * 2);
        if count == 0 {
            assert!(
                visits[1..].iter().all(|&count| count == 0),
                "no candidate means no fact-table visits: {visits:?}"
            );
            return visits;
        }
        assert_eq!(
            visits[1..],
            [
                names.names().references().len(),
                owned.borrow_return_origins().len(),
                owned.borrow_results().forwarded_source_loans().len(),
                owned.loans().len(),
                owned.borrow_forward_transports().len(),
                typed.types().non_null_uses().len(),
                count * 2,
                0,
            ]
        );
        for proof in proofs.values() {
            let unit = proof.root.source_unit();
            assert!(
                [
                    proof.direct_return,
                    proof.direct_value,
                    proof.forwarded_return,
                    proof.forwarded_value,
                    proof.source.call(),
                    proof.source.argument()
                ]
                .iter()
                .all(|id| id.source_unit() == unit)
            );
            assert_ne!(proof.forwarded_return, proof.direct_return);
        }
        let in_file = |source| {
            proofs
                .values()
                .filter(|proof| proof.root.source_unit() == source)
                .count()
        };
        let units = names.names().index().source_units();
        assert_eq!(in_file(units[0].id()), count);
        assert_eq!(in_file(units[1].id()), count);
        eprintln!(
            "wrappers={} declaration/references/origins/forwards/loans/transports/non-null/checks={visits:?}",
            count * 2
        );
        visits
    };
    measure(0);
    let small = measure(4);
    let large = measure(8);
    for (before, after) in small.into_iter().zip(large) {
        assert!(after <= before * 2, "{before} => {after}");
    }
}
