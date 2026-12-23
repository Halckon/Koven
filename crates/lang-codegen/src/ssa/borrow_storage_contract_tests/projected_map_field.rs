//! Diagnostic-only comparison of the exact published BR-04 projected-child
//! fixture and its parent-only control. No native/Project feature acceptance.
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId, ValidatedCompilationUnitNames},
    ownership_checking::{BorrowBindingEndFact, BorrowBindingFact, UnitDropPoint, UnitLoanTarget},
    parser::{Expression, ParsedFile},
    type_checking::{
        BuiltinType, CompilationUnitTypes, NominalKind, UnitAggregateProjectionKind,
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
    super::diagnose_map_field_binding(&original(), true, true);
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
    super::diagnose_map_field_binding(&control, false, true);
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
    let projection = typed
        .aggregate_projection(initializer)
        .expect("typed member projection");
    assert_eq!(projection.expression(), initializer);
    assert_eq!(projection.kind(), UnitAggregateProjectionKind::Field);
    let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
        panic!("actual expression receiver");
    };
    assert_eq!(receiver.source_unit(), child.binding().source_unit());
    let node = file.ast().expressions().get(receiver.expression()).unwrap();
    assert!(matches!(node.payload(), Expression::Name));
    let refs = names
        .names()
        .references_at(receiver.source_unit(), node.span());
    assert!(
        matches!(refs, [reference] if reference.target() == &UnitReferenceTarget::Symbol(parent.binding()))
    );
    let parent_ty = typed.symbol_type(parent.binding()).unwrap();
    let child_ty = typed.symbol_type(child.binding()).unwrap();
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
