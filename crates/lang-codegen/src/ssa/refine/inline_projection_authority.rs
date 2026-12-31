//! VPL-01 private source authority experiment. This is not a production Refine admission.
//! The physical loan, operation and its only consumer require independent verification before
//! the existing SPEC-1575 negative can be opened.
use lang_frontend::{
    name_resolution::{
        DeclarationId, SymbolKind, UnitReferenceTarget, UnitSymbolId, ValidatedCompilationUnitNames,
    },
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitLoanTarget, UnitLoweringFacts, UnitOwnershipPlace,
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget, ValidatedCompilationUnitOwnership,
    },
    parser::{Expression, ParsedFile},
    source::Span,
    type_checking::{
        BuiltinType, Copyability, IntrinsicTypeConstructor, NominalKind, ParameterMode,
        SequentialContainerKind, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId, UnitTypeId, UnitTypeKind,
        ValidatedCompilationUnitTypes,
    },
};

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
    operand: UnitExpressionId,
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
fn nominate(
    names: &ValidatedCompilationUnitNames,
    typed: &ValidatedCompilationUnitTypes,
    owned: &ValidatedCompilationUnitOwnership,
    parsed: &ParsedFile,
    call: UnitExpressionId,
    operand: UnitExpressionId,
) -> Option<Authority> {
    if !owned.ownership().is_compatible_with(typed) {
        return None;
    }
    let owned: &dyn UnitLoweringFacts = owned.ownership();
    let typed = typed.types();
    let source = call.source_unit();
    if operand.source_unit() != source {
        return None;
    }
    let nodes = parsed.ast().expressions();
    let call_span = nodes.get(call.expression()).ok()?.span();
    let source_id = names
        .names()
        .index()
        .source_units()
        .get(source.index())?
        .source_id();
    if call_span.source_id() != source_id
        || nodes.get(operand.expression()).ok()?.span().source_id() != source_id
    {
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
        let mut refs = names.names().references().iter().filter(|reference| {
            reference.source_unit() == source && reference.span() == node.span()
        });
        let UnitReferenceTarget::Symbol(symbol) = refs.next()?.target() else {
            return None;
        };
        (refs.next().is_none() && symbol.source_unit() == source).then_some(*symbol)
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
        if !matches!(
            kind(root)?,
            SymbolKind::Variable | SymbolKind::ValueParameter
        ) || owned.binding_kind(root) == Some(OwnershipBindingKind::Shared)
            || !list(typed.symbol_type(root)?, owner)
        {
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
            Parent::Element { root, .. } => {
                place.root() == root
                    && place
                        .as_terminal_element_path()
                        .is_some_and(|(fields, elements)| fields.is_empty() && elements.len() == 1)
            }
        }
    };
    let mut loans = owned.loans().iter().filter(|loan| loan.call() == call);
    let use_ = if let Some(append) = typed.container_append(call) {
        let fact = owned.receiver_fact(call)?;
        if append.expression() != call
            || append.receiver() != operand
            || append.container_type() != target
            || append.element_type() != int
            || append.result_type() != unit
            || append.span() != call_span
            || append.element().source_unit() != source
            || typed.expression_falls_through(append.element()) != Some(true)
            || fact.source() != UnitCallReceiverOrigin::Expression(operand)
            || fact.kind() != UnitReceiverOwnershipKind::ExclusiveLoan
            || !fact.is_receiver_reservation()
            || fact.activation_point() != Some(call)
            || fact.receiver_type() != target
            || fact.end_span() != call_span
            || !matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place) if placed(place))
            || loans.next().is_some()
        {
            return None;
        }
        Use::Append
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
            || owned.receiver_fact(call).is_some()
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
            || loan.end_span() != call_span
            || !matches!(loan.target(), UnitLoanTarget::Place(place) if placed(place))
            || arguments.iter().any(|argument| {
                typed.expression_falls_through(UnitExpressionId::new(source, argument.value))
                    != Some(true)
            })
        {
            return None;
        }
        Use::Direct {
            target: target_declaration,
            parameter: argument.parameter_index(),
        }
    };
    Some(Authority {
        call,
        call_span,
        operand,
        parent,
        owner,
        declaration: *declaration,
        field: field.field(),
        field_index,
        target,
        use_,
    })
}

#[test]
fn concrete_value_field_authority_is_exact_and_excludes_unapproved_neighbors() {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };
    let source = r#"package p
class R(var n: Int) { deinit() { println("dR") } }
value class V(var xs: MutableList<Int>, var r: R)
value class W(var xs: MutableList<Int>, var s: String)
fun push(inout xs: MutableList<Int>, own n: Int): Unit { xs.add(n) }
fun a(inout x: V) { x.xs.add(2) }
fun b(inout x: V) { push(&x.xs, 3) }
fun c(inout vs: MutableList<V>, i: Int) { vs[i].xs.add(4) }
fun d(inout vs: MutableList<V>, i: Int) { push(&vs[i].xs, 5) }
fun neighbor(inout x: W) { x.xs.add(6) }
"#;
    let mut sources = SourceMap::new();
    let (id, file) = parsed(&mut sources, "p/main.ko", source);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", id, &file)];
    let (names_env, types_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &names_env, &types_env);
    let mut append = Vec::new();
    for descriptor in typed.types().container_appends() {
        if let Some(authority) = nominate(
            &names,
            &typed,
            &owned,
            &file,
            descriptor.expression(),
            descriptor.receiver(),
        ) {
            append.push(authority);
            assert!(
                nominate(
                    &names,
                    &typed,
                    &owned,
                    &file,
                    descriptor.expression(),
                    descriptor.element()
                )
                .is_none()
            );
        }
    }
    assert_eq!(append.len(), 2, "{append:?}");
    let (_, _, foreign_owned) = analyze(&sources, &inputs, &names_env, &types_env);
    assert!(
        nominate(
            &names,
            &typed,
            &foreign_owned,
            &file,
            append[0].call,
            append[0].operand,
        )
        .is_none(),
        "identical spelling from another analysis is not authority"
    );
    let mut direct = Vec::new();
    for call in typed.types().calls() {
        let Some(arguments) = call.source_arguments(&file) else {
            continue;
        };
        for argument in arguments {
            let operand = UnitExpressionId::new(call.expression().source_unit(), argument.value);
            if let Some(authority) =
                nominate(&names, &typed, &owned, &file, call.expression(), operand)
            {
                if matches!(authority.use_, Use::Direct { .. }) {
                    direct.push(authority);
                }
            }
        }
    }
    assert_eq!(direct.len(), 2, "{direct:?}");
    for authorities in [append, direct] {
        assert!(
            authorities
                .iter()
                .any(|a| matches!(a.parent, Parent::Parameter(_)))
        );
        assert!(
            authorities
                .iter()
                .any(|a| matches!(a.parent, Parent::Element { .. }))
        );
        assert!(authorities.iter().all(|a| a.field_index == 0));
    }
}
