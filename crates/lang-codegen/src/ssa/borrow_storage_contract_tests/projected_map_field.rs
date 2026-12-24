//! Rooted Unit proof for the exact authored BR-04 projected-child fixture
//! and its parent-only control. No native/Project feature acceptance.
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId, ValidatedCompilationUnitNames},
    ownership_checking::{BorrowBindingEndFact, BorrowBindingFact, UnitDropPoint, UnitLoanTarget},
    parser::{Expression, ParsedFile},
    type_checking::{
        BuiltinType, CompilationUnitTypes, NominalKind, ParameterMode, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitExpressionId, UnitTypeKind,
    },
};

fn original() -> String {
    let source = super::map_field_child_source();
    let substitutions = [
        (
            "class Table(val values: MutableMap<String, String>)",
            "value class Packet(val text: String)\nclass Table(val values: MutableMap<String, Packet>)",
        ),
        (
            r#"mutableMapOf("key" to "left")"#,
            r#"mutableMapOf("key" to Packet("left"))"#,
        ),
        (
            "borrow val child = parent",
            "borrow val child = parent.text",
        ),
    ];
    substitutions
        .into_iter()
        .fold(source.to_owned(), |source, (old, new)| {
            assert_eq!(source.matches(old).count(), 1);
            source.replace(old, new)
        })
}

#[test]
fn original_projected_map_field_child_reports_actual_unit_boundary() {
    super::diagnose_map_field_binding(&original(), true, true, false);
}

#[test]
fn projected_map_field_parent_only_reports_actual_unit_boundary() {
    let source = original();
    let child_line = "        borrow val child = parent.text\n";
    assert_eq!(source.matches(child_line).count(), 1);
    assert_eq!(source.matches("println(child)").count(), 1);
    let control =
        source
            .replacen(child_line, "", 1)
            .replacen("println(child)", "println(parent.text)", 1);
    super::diagnose_map_field_binding(&control, false, true, false);
}

type Binding = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;

pub(super) fn assert_child_projection(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    parent: &Binding,
    child: &Binding,
    ends: &[BorrowBindingEndFact<UnitSymbolId, UnitDropPoint>],
) {
    let initializer = child.initializer();
    let projection = assert_projection(file, names, typed, parent, initializer);
    assert_eq!(typed.symbol_type(child.binding()), Some(projection.ty()));
    let unique_end = |binding| {
        let [(index, end)] = ends
            .iter()
            .enumerate()
            .filter(|(_, end)| end.binding() == binding)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual lexical binding end: {binding:?}; {ends:?}");
        };
        (index, end.point())
    };
    let (child_index, child_end) = unique_end(child.binding());
    let (parent_index, parent_end) = unique_end(parent.binding());
    assert_eq!(child_end, parent_end);
    assert!(
        matches!(child_end, UnitDropPoint::AfterStatement(point) if point.source_unit() == initializer.source_unit())
    );
    assert!(child_index < parent_index);
    eprintln!(
        "diagnostic only: actual member={projection:?}, parent={parent:?}, child={child:?}, child_end={child_end:?}@{child_index}, parent_end={parent_end:?}@{parent_index}"
    );
}

/// Remove only the key and subsequent borrow scope. Keep the exact nonempty
/// Packet Map nested inside Table and the original final owner consume.
#[test]
fn projected_map_field_constructor_only_reports_actual_unit_route() {
    let source = original();
    let borrowing = r#"    val key = "key"
    block {
        borrow val parent = table.values.requireValue(key)
        borrow val child = parent.text
        println(child)
    }
"#;
    assert_eq!(source.matches(borrowing).count(), 1);
    let control = source.replacen(borrowing, "", 1);
    assert!(control.contains(r#"val table = Table(mutableMapOf("key" to Packet("left")))"#));
    assert!(control.contains("consumeTable(table)"));
    super::diagnose_map_field_binding(&control, false, true, true);
}

pub(super) fn report_constructions(
    sources: &lang_frontend::source::SourceMap,
    file: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &lang_frontend::ownership_checking::CompilationUnitOwnership,
    unit: lang_frontend::name_resolution::SourceUnitId,
) {
    for needle in [
        r#"Packet("left")"#,
        r#""key" to Packet("left")"#,
        r#"Table(mutableMapOf("key" to Packet("left")))"#,
    ] {
        let matches = file
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                (sources.slice(node.span()) == Ok(needle))
                    .then_some(UnitExpressionId::new(unit, id))
            })
            .collect::<Vec<_>>();
        let [id] = matches.as_slice() else {
            panic!("one actual source expression: {needle}")
        };
        let descriptor = typed.construction(*id);
        let plans: Vec<_> = owned
            .construction_plans()
            .iter()
            .filter(|plan| plan.construction() == *id)
            .collect();
        eprintln!(
            "diagnostic only: actual constructor {needle:?}, source={id:?}, descriptor={descriptor:?}, plans={plans:?}"
        );
        if let Some(descriptor) = descriptor {
            assert_eq!(descriptor.expression(), *id);
            assert_eq!(typed.expression_type(*id), Some(descriptor.result_type()));
        }
        for plan in plans {
            assert_eq!(plan.construction(), *id);
            for delivery in plan.deliveries() {
                assert_eq!(delivery.construction(), *id);
                assert_eq!(delivery.argument().source_unit(), unit);
                let span = file
                    .ast()
                    .expressions()
                    .get(delivery.argument().expression())
                    .unwrap()
                    .span();
                eprintln!(
                    "diagnostic only: actual delivery {delivery:?}; argument={:?}",
                    sources.slice(span)
                );
            }
        }
    }
}

/// Existing typed projection check, using the parent binding and actual source
/// expression whether the consumer is a local child or a synchronous argument.
fn assert_projection(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    parent: &Binding,
    initializer: UnitExpressionId,
) -> lang_frontend::type_checking::UnitAggregateProjectionDescriptor {
    let projection = typed
        .aggregate_projection(initializer)
        .expect("typed member projection");
    assert_eq!(projection.expression(), initializer);
    assert_eq!(projection.kind(), UnitAggregateProjectionKind::Field);
    let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
        panic!("actual expression receiver");
    };
    assert_eq!(receiver.source_unit(), parent.binding().source_unit());
    let node = file.ast().expressions().get(receiver.expression()).unwrap();
    assert!(matches!(node.payload(), Expression::Name));
    let refs = names
        .names()
        .references_at(receiver.source_unit(), node.span());
    assert!(
        matches!(refs, [reference] if reference.target() == &UnitReferenceTarget::Symbol(parent.binding()))
    );
    let parent_ty = typed.symbol_type(parent.binding()).unwrap();
    let child_ty = typed.expression_type(initializer).unwrap();
    assert_eq!(typed.expression_type(receiver), Some(parent_ty));
    assert_eq!(typed.expression_type(initializer), Some(child_ty));
    assert_eq!(projection.ty(), child_ty);
    assert_eq!(
        typed.types().get(child_ty),
        Some(&UnitTypeKind::Builtin(BuiltinType::String))
    );
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(parent_ty)
    else {
        panic!("concrete Packet");
    };
    let nominal = typed
        .signatures()
        .declaration(*declaration)
        .and_then(|item| item.nominal())
        .unwrap();
    assert_eq!(nominal.kind(), NominalKind::ValueClass);
    assert!(arguments.is_empty());
    assert!(
        nominal
            .fields()
            .iter()
            .any(|field| field.symbol() == projection.field() && field.ty() == child_ty)
    );
    projection
}

pub(super) fn report_projected_parent(
    sources: &lang_frontend::source::SourceMap,
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &lang_frontend::ownership_checking::CompilationUnitOwnership,
    parent: &Binding,
    with_child: bool,
) {
    use lang_frontend::ownership_checking::LoanKind;
    let parent_loan = parent.source_loan().expect("actual requireValue loan");
    let descriptor = typed
        .map_require_value(parent_loan.call())
        .expect("actual Map slot descriptor");
    assert_eq!(descriptor.receiver(), parent_loan.argument());
    let [loan] = owned
        .loans()
        .iter()
        .filter(|loan| {
            loan.call() == parent_loan.call() && loan.argument() == parent_loan.argument()
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual Map source loan")
    };
    assert_eq!(loan.kind(), LoanKind::Shared);
    assert_eq!(loan.target(), parent.origin());
    assert_eq!(
        typed.symbol_type(parent.binding()),
        Some(descriptor.value_type())
    );
    eprintln!("diagnostic only: Map descriptor={descriptor:?}; loan={loan:?}");
    if with_child {
        return;
    }

    // The parent-only fixture is unchanged. Observe its actual source-qualified
    // ordinary synchronous argument and normal call-end rows, if any.
    let nodes = file.ast().expressions();
    let matches = nodes
        .iter()
        .filter_map(|(id, node)| {
            (sources.slice(node.span()) == Ok("println(parent.text)"))
                .then_some(UnitExpressionId::new(parent.binding().source_unit(), id))
        })
        .collect::<Vec<_>>();
    let [call] = matches.as_slice() else {
        panic!("one actual parent field consumer")
    };
    let Expression::Call { arguments, .. } = nodes.get(call.expression()).unwrap().payload() else {
        panic!("actual direct call");
    };
    let [argument] = arguments.as_slice() else {
        panic!("one argument")
    };
    let operand = UnitExpressionId::new(call.source_unit(), argument.value);
    assert_eq!(
        sources.slice(nodes.get(argument.value).unwrap().span()),
        Ok("parent.text")
    );
    let projection = assert_projection(file, names, typed, parent, operand);
    let target = typed.call(*call).expect("actual typed direct call");
    assert_eq!(target.expression(), *call);
    assert!(target.prints_line() && target.receiver().is_none());
    let [formal] = target.arguments() else {
        panic!("one actual formal mapping")
    };
    assert_eq!(formal.argument_index(), 0);
    assert_eq!(formal.parameter_index(), 0);
    assert_eq!(formal.mode(), ParameterMode::Borrow);
    assert_eq!(formal.parameter_type(), projection.ty());

    let call_loans: Vec<_> = owned
        .loans()
        .iter()
        .filter(|row| row.call() == *call)
        .collect();
    let ends: Vec<_> = owned
        .direct_call_loan_ends()
        .iter()
        .filter(|row| row.loan().call() == *call)
        .collect();
    let exact_loan = matches!(call_loans.as_slice(), [row]
        if row.argument() == operand && row.kind() == LoanKind::Shared
            && row.target() == parent.origin());
    let exact_end = matches!((call_loans.as_slice(), ends.as_slice()), ([row], [end])
        if end.loan() == *row && end.point() == UnitDropPoint::CallReturn(*call));
    eprintln!(
        "diagnostic only: actual member={projection:?}; mapped formal={formal:?}; call={call:?}; operand={operand:?}; parent_loan={loan:?}; actual call_loans={call_loans:?}; actual direct_call_loan_ends={ends:?}; exact_shared_parent_origin={exact_loan}; exact_normal_CallReturn_end={exact_end}; parent_binding_ends={:?}",
        owned.borrow_results().ends()
    );
    // These are observations of actual rows, not synthesized certificates.
    // Missing or mismatching end rows are kept explicit, not feature passage.
    assert!(
        exact_loan && exact_end,
        "actual normal short Shared loan must end at CallReturn"
    );
    let [parent_end] = owned
        .borrow_results()
        .ends()
        .iter()
        .filter(|row| row.binding() == parent.binding())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one separate parent binding end")
    };
    assert!(
        matches!(parent_end.point(), UnitDropPoint::AfterStatement(point)
        if point.source_unit() == call.source_unit())
    );
    assert_ne!(parent_end.point(), UnitDropPoint::CallReturn(*call));
    eprintln!(
        "diagnostic only: parent remains a separate lexical end {parent_end:?}; backend admission not established"
    );
}

/// Require the existing private routing observer to identify the real entry,
/// not a guessed route based on its output. The physical inline String
/// field loan must descend from the actual Map slot loan; its end must
/// precede the independent parent end and final owner transfer.
pub(super) fn assert_refined_projection(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    routes: &[String],
    sources: &lang_frontend::source::SourceMap,
) {
    use crate::ssa::model::{EntityId, Operation};
    let function = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    assert!(routes.contains(&function.name), "{routes:?}");
    let instructions = &function.instructions;
    let [map_slot] = instructions
        .iter()
        .filter(|instruction| matches!(instruction.operation, Operation::MapRequireValue { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one real Map slot loan")
    };
    let [EntityId::Loan(parent)] = map_slot.results.as_slice() else {
        panic!("actual Map result must be a loan");
    };
    let [(field_index, field)] = instructions.iter().enumerate().filter(|(_, instruction)|
        matches!(instruction.operation, Operation::SharedFieldLoan { base, field: 0 } if base == *parent)
    ).collect::<Vec<_>>()[..] else { panic!("one actual payload field loan of the Map slot") };
    let [EntityId::Loan(child)] = field.results.as_slice() else {
        panic!("actual payload field must be a loan");
    };
    assert_ne!(child, parent);
    let [(print_index, _)] = instructions.iter().enumerate().filter(|(_, instruction)|
        matches!(instruction.operation, Operation::PrintString { value } if value == *child)
    ).collect::<Vec<_>>()[..] else { panic!("one print of the actual payload loan") };
    let end = |loan| {
        let [ordinal] = instructions.iter().enumerate().filter_map(|(index, instruction)|
            matches!(instruction.operation, Operation::BorrowEnd { loan: ended } if ended == loan).then_some(index)
        ).collect::<Vec<_>>()[..] else { panic!("one actual loan retirement: {loan:?}") };
        ordinal
    };
    let [(consume, _)] = instructions
        .iter()
        .enumerate()
        .filter(|(_, instruction)| {
            matches!(instruction.operation, Operation::DirectCall { .. })
                && sources.slice(instruction.origin.span()) == Ok("consumeTable(table)")
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("original final owner transfer")
    };
    assert!(
        field_index < print_index
            && print_index < end(*child)
            && end(*child) < end(*parent)
            && end(*parent) < consume
    );
}
