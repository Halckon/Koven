//! VPL-01 exact ordinary source authority and independently verified physical receipt.
//! Only the bounded non-vacant inline projection is admitted; test-only method fixtures
//! cannot issue production authorization.
use lang_frontend::{
    name_resolution::{DeclarationId, UnitSymbolId},
    parser::{Expression, LiteralKind},
    source::Span,
    type_checking::{
        BuiltinType, IntrinsicTypeConstructor, NominalKind, ParameterMode, UnitCallTarget,
        UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};
#[cfg(test)]
use lang_frontend::{
    name_resolution::{SourceUnitId, SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        ElementIndexIdentity, LoanKind, OwnedCompilationUnitView, OwnershipBindingKind,
        UnitCallArgumentOwnershipContract, UnitLoanFact, UnitLoanTarget, UnitOwnershipPlace,
        UnitReceiverOwnershipFact, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::{ParsedFile, PrefixOperator},
    type_checking::{
        Copyability, SequentialContainerKind, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallReceiverOrigin, integer_literal_magnitude,
    },
};
#[cfg(test)]
use std::collections::{BTreeMap, BTreeSet, HashMap};

mod ordinary;
pub(super) mod source_gate;
#[cfg(test)]
pub(in crate::ssa) use ordinary::attach_test_issued_local;
pub(in crate::ssa::refine) use ordinary::{IssuedPhysical, OrdinaryConsumer, OrdinaryPlan};

#[cfg(test)]
struct Evidence<'v, 'p: 'v> {
    view: &'v OwnedCompilationUnitView<'v, 'p>,
    references: HashMap<(SourceUnitId, Span), Option<UnitSymbolId>>,
    loans: BTreeMap<UnitExpressionId, Vec<&'v UnitLoanFact>>,
    receivers: BTreeMap<UnitExpressionId, Option<&'v UnitReceiverOwnershipFact>>,
    arguments: BTreeMap<
        (UnitExpressionId, UnitExpressionId),
        Option<&'v UnitCallArgumentOwnershipContract>,
    >,
    parsed: BTreeMap<SourceUnitId, Option<&'v ParsedFile>>,
    formed: BTreeSet<UnitSymbolId>,
}

#[cfg(test)]
impl<'v, 'p: 'v> Evidence<'v, 'p> {
    fn new(view: &'v OwnedCompilationUnitView<'v, 'p>) -> Self {
        let owned = view.ownership();
        let mut references = HashMap::new();
        for reference in view.names().names().references() {
            let symbol = match reference.target() {
                UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
                _ => None,
            };
            references
                .entry((reference.source_unit(), reference.span()))
                .and_modify(|entry| *entry = None)
                .or_insert(symbol);
        }
        let mut loans = BTreeMap::<_, Vec<_>>::new();
        for loan in owned.loans() {
            loans.entry(loan.call()).or_default().push(loan);
        }
        let mut receivers = BTreeMap::new();
        for receiver in owned.receiver_facts() {
            receivers
                .entry(receiver.call())
                .and_modify(|entry| *entry = None)
                .or_insert(Some(receiver));
        }
        let mut arguments = BTreeMap::new();
        for argument in owned.call_argument_contracts() {
            arguments
                .entry((argument.call(), argument.argument()))
                .and_modify(|entry| *entry = None)
                .or_insert(Some(argument));
        }
        let mut files = HashMap::new();
        for input in view.inputs() {
            files
                .entry(input.source_id())
                .and_modify(|entry| *entry = None)
                .or_insert(Some(input.parsed()));
        }
        let parsed = view
            .names()
            .names()
            .index()
            .source_units()
            .iter()
            .filter_map(|source| Some((source.id(), files.get(&source.source_id()).copied()?)))
            .collect();
        Self {
            view,
            references,
            loans,
            receivers,
            arguments,
            parsed,
            formed: owned.formed_owned_locals().iter().copied().collect(),
        }
    }

    fn index_identity(&self, index: UnitExpressionId) -> Option<ElementIndexIdentity> {
        let file = self.parsed.get(&index.source_unit()).copied().flatten()?;
        fn exact(
            nodes: &lang_frontend::parser::SyntaxAst,
            sources: &lang_frontend::source::SourceMap,
            expression: lang_frontend::ast::ExpressionId,
        ) -> Option<ElementIndexIdentity> {
            let node = nodes.expressions().get(expression).ok()?;
            match node.payload() {
                Expression::Literal(LiteralKind::Integer(kind)) => Some(
                    integer_literal_magnitude(sources.slice(node.span()).ok()?, *kind)
                        .and_then(|value| i128::try_from(value).ok())
                        .map_or(ElementIndexIdentity::Unknown, ElementIndexIdentity::Known),
                ),
                Expression::Group { expression } => exact(nodes, sources, *expression),
                Expression::Prefix {
                    operator: PrefixOperator::Minus | PrefixOperator::Plus,
                    operand,
                    ..
                } => {
                    let Expression::Prefix { operator, .. } = node.payload() else {
                        return None;
                    };
                    let identity = exact(nodes, sources, *operand)?;
                    Some(match (operator, identity) {
                        (PrefixOperator::Minus, ElementIndexIdentity::Known(value)) => value
                            .checked_neg()
                            .map_or(ElementIndexIdentity::Unknown, ElementIndexIdentity::Known),
                        (_, identity) => identity,
                    })
                }
                _ => Some(ElementIndexIdentity::Unknown),
            }
        }
        exact(file.ast(), self.view.sources(), index.expression())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Parent {
    Parameter(UnitSymbolId),
    Element {
        root: UnitSymbolId,
        element: UnitExpressionId,
        index: UnitExpressionId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    Append,
    Direct {
        target: DeclarationId,
        parameter: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Authority {
    call: UnitExpressionId,
    call_span: Span,
    begin: Span,
    operand: UnitExpressionId,
    parent_expression: UnitExpressionId,
    parent: Parent,
    owner: UnitTypeId,
    declaration: DeclarationId,
    field: UnitSymbolId,
    field_index: usize,
    target: UnitTypeId,
    use_: Use,
}

/// Query the actual typed projection and mutually matching ownership facts.
/// No field names, aggregate shapes or LLVM addresses participate as source authority.
#[cfg(test)]
fn nominate(
    evidence: &Evidence<'_, '_>,
    call: UnitExpressionId,
    operand: UnitExpressionId,
) -> Option<Authority> {
    let view = evidence.view;
    let names = view.names();
    let owned = view.ownership();
    let typed = view.types();
    let source = call.source_unit();
    if operand.source_unit() != source
        || !owned.call_site_was_entered(call)
        || owned.call_may_dispatch(call) != Some(true)
    {
        return None;
    }
    let parsed = evidence.parsed.get(&source).copied().flatten()?;
    let nodes = parsed.ast().expressions();
    let call_span = nodes.get(call.expression()).ok()?.span();
    let operand_span = nodes.get(operand.expression()).ok()?.span();
    let source_id = parsed.source_id();
    if call_span.source_id() != source_id || operand_span.source_id() != source_id {
        return None;
    }
    let field = typed.aggregate_projection(operand)?;
    let UnitAggregateProjectionReceiver::Expression(owner_expression) = field.receiver() else {
        return None;
    };
    if field.expression() != operand
        || field.kind() != UnitAggregateProjectionKind::Field
        || owner_expression.source_unit() != source
        || typed.non_null_use(owner_expression).is_some()
    {
        return None;
    }
    let owner = typed.expression_type(owner_expression)?;
    let target = typed.expression_type(operand)?;
    let int = typed.types().builtin(BuiltinType::Int)?;
    let unit = typed.types().builtin(BuiltinType::Unit)?;
    let list = |ty, element| {
        matches!(
            typed.types().get(ty), Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::MutableList, arguments
            }) if arguments.as_slice() == [element]
        )
    };
    if field.ty() != target
        || !list(target, int)
        || typed.copyability(owner) != Copyability::MoveOnly
    {
        return None;
    }
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = typed.types().get(owner)?
    else {
        return None;
    };
    let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
    if nominal.kind() != NominalKind::ValueClass
        || !arguments.is_empty()
        || !nominal.type_parameters().is_empty()
        || nominal.ty() != owner
    {
        return None;
    }
    let mut selected = nominal
        .fields()
        .iter()
        .enumerate()
        .filter(|(_, f)| f.symbol() == field.field());
    let (field_index, signature) = selected.next()?;
    if selected.next().is_some() || signature.ty() != target {
        return None;
    }
    // Exactly one non-null ordinary Resource sibling, with observable destructor.
    // Other Copyable fields may remain in the inline value; no other MoveOnly siblings.
    let mut resources = 0;
    for sibling in nominal.fields() {
        if sibling.symbol() == field.field()
            || typed.copyability(sibling.ty()) == Copyability::Copyable
        {
            continue;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(sibling.ty())?
        else {
            return None;
        };
        let sibling = typed.signatures().declaration(*declaration)?.nominal()?;
        if !arguments.is_empty() || sibling.kind() != NominalKind::Class || !sibling.has_deinit() {
            return None;
        }
        resources += 1;
    }
    if resources != 1 {
        return None;
    }
    let name_root = |expr: UnitExpressionId| {
        if expr.source_unit() != source || typed.non_null_use(expr).is_some() {
            return None;
        }
        let node = nodes.get(expr.expression()).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        evidence
            .references
            .get(&(source, node.span()))
            .copied()
            .flatten()
            .filter(|symbol| symbol.source_unit() == source)
    };
    let kind = |symbol: UnitSymbolId| {
        names
            .names()
            .source_units()
            .get(symbol.source_unit().index())?
            .resolution()
            .symbols()
            .get(symbol.symbol().index())
            .map(|data| data.kind())
    };
    let parent = if let Some(element) = typed.element_place(owner_expression) {
        if element.expression() != owner_expression
            || element.container() != SequentialContainerKind::MutableList
            || element.element_type() != owner
            || element.receiver().source_unit() != source
            || element.index().source_unit() != source
            || typed.expression_type(element.index()) != Some(int)
            || typed.expression_falls_through(element.index()) != Some(true)
        {
            return None;
        }
        let root = name_root(element.receiver())?;
        let root_ok = match kind(root)? {
            SymbolKind::Variable => evidence.formed.contains(&root),
            SymbolKind::ValueParameter => {
                owned.binding_kind(root) == Some(OwnershipBindingKind::Exclusive)
            }
            _ => false,
        };
        if !root_ok || !list(typed.symbol_type(root)?, owner) {
            return None;
        }
        Parent::Element {
            root,
            element: owner_expression,
            index: element.index(),
        }
    } else {
        let root = name_root(owner_expression)?;
        if kind(root)? != SymbolKind::ValueParameter
            || typed.symbol_type(root)? != owner
            || owned.binding_kind(root) != Some(OwnershipBindingKind::Exclusive)
        {
            return None;
        }
        Parent::Parameter(root)
    };
    let placed = |place: &UnitOwnershipPlace| {
        match parent {
            Parent::Parameter(root) => {
                place.root() == root && place.as_field_path() == Some(&[field.field()][..])
            }
            // The published FE place intentionally protects the entire outer element.
            // Exact field/index expression identity comes from the typed facts above.
            Parent::Element { root, index, .. } => {
                place.root() == root
                    && place
                        .as_terminal_element_path()
                        .is_some_and(|(fields, elements)| {
                            fields.is_empty()
                                && evidence
                                    .index_identity(index)
                                    .is_some_and(|identity| elements == [identity])
                        })
            }
        }
    };
    let mut loans = evidence
        .loans
        .get(&call)
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .copied();
    let (use_, begin) = if let Some(append) = typed.container_append(call) {
        let fact = evidence.receivers.get(&call).copied().flatten()?;
        if append.expression() != call
            || append.receiver() != operand
            || append.container_type() != target
            || append.element_type() != int
            || append.result_type() != unit
            || append.span() != call_span
            || append.element().source_unit() != source
            || typed.expression_falls_through(append.element()) != Some(true)
            || !owned.call_argument_completed(append.element())
            || fact.source() != UnitCallReceiverOrigin::Expression(operand)
            || fact.kind() != UnitReceiverOwnershipKind::ExclusiveLoan
            || !fact.is_receiver_reservation()
            || fact.activation_point() != Some(call)
            || fact.receiver_type() != target
            || fact.begin_span() != operand_span
            || fact.end_span() != call_span
            || !matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place) if placed(place))
            || loans.next().is_some()
        {
            return None;
        }
        (Use::Append, fact.begin_span())
    } else {
        let descriptor = typed.call(call)?;
        let UnitCallTarget::Declaration(target_declaration) = descriptor.target() else {
            return None;
        };
        if descriptor.expression() != call
            || descriptor.receiver().is_some()
            || descriptor.return_type() != unit
            || descriptor.borrow_return().is_some()
            || !descriptor.instance().type_arguments().is_empty()
            || descriptor.aborts()
            || evidence.receivers.contains_key(&call)
        {
            return None;
        }
        let arguments = descriptor.source_arguments(parsed)?;
        let mut inouts = descriptor
            .arguments()
            .iter()
            .filter(|argument| argument.mode() == ParameterMode::Inout);
        let argument = inouts.next()?;
        let loan = loans.next()?;
        let contract = evidence
            .arguments
            .get(&(call, operand))
            .copied()
            .flatten()?;
        if inouts.next().is_some()
            || loans.next().is_some()
            || descriptor
                .arguments()
                .iter()
                .any(|argument| argument.mode() == ParameterMode::Borrow)
            || argument.parameter_type() != target
            || arguments.get(argument.argument_index())?.value != operand.expression()
            || loan.argument() != operand
            || loan.kind() != LoanKind::Exclusive
            || contract.kind()
                != lang_frontend::ownership_checking::UnitCallArgumentOwnershipKind::ExclusiveLoan
            || contract.parameter_index() != argument.parameter_index()
            || contract.parameter_type() != target
            || contract.argument_span() != operand_span
            || contract.loan_begin_span() != loan.begin_span()
            || contract.parameter_span() != loan.parameter_span()
            || loan.end_span() != call_span
            || !matches!(loan.target(), UnitLoanTarget::Place(place) if placed(place))
            || arguments.iter().any(|argument| {
                let id = UnitExpressionId::new(source, argument.value);
                typed.expression_falls_through(id) != Some(true)
                    || !owned.call_argument_completed(id)
            })
        {
            return None;
        }
        (
            Use::Direct {
                target: target_declaration,
                parameter: argument.parameter_index(),
            },
            loan.begin_span(),
        )
    };
    Some(Authority {
        call,
        call_span,
        begin,
        operand,
        parent_expression: owner_expression,
        parent,
        owner,
        declaration: *declaration,
        field: field.field(),
        field_index,
        target,
        use_,
    })
}

/// Frozen independently of physical emission, from the validated same-analysis view.
/// The physical fixture cannot construct or alter this identity by reading its receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct PrivateSourceIdentity {
    authority: Authority,
    nominal_span: Span,
    field_span: Span,
    projection_span: Span,
    callee_span: Option<Span>,
    ordinary: Option<ordinary::FrozenOrdinaryIdentity>,
}

#[cfg(test)]
pub(in crate::ssa) fn freeze_source_identity(
    view: &OwnedCompilationUnitView<'_, '_>,
    call: UnitExpressionId,
    operand: UnitExpressionId,
) -> Option<PrivateSourceIdentity> {
    let evidence = Evidence::new(view);
    let authority = nominate(&evidence, call, operand)?;
    let declarations = view.names().names().index().declarations();
    let nominal_span = declarations.get(authority.declaration.index())?.name_span();
    let nominal = view
        .types()
        .signatures()
        .declaration(authority.declaration)?
        .nominal()?;
    let field_span = nominal.fields().get(authority.field_index)?.span();
    let projection_span = evidence
        .parsed
        .get(&operand.source_unit())
        .copied()
        .flatten()?
        .ast()
        .expressions()
        .get(operand.expression())
        .ok()?
        .span();
    let callee_span = match authority.use_ {
        Use::Append => None,
        Use::Direct { target, .. } => Some(declarations.get(target.index())?.name_span()),
    };
    Some(PrivateSourceIdentity {
        authority,
        nominal_span,
        field_span,
        projection_span,
        callee_span,
        ordinary: None,
    })
}

impl PrivateSourceIdentity {
    pub(in crate::ssa) fn has_ordinary_issuance(&self) -> bool {
        self.ordinary
            .is_some_and(ordinary::FrozenOrdinaryIdentity::is_issued)
    }

    pub(in crate::ssa) fn matches(
        self,
        receipt: &crate::ssa::model::definition::PrivateInlineReceipt,
        module: &crate::ssa::model::Module,
        function: &crate::ssa::model::Function,
    ) -> bool {
        use crate::ssa::model::definition::{PrivateInlineConsumer, PrivateInlineParent};
        self.ordinary
            .map_or(cfg!(test), |ordinary| ordinary.matches(receipt, function))
            && receipt.declaration == self.authority.declaration
            && receipt.field_symbol == self.authority.field
            && receipt.field_index == self.authority.field_index
            && receipt.source_call == self.authority.call
            && receipt.nominal_span == self.nominal_span
            && receipt.field_span == self.field_span
            && receipt.projection_span == self.projection_span
            && receipt.call_span == self.authority.call_span
            && matches!(
                (receipt.parent_origin, self.authority.parent),
                (PrivateInlineParent::Parameter { .. }, Parent::Parameter(_))
                    | (PrivateInlineParent::Element { .. }, Parent::Element { .. })
            )
            && match (receipt.use_, self.authority.use_) {
                (PrivateInlineConsumer::Append { .. }, Use::Append) => true,
                (
                    PrivateInlineConsumer::Direct { callee, parameter },
                    Use::Direct {
                        parameter: source_parameter,
                        ..
                    },
                ) => {
                    parameter == source_parameter
                        && module
                            .function(callee)
                            .map(|function| function.origin.span())
                            == self.callee_span
                }
                _ => false,
            }
    }
}

#[test]
fn concrete_value_field_authority_is_exact_and_excludes_unapproved_neighbors() {
    for rooted in [false, true] {
        check_concrete_value_field_authority(rooted);
    }
}

#[cfg(test)]
fn check_concrete_value_field_authority(rooted: bool) {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::{
        name_resolution::SourceUnitInput, ownership_checking::owned_compilation_unit_view,
        source::SourceMap, type_checking::standard_environments,
    };
    let source = r#"package p
class R(var n: Int) { deinit() { println("dR") } }
value class V(var xs: MutableList<Int>, var r: R)
value class W(var xs: MutableList<Int>, var s: String)
fun push(inout xs: MutableList<Int>, own n: Int): Unit { xs.add(n) }
fun a(inout x: V) { x.xs.add(2) }
fun b(inout x: V) { push(&x.xs, 3) }
fun c(i: Int) { val vs = mutableListOf(V(mutableListOf(1), R(8))); vs[i].xs.add(4); println("${vs.size}") }
fun d(inout vs: MutableList<V>) { push(&vs[0].xs, 5) }
fun neighbor(inout x: W) { x.xs.add(6) }
"#;
    let mut sources = SourceMap::new();
    let (id, file) = parsed(&mut sources, "p/main.ko", source);
    let inputs = [if rooted {
        SourceUnitInput::new("root", "p/main.ko", id, &file)
    } else {
        SourceUnitInput::memory_document(id, &file)
    }];
    let (names_env, types_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &names_env, &types_env);
    let view =
        owned_compilation_unit_view(&sources, &inputs, &names, &types_env, &typed, &owned).unwrap();
    let evidence = Evidence::new(&view);
    let mut candidates = Vec::new();
    for descriptor in typed.types().container_appends() {
        if let Some(authority) = nominate(&evidence, descriptor.expression(), descriptor.receiver())
        {
            candidates.push(authority);
            assert!(nominate(&evidence, descriptor.expression(), descriptor.element()).is_none());
        }
    }
    for call in typed.types().calls() {
        let Some(arguments) = call.source_arguments(&file) else {
            continue;
        };
        for argument in arguments {
            let operand = UnitExpressionId::new(call.expression().source_unit(), argument.value);
            if let Some(authority) = nominate(&evidence, call.expression(), operand)
                && matches!(authority.use_, Use::Direct { .. })
            {
                candidates.push(authority);
            }
        }
    }
    assert_eq!(candidates.len(), 4, "{candidates:?}");
    use lang_frontend::ownership_checking::UnitLoweringFacts;
    for a in &candidates {
        let receipt = owned
            .ownership()
            .vpl01(typed.types(), a.call)
            .expect("ordinary planner-issued VPL receipt");
        let (root, index) = match a.parent {
            Parent::Parameter(root) => (root, None),
            Parent::Element { root, index, .. } => (root, Some(index)),
        };
        assert_eq!(
            receipt.site(),
            lang_frontend::ownership_checking::Vpl01Site {
                source: id,
                call: a.call,
                operand: a.operand,
                parent: a.parent_expression,
                index,
                root,
                declaration: a.declaration,
                field: a.field
            }
        );
        let function = receipt.function();
        assert_eq!(function.source_unit(), a.call.source_unit());
        assert_eq!(
            owned.ownership().vpl01_in_function(typed.types(), function),
            Some(receipt)
        );
        if sources.slice(a.call_span).unwrap() == "vs[i].xs.add(4)" {
            let (declaration, initializer, initializer_span) = receipt
                .local_formation()
                .expect("actual completed local root formation");
            assert_eq!(sources.slice(declaration).unwrap(), "vs");
            assert_eq!(
                file.ast()
                    .expressions()
                    .get(initializer.expression())
                    .unwrap()
                    .span(),
                initializer_span
            );
            assert_eq!(
                sources.slice(initializer_span).unwrap(),
                "mutableListOf(V(mutableListOf(1), R(8)))"
            );
        } else {
            assert!(receipt.local_formation().is_none());
        }
        assert_eq!(receipt.begin(), a.begin);
        assert_eq!(receipt.end(), a.call_span);
        assert_eq!(receipt.receiver(), matches!(a.use_, Use::Append));
        match receipt.token() {
            lang_frontend::ownership_checking::UnitIterationCleanupAction::EndReceiverLoan(
                fact,
            ) => assert_eq!(
                evidence.receivers.get(&a.call).copied().flatten(),
                Some(fact)
            ),
            lang_frontend::ownership_checking::UnitIterationCleanupAction::EndCallLoan(loan) => {
                assert_eq!(
                    evidence.loans.get(&a.call).map(Vec::as_slice),
                    Some(&[loan][..])
                )
            }
            _ => panic!("unexpected ordinary token"),
        }
    }
    for call in typed
        .types()
        .container_appends()
        .iter()
        .map(|a| a.expression())
        .chain(typed.types().calls().iter().map(|a| a.expression()))
    {
        if candidates.iter().all(|a| a.call != call) {
            assert!(owned.ownership().vpl01(typed.types(), call).is_none());
        }
    }

    let names_and_spans = candidates
        .iter()
        .map(|a| {
            (
                sources.slice(a.call_span).unwrap(),
                sources.slice(a.begin).unwrap(),
                a,
            )
        })
        .collect::<Vec<_>>();
    for (call, begin) in [
        ("x.xs.add(2)", "x.xs"),
        ("push(&x.xs, 3)", "&"),
        ("vs[i].xs.add(4)", "vs[i].xs"),
        ("push(&vs[0].xs, 5)", "&"),
    ] {
        let matched = names_and_spans
            .iter()
            .filter(|row| row.0 == call && row.1 == begin)
            .collect::<Vec<_>>();
        assert_eq!(matched.len(), 1, "{names_and_spans:?}");
        assert_eq!(matched[0].2.field_index, 0);
    }
    assert!(
        candidates
            .iter()
            .all(|a| nominate(&evidence, a.call, a.operand) == Some(*a))
    );
    assert!(nominate(&evidence, candidates[0].call, candidates[1].operand).is_none());
    let (foreign_names, foreign_typed, foreign_owned) =
        analyze(&sources, &inputs, &names_env, &types_env);
    assert!(
        owned
            .ownership()
            .vpl01(foreign_typed.types(), candidates[0].call)
            .is_none()
    );
    assert!(
        owned_compilation_unit_view(
            &sources,
            &inputs,
            &names,
            &types_env,
            &typed,
            &foreign_owned
        )
        .is_err()
    );
    assert!(
        owned_compilation_unit_view(
            &sources,
            &inputs,
            &foreign_names,
            &types_env,
            &typed,
            &owned
        )
        .is_err()
    );
    assert!(
        owned_compilation_unit_view(
            &sources,
            &inputs,
            &names,
            &types_env,
            &foreign_typed,
            &owned
        )
        .is_err()
    );
    let mut foreign_sources = SourceMap::new();
    let (foreign_id, foreign_file) = parsed(&mut foreign_sources, "p/main.ko", source);
    let foreign_inputs = [if rooted {
        SourceUnitInput::new("root", "p/main.ko", foreign_id, &foreign_file)
    } else {
        SourceUnitInput::memory_document(foreign_id, &foreign_file)
    }];
    assert!(
        owned_compilation_unit_view(
            &foreign_sources,
            &foreign_inputs,
            &names,
            &types_env,
            &typed,
            &owned
        )
        .is_err()
    );

    #[cfg(feature = "loan-observation-test-support")]
    {
        use lang_frontend::ownership_checking::{
            Vpl01Site, legacy_ownership_eq, observe_vpl01_private,
        };
        let sites = candidates
            .iter()
            .map(|a| {
                let (root, index) = match a.parent {
                    Parent::Parameter(root) => (root, None),
                    Parent::Element { root, index, .. } => (root, Some(index)),
                };
                Vpl01Site {
                    source: id,
                    call: a.call,
                    operand: a.operand,
                    parent: a.parent_expression,
                    index,
                    root,
                    declaration: a.declaration,
                    field: a.field,
                }
            })
            .collect::<Vec<_>>();
        let observe = |sites: &[Vpl01Site]| {
            let (product, rows) =
                observe_vpl01_private(&sources, &inputs, &names, &types_env, &typed, sites)
                    .unwrap();
            assert!(legacy_ownership_eq(owned.ownership(), &product));
            rows
        };
        let rows = observe(&sites);
        assert_eq!(rows.len(), 4, "{rows:?}");
        for a in &candidates {
            let matched = rows
                .iter()
                .filter(|row| row.site.call == a.call)
                .collect::<Vec<_>>();
            assert_eq!(matched.len(), 1);
            assert_eq!(matched[0].begin, a.begin);
            assert_eq!(matched[0].end, a.call_span);
            assert_eq!(matched[0].receiver, matches!(a.use_, Use::Append));
            match &matched[0].token {
                lang_frontend::ownership_checking::UnitIterationCleanupAction::EndReceiverLoan(
                    fact,
                ) => {
                    assert_eq!(
                        evidence.receivers.get(&a.call).copied().flatten(),
                        Some(fact)
                    );
                }
                lang_frontend::ownership_checking::UnitIterationCleanupAction::EndCallLoan(
                    loan,
                ) => {
                    assert_eq!(
                        evidence.loans.get(&a.call).map(Vec::as_slice),
                        Some(&[loan][..])
                    );
                }
                _ => panic!("unexpected actual pending token"),
            }
        }
        assert!(observe(&[]).is_empty());
        assert!(observe(&[sites[0], sites[0]]).is_empty());
        assert!(
            observe(&[Vpl01Site {
                source: foreign_id,
                ..sites[0]
            }])
            .is_empty()
        );
        assert!(
            observe(&[Vpl01Site {
                operand: sites[1].operand,
                ..sites[0]
            }])
            .is_empty()
        );
        assert!(
            observe(&[Vpl01Site {
                field: sites[0].root,
                ..sites[0]
            }])
            .is_empty()
        );
        let element = *sites.iter().find(|site| site.index.is_some()).unwrap();
        assert!(
            observe(&[Vpl01Site {
                index: Some(sites[0].parent),
                ..element
            }])
            .is_empty()
        );
    }
}

// Two valid call-specific receipts in one ordinary item do not authorize the
// deliberately one-formation-per-function physical contract, under either layout.
#[test]
fn vpl01_one_actual_formation_per_function_is_required() {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::{
        name_resolution::SourceUnitInput, ownership_checking::UnitLoweringFacts, source::SourceMap,
        type_checking::standard_environments,
    };
    let source = r#"package p
class R(var n: Int) { deinit() { println("dR") } }
value class V(var xs: MutableList<Int>, var r: R)
fun once(inout x: V) { x.xs.add(1) }
fun twice(inout x: V) { x.xs.add(2); x.xs.add(3) }
fun host() { val cb: () -> Unit = { val vs = mutableListOf(V(mutableListOf(1), R(8))); vs[0].xs.add(9); println("${vs.size}") }; cb() }
fun hostWithOrdinary(inout x: V) { val cb: () -> Unit = { val vs = mutableListOf(V(mutableListOf(1), R(8))); vs[0].xs.add(10); println("${vs.size}") }; cb(); x.xs.add(4) }
"#;
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (id, file) = parsed(&mut sources, "p/main.ko", source);
        let inputs = [if rooted {
            SourceUnitInput::new("root", "p/main.ko", id, &file)
        } else {
            SourceUnitInput::memory_document(id, &file)
        }];
        let (ne, te) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &ne, &te);
        let facts = owned.ownership();
        let descriptor = typed.types().container_appends();
        assert_eq!(descriptor.len(), 6);
        let receipt = |text: &str| {
            let row = descriptor
                .iter()
                .find(|row| sources.slice(row.span()).unwrap() == text)
                .expect("actual call");
            facts.vpl01(typed.types(), row.expression())
        };
        let single = receipt("x.xs.add(1)").expect("actual call receipt");
        let first = receipt("x.xs.add(2)").expect("actual first call receipt");
        let second = receipt("x.xs.add(3)").expect("actual second call receipt");
        assert_eq!(
            facts.vpl01_in_function(typed.types(), single.function()),
            Some(single)
        );
        assert_eq!(first.function(), second.function());
        assert_ne!(first.function(), single.function());
        assert!(
            facts
                .vpl01_in_function(typed.types(), first.function())
                .is_none()
        );
        let item = |name: &str| {
            let declaration = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|row| sources.slice(row.name_span()).unwrap() == name)
                .expect("host declaration");
            lang_frontend::type_checking::UnitItemId::new(
                declaration.source_unit(),
                declaration.root(),
            )
        };
        assert!(receipt("vs[0].xs.add(9)").is_none());
        assert!(
            facts
                .vpl01_in_function(typed.types(), item("host"))
                .is_none()
        );
        assert!(receipt("vs[0].xs.add(10)").is_none());
        let actual = receipt("x.xs.add(4)").expect("unrelated ordinary host receipt survives");
        assert_eq!(actual.function(), item("hostWithOrdinary"));
        assert_eq!(
            facts.vpl01_in_function(typed.types(), actual.function()),
            Some(actual)
        );
    }
}
