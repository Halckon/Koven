//! D10-R04 original standalone Unit physical witnesses. Separate from the
//! derived Project native callers, whose stdout cannot certify drop identity.
use super::{UnitSource, observe};
use crate::ssa::model::{
    EntityId, EntityType, Function, LoanKind, Operation, Origin, TerminatorKind, ValueId,
};
use lang_frontend::{
    name_resolution::{DeclarationId, SymbolKind},
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::{Expression, FunctionBody, FunctionForm, Item},
    type_checking::{ParameterMode, UnitExpressionId, UnitItemId},
};
use std::collections::BTreeSet;

mod fixture {
    include!("r04_source.rs");
}
use fixture::Kind;

fn entry_drops(
    unit: &UnitSource,
    decl: DeclarationId,
    function: &Function,
    names: &[&str],
    modes: &[ParameterMode],
    unused: &[usize],
) -> Vec<ValueId> {
    let declaration = &unit.names().names().index().declarations()[decl.index()];
    let signature = unit
        .types()
        .signatures()
        .declaration(decl)
        .unwrap()
        .callable()
        .unwrap();
    assert_eq!(signature.parameters().len(), names.len());
    assert_eq!(
        signature
            .parameters()
            .iter()
            .map(|p| p.mode())
            .collect::<Vec<_>>(),
        modes
    );
    let parameters = signature
        .parameters()
        .iter()
        .zip(names)
        .map(|(p, name)| {
            assert_eq!(p.name(), Some(*name));
            let symbol = p.symbol().unwrap();
            assert_eq!(symbol.source_unit(), declaration.source_unit());
            symbol
        })
        .collect::<Vec<_>>();
    let point = UnitDropPoint::FunctionEntry(UnitItemId::new(
        declaration.source_unit(),
        declaration.root(),
    ));
    let entry = function.block(function.entry_block().unwrap()).unwrap();
    assert_eq!(entry.parameters.len(), parameters.len());
    let mut seen = BTreeSet::new();
    let mut ordered = Vec::new();
    for drop in unit
        .ownership()
        .drops()
        .iter()
        .filter(|row| row.point() == point)
    {
        let UnitDropTarget::Named(symbol) = drop.target() else {
            panic!("actual named entry retirement")
        };
        let index = parameters.iter().position(|&p| p == symbol).unwrap();
        assert!(unused.contains(&index) && seen.insert(index));
        assert!(!drop.is_conditional_temporary());
        assert_eq!(unit.sources().slice(drop.value_origin()), Ok(names[index]));
        let EntityId::Value(owner) = entry.parameters[index] else {
            panic!("own formal ABI")
        };
        ordered.push(owner);
    }
    assert_eq!(seen, unused.iter().copied().collect());
    ordered
}

fn observed(kind: Kind, check: impl Fn(&UnitSource, DeclarationId, &Function)) {
    let original = kind.original();
    for analyze in [UnitSource::analyze, UnitSource::analyze_rooted] {
        let unit = analyze("r04-original.ko", &original).expect("old exact legal function");
        unit.assert_frontend_clean();
        let decl = unit.declaration("f", SymbolKind::Function);
        let span = unit.declaration_span(decl);
        let (lowered, routes) = observe(|| unit.lower_entry(decl));
        let (program, entry) = lowered.expect("actual original ordinary Unit");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert_eq!(function.origin, Origin::Source(span));
        assert_eq!(
            module
                .functions
                .iter()
                .filter(|row| row.origin == function.origin)
                .count(),
            1
        );
        let key = (function.name.clone(), span.start(), span.end());
        let completed = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect::<Vec<_>>();
        println!(
            "r04-original-physical {:?} origin={span:?} routes={completed:?}",
            function.id
        );
        assert_eq!(
            completed,
            ["refine"],
            "actual original target must use the newly admitted Refine family: {routes:?}"
        );
        check(&unit, decl, function);
    }
}

#[test]
#[ignore = "D10-R04 exact standalone two independent owner entry cleanup"]
fn original_two_entry_drops_retire_only_two_actual_formals() {
    observed(Kind::Node, |unit, decl, function| {
        let expected = entry_drops(
            unit,
            decl,
            function,
            &["a", "b", "value"],
            &[
                ParameterMode::Value,
                ParameterMode::Value,
                ParameterMode::Value,
            ],
            &[0, 1],
        );
        let [block] = function.blocks.as_slice() else {
            panic!("single actual source body")
        };
        let [
            EntityId::Value(a),
            EntityId::Value(b),
            EntityId::Value(value),
        ] = block.parameters.as_slice()
        else {
            panic!("three actual owned ABI parameters")
        };
        assert_eq!(BTreeSet::from([*a, *b, *value]).len(), 3);
        assert_eq!(
            expected,
            [*b, *a],
            "actual published entry rows are in original planner order"
        );
        assert!(function.loans.is_empty());
        assert_eq!(
            function.entity(EntityId::Value(*a)).unwrap().ty,
            function.entity(EntityId::Value(*value)).unwrap().ty
        );
        assert_eq!(
            function.entity(EntityId::Value(*b)).unwrap().ty,
            function.entity(EntityId::Value(*value)).unwrap().ty
        );
        assert_eq!(
            expected.iter().copied().collect::<BTreeSet<_>>(),
            BTreeSet::from([*a, *b])
        );
        let operations = block
            .instructions
            .iter()
            .map(|id| &function.instruction(*id).unwrap().operation)
            .collect::<Vec<_>>();
        let expected = expected
            .into_iter()
            .map(|owner| Operation::Drop { owner })
            .collect::<Vec<_>>();
        assert_eq!(operations, expected.iter().collect::<Vec<_>>());
        assert!(
            matches!(&block.terminator.as_ref().unwrap().kind,TerminatorKind::Return{values} if values.as_slice()==[*value])
        );
    });
}

#[test]
#[ignore = "D10-R04 exact standalone unrelated own String entry cleanup and concat"]
fn original_unrelated_string_owner_retires_before_actual_concat() {
    observed(Kind::String, |unit, decl, function| {
        let expected = entry_drops(
            unit,
            decl,
            function,
            &["unused", "text"],
            &[ParameterMode::Value, ParameterMode::Borrow],
            &[0],
        );
        let [block] = function.blocks.as_slice() else {
            panic!("single actual concat body")
        };
        let [EntityId::Value(unused), left @ EntityId::Loan(text)] = block.parameters.as_slice()
        else {
            panic!("one actual owned String and Shared String loan")
        };
        assert_eq!(expected, [*unused]);
        let declaration = &unit.names().names().index().declarations()[decl.index()];
        let ast = unit.parsed().ast();
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Expression { expression, .. },
                    ..
                },
            ..
        } = ast.items().get(declaration.root()).unwrap().payload()
        else {
            panic!("actual original expression body")
        };
        let Expression::Binary { right: rhs, .. } =
            ast.expressions().get(*expression).unwrap().payload()
        else {
            panic!("actual binary RHS")
        };
        let source = declaration.source_unit();
        let [rhs_drop] = unit
            .ownership()
            .drops()
            .iter()
            .filter(|row| {
                row.point()
                    == UnitDropPoint::AfterBinaryOperands(UnitExpressionId::new(
                        source,
                        *expression,
                    ))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual literal retirement row")
        };
        assert_eq!(
            rhs_drop.target(),
            UnitDropTarget::Temporary(UnitExpressionId::new(source, *rhs))
        );
        assert_eq!(
            rhs_drop.value_origin(),
            ast.expressions().get(*rhs).unwrap().span()
        );
        assert!(!rhs_drop.is_conditional_temporary());
        assert!(matches!(
            function.entity(*left).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        ));
        let rows = block
            .instructions
            .iter()
            .map(|id| function.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            rows.len(),
            4,
            "exact entry Drop / literal / concat / literal Drop"
        );
        let [concat] = rows
            .iter()
            .copied()
            .filter(|row| matches!(row.operation, Operation::StringConcat { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual concat")
        };
        let Operation::StringConcat {
            left: actual_left,
            right: EntityId::Value(right),
        } = concat.operation
        else {
            panic!("actual owned literal operand")
        };
        assert_eq!(actual_left, *left);
        assert_eq!(
            unit.sources().slice(concat.origin.span()),
            Ok(r#"text + "x""#)
        );
        let [literal] = rows
            .iter()
            .copied()
            .filter(|row| row.results.as_slice() == [EntityId::Value(right)])
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual right producer")
        };
        assert!(
            matches!(&literal.operation,Operation::StringLiteral{bytes,..} if bytes.as_slice()==b"x")
        );
        assert_eq!(unit.sources().slice(literal.origin.span()), Ok(r#""x""#));
        let [EntityId::Value(result)] = concat.results.as_slice() else {
            panic!("actual fresh owned result")
        };
        assert_eq!(BTreeSet::from([*unused, right, *result]).len(), 3);
        let drops = rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| match row.operation {
                Operation::Drop { owner } => Some((i, owner)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [(entry_index, entry_owner), (literal_index, literal_owner)] = drops.as_slice() else {
            panic!("exact two owned retirements")
        };
        assert_eq!((*entry_owner, *literal_owner), (*unused, right));
        let pos = |id| {
            block
                .instructions
                .iter()
                .position(|actual| *actual == id)
                .unwrap()
        };
        assert!(
            *entry_index < pos(literal.id)
                && pos(literal.id) < pos(concat.id)
                && pos(concat.id) < *literal_index
        );
        assert!(
            !rows
                .iter()
                .any(|row| matches!(row.operation,Operation::BorrowEnd{loan} if loan==*text))
        );
        assert!(
            matches!(&block.terminator.as_ref().unwrap().kind,TerminatorKind::Return{values} if values.as_slice()==[*result])
        );
    });
}
