//! Original non-Unit controls from the historical forced-family borrow test.
//! The forced rejection oracle is retained; this checks actual default Unit.
use super::{UnitSource, observe, original};
use crate::ssa::{
    map_provider_exits_pipeline_tests::{OrdinaryGraph as Graph, one_query as one},
    model::{EntityId, EntityType, LoanKind, Operation, Origin, SsaTypeKind},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{OwnershipBindingKind, UnitDropTarget, UnitLoanTarget},
    parser::Expression,
    type_checking::{
        Copyability, ParameterMode, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitCallTarget, UnitExpressionId, UnitTypeKind,
    },
};

#[test]
fn original_inout_root_keeps_actual_default_loan_cleanup() {
    verify_control(
        "test/inout.ko",
        "package test\nclass Resource {}\nfun mutate(inout resource: Resource): Unit {}\nfun entry(): Unit {\nvar owner = Resource()\nval result = mutate(&owner)\n}",
        "mutate",
        "mutate(&owner)",
        "owner",
        true,
    );
}

#[test]
fn original_value_class_field_keeps_actual_default_loan_cleanup() {
    verify_control(
        "test/projection.ko",
        "package test\nclass Resource {}\nvalue class Holder(val resource: Resource)\nfun inspect(resource: Resource): Unit {}\nfun entry(own holder: Holder): Unit {\nval result = inspect(holder.resource)\n}",
        "inspect",
        "inspect(holder.resource)",
        "holder.resource",
        false,
    );
}

fn verify_control(
    path: &str,
    text: &str,
    callee_name: &str,
    call_text: &str,
    value_text: &str,
    exclusive: bool,
) {
    // The original multiline Rust literal uses continuation whitespace,
    // not an authored Koven indentation prefix. Preserve the byte-exact
    // old input rather than compiling a nearby reconstructed example.
    let extracted = original(path)
        .lines()
        .map(str::trim_start)
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(extracted, text, "exact original source");
    for (layout, analyzed) in [
        ("memory", UnitSource::analyze(path, &extracted)),
        ("rooted", UnitSource::analyze_rooted(path, &extracted)),
    ] {
        let unit = analyzed.unwrap_or_else(|rejection| {
            panic!(
                "{path} {layout}: actual frontend rejected: {:?}",
                rejection.report
            )
        });
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text)
        );
        let names = unit.names().names();
        let source = names.index().source_units()[0].id();
        let ast = unit.parsed().ast();
        let typed = unit.types();
        let owned = unit.ownership();
        let entry = unit.declaration("entry", SymbolKind::Function);
        let callee = unit.declaration(callee_name, SymbolKind::Function);
        let resource = unit.declaration("Resource", SymbolKind::Classifier);
        let signature = |id| {
            typed
                .signatures()
                .declaration(id)
                .unwrap()
                .callable()
                .unwrap()
        };
        let [formal] = signature(callee).parameters() else {
            panic!("one authored callee formal");
        };
        let (mode, binding, kind, fe_kind) = if exclusive {
            (
                ParameterMode::Inout,
                OwnershipBindingKind::Exclusive,
                LoanKind::Exclusive,
                lang_frontend::ownership_checking::LoanKind::Exclusive,
            )
        } else {
            (
                ParameterMode::Borrow,
                OwnershipBindingKind::Shared,
                LoanKind::Shared,
                lang_frontend::ownership_checking::LoanKind::Shared,
            )
        };
        let formal_symbol = formal.symbol().unwrap();
        assert_eq!(formal.mode(), mode);
        assert_eq!(owned.binding_kind(formal_symbol), Some(binding));
        assert_eq!(typed.symbol_type(formal_symbol), Some(formal.ty()));
        assert_eq!(typed.copyability(formal.ty()), Copyability::MoveOnly);
        assert!(matches!(typed.types().get(formal.ty()),
                Some(UnitTypeKind::Nominal { declaration, arguments }) if *declaration == resource && arguments.is_empty()));
        let exact = |needle| {
            let [id] = ast
                .expressions()
                .iter()
                .filter_map(|(id, row)| {
                    (unit.sources().slice(row.span()) == Ok(needle)).then_some(id)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique exact expression {needle}")
            };
            UnitExpressionId::new(source, id)
        };
        let call = exact(call_text);
        let argument = exact(value_text);
        let call_desc = typed.call(call).unwrap();
        assert_eq!(call_desc.target(), UnitCallTarget::Declaration(callee));
        let source_args = call_desc.source_arguments(unit.parsed()).unwrap();
        let [src_arg] = source_args.as_slice() else {
            panic!("one source argument")
        };
        assert_eq!(src_arg.value, argument.expression());
        assert_eq!(src_arg.mode_marker.is_some(), exclusive);
        let [mapped] = call_desc.arguments() else {
            panic!("one mapped argument")
        };
        assert_eq!(
            (
                mapped.argument_index(),
                mapped.parameter_index(),
                mapped.mode(),
                mapped.parameter_type()
            ),
            (0, 0, mode, formal.ty())
        );
        assert!(owned.call_site_was_entered(call));
        assert_eq!(owned.call_may_dispatch(call), Some(true));
        assert!(owned.call_argument_completed(argument));
        let [loan] = owned.loans() else {
            panic!("one actual source loan")
        };
        assert_eq!(
            (loan.call(), loan.argument(), loan.kind()),
            (call, argument, fe_kind)
        );
        let UnitLoanTarget::Place(place) = loan.target() else {
            panic!("named source place")
        };
        let root = place.root();
        let root_expression = if exclusive { argument } else { exact("holder") };
        let node = ast.expressions().get(root_expression.expression()).unwrap();
        assert!(matches!(node.payload(), Expression::Name));
        assert!(
            matches!(names.references_at(source,node.span()),[reference] if reference.target()==&UnitReferenceTarget::Symbol(root))
        );
        let expected_fields = if exclusive {
            assert!(signature(entry).parameters().is_empty());
            assert!(owned.formed_owned_locals().contains(&root));
            assert_eq!(typed.symbol_type(root), Some(formal.ty()));
            Vec::new()
        } else {
            let [holder] = signature(entry).parameters() else {
                panic!("one authored owned Holder")
            };
            assert_eq!(holder.symbol(), Some(root));
            assert_eq!(holder.mode(), ParameterMode::Value);
            assert_eq!(owned.binding_kind(root), Some(OwnershipBindingKind::Owned));
            let holder_decl = unit.declaration("Holder", SymbolKind::Classifier);
            assert!(
                matches!(typed.types().get(holder.ty()),Some(UnitTypeKind::Nominal{declaration,arguments}) if *declaration==holder_decl && arguments.is_empty())
            );
            let [field] = typed
                .signatures()
                .declaration(holder_decl)
                .unwrap()
                .nominal()
                .unwrap()
                .fields()
            else {
                panic!("one canonical Holder field")
            };
            let projection = typed.aggregate_projection(argument).unwrap();
            assert_eq!(projection.kind(), UnitAggregateProjectionKind::Field);
            assert_eq!(
                projection.receiver(),
                UnitAggregateProjectionReceiver::Expression(root_expression)
            );
            assert_eq!(
                (projection.expression(), projection.field(), projection.ty()),
                (argument, field.symbol(), formal.ty())
            );
            assert_eq!(field.ty(), formal.ty());
            vec![field.symbol()]
        };
        assert_eq!(place.as_field_path(), Some(expected_fields.as_slice()));
        let cleanup = one(
            owned
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(root)),
            "one source root cleanup",
        )
        .unwrap();
        assert_eq!(
            cleanup.value_origin().source_id(),
            unit.parsed().source_id()
        );

        let (lowered, routes) = observe(|| unit.lower_entry(entry));
        let (program, id) = lowered.unwrap_or_else(|error| {
            panic!("{path} {layout}: default lowering rejected: {error:?}, {routes:?}")
        });
        verify_program(&program).expect("actual ordinary SSA");
        crate::llvm::render_verified_program(&program).expect("actual LLVM");
        let module = program.module(id.module()).unwrap();
        let f = module.function(id).unwrap();
        let sink = one(
            module
                .functions
                .iter()
                .filter(|row| row.origin == Origin::Source(unit.declaration_span(callee))),
            "actual source sink",
        )
        .unwrap();
        assert_eq!(f.origin, Origin::Source(unit.declaration_span(entry)));
        for function in [f, sink] {
            let span = function.origin.span();
            let key = (function.name.clone(), span.start(), span.end());
            let found = routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            println!(
                "borrow-controls {path} {layout} actual {found:?}: {:?}/{span:?}",
                function.id
            );
            assert_eq!(found, ["refine"]);
        }
        let [incoming @ EntityId::Loan(_)] = sink
            .block(sink.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("actual callee borrowed formal")
        };
        let EntityType::Loan {
            kind: actual_kind,
            target,
        } = sink.entity(*incoming).unwrap().ty
        else {
            panic!("actual callee loan type")
        };
        assert_eq!(actual_kind, kind);
        assert!(matches!(
            module.type_kind(target),
            Some(SsaTypeKind::HeapOwner { .. })
        ));
        assert!(sink.instructions.iter().all(|row| !matches!(
            row.operation,
            Operation::Drop { .. } | Operation::BorrowEnd { .. }
        )));
        let graph = Graph::new(f).unwrap();
        let begin=one(graph.instructions.iter().copied().filter(|row|matches!(row.operation,Operation::BorrowBegin{kind:actual,..} if actual==kind)),"one actual root loan").unwrap();
        let Operation::BorrowBegin {
            place: physical_place,
            ..
        } = begin.operation
        else {
            unreachable!()
        };
        let [root_loan @ EntityId::Loan(_)] = begin.results.as_slice() else {
            panic!("root loan result")
        };
        let root_place = graph.definition(EntityId::Place(physical_place)).unwrap();
        let Operation::RootPlace { owner } = root_place.operation else {
            panic!("named root place")
        };
        assert_eq!(root_place.origin, begin.origin);
        let owner = EntityId::Value(owner);
        let delivered = if exclusive {
            let alloc = graph.definition(owner).unwrap();
            assert!(matches!(alloc.operation,Operation::HeapAllocate{owner:ty,..} if ty==target));
            assert_eq!(unit.sources().slice(alloc.origin.span()), Ok("Resource()"));
            assert_eq!(
                f.entity(*root_loan).unwrap().ty,
                EntityType::Loan { kind, target }
            );
            *root_loan
        } else {
            let [original_holder @ EntityId::Value(_)] = f
                .block(f.entry_block().unwrap())
                .unwrap()
                .parameters
                .as_slice()
            else {
                panic!("owned Holder SSA parameter")
            };
            graph.anchored(owner, &[*original_holder]).unwrap();
            let field = one(
                graph
                    .instructions
                    .iter()
                    .copied()
                    .filter(|row| matches!(row.operation, Operation::SharedFieldLoan { .. })),
                "one actual field loan",
            )
            .unwrap();
            let Operation::SharedFieldLoan { base, field: index } = field.operation else {
                unreachable!()
            };
            assert_eq!(index, 0);
            graph.anchored(EntityId::Loan(base), &[*root_loan]).unwrap();
            assert_eq!(unit.sources().slice(field.origin.span()), Ok(value_text));
            let [result @ EntityId::Loan(_)] = field.results.as_slice() else {
                panic!("field loan result")
            };
            assert_eq!(
                f.entity(*result).unwrap().ty,
                EntityType::Loan { kind, target }
            );
            *result
        };
        let direct = one(
            graph
                .instructions
                .iter()
                .copied()
                .filter(|row| matches!(row.operation, Operation::DirectCall { .. })),
            "one actual promoted call",
        )
        .unwrap();
        assert_eq!(unit.sources().slice(direct.origin.span()), Ok(call_text));
        let Operation::DirectCall {
            callee: actual,
            receiver: None,
            arguments,
        } = &direct.operation
        else {
            panic!("ordinary direct call")
        };
        assert_eq!(*actual, sink.id);
        let [actual] = arguments.as_slice() else {
            panic!("one actual loan operand")
        };
        graph.anchored(*actual, &[delivered]).unwrap();
        if !exclusive {
            assert!(graph.anchored(*actual, &[*root_loan]).is_err());
        }
        // Both fixture functions are straight-line: strict order anchored
        // within the actual call block, not arbitrary instruction IDs.
        let position = |row: &crate::ssa::model::Instruction| {
            assert_eq!(row.block, direct.block);
            graph.position(row).unwrap()
        };
        let end = |expected| {
            one(graph.instructions.iter().copied().filter(|row|matches!(row.operation,Operation::BorrowEnd{loan} if graph.anchored(EntityId::Loan(loan),&[expected]).is_ok())),"one exact loan end").unwrap()
        };
        let root_end = end(*root_loan);
        assert!(position(root_place) < position(begin) && position(begin) < position(direct));
        assert!(position(direct) < position(root_end));
        let current_owner = if exclusive {
            let take = one(
                graph
                    .instructions
                    .iter()
                    .copied()
                    .filter(|row| matches!(row.operation, Operation::RootPlaceTake { .. })),
                "one actual exclusive writeback",
            )
            .unwrap();
            let Operation::RootPlaceTake {
                owner: previous,
                place,
            } = take.operation
            else {
                unreachable!()
            };
            graph.anchored(EntityId::Value(previous), &[owner]).unwrap();
            graph
                .anchored(EntityId::Place(place), &[EntityId::Place(physical_place)])
                .unwrap();
            let [new @ EntityId::Value(_)] = take.results.as_slice() else {
                panic!("current owner generation")
            };
            assert_ne!(*new, owner);
            assert!(position(root_end) < position(take));
            *new
        } else {
            let leaf_end = end(delivered);
            assert!(
                position(direct) < position(leaf_end) && position(leaf_end) < position(root_end)
            );
            owner
        };
        let drop = one(
            graph
                .instructions
                .iter()
                .copied()
                .filter(|row| matches!(row.operation, Operation::Drop { .. })),
            "one actual caller cleanup",
        )
        .unwrap();
        let Operation::Drop { owner: actual } = drop.operation else {
            unreachable!()
        };
        graph
            .anchored(EntityId::Value(actual), &[current_owner])
            .unwrap();
        assert_eq!(drop.origin, Origin::Source(cleanup.value_origin()));
        assert!(position(root_end) < position(drop));
        if exclusive {
            assert!(graph.anchored(EntityId::Value(actual), &[owner]).is_err());
        }
    }
}

mod projection_gate;

// The old forced oracle is unchanged. This distinct same-type sibling path
// remains outside the newly admitted one-field owning-formal slice.
#[test]
fn owned_value_class_two_fields_remain_outside_the_one_field_route() {
    const SOURCE: &str = "package test\nclass Resource {}\nvalue class Holder(val first: Resource, val second: Resource)\nfun inspect(resource: Resource): Unit {}\nfun entry(own holder: Holder): Unit { inspect(holder.second) }";
    for analyzed in [
        UnitSource::analyze("test/two-fields.ko", SOURCE),
        UnitSource::analyze_rooted("test/two-fields.ko", SOURCE),
    ] {
        let unit = analyzed.expect("same-type sibling field is accepted by frontend");
        unit.assert_frontend_clean();
        let entry = unit.declaration("entry", SymbolKind::Function);
        let holder = unit.declaration("Holder", SymbolKind::Classifier);
        let scope = unit.declaration_span(entry);
        let source = unit.names().names().index().declarations()[entry.index()].source_unit();
        let [argument] = unit
            .parsed()
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, row)| {
                (unit.sources().slice(row.span()) == Ok("holder.second")).then_some(id)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact original-style sibling field argument")
        };
        let argument = UnitExpressionId::new(source, argument);
        let typed = unit.types();
        let projection = typed.aggregate_projection(argument).unwrap();
        let [first, second] = typed
            .signatures()
            .declaration(holder)
            .unwrap()
            .nominal()
            .unwrap()
            .fields()
        else {
            panic!("two canonical fields")
        };
        assert_eq!(first.ty(), second.ty());
        assert_ne!(first.symbol(), second.symbol());
        assert_eq!(projection.field(), second.symbol());
        let [loan] = unit.ownership().loans() else {
            panic!("actual source Shared field loan")
        };
        assert_eq!(loan.argument(), argument);
        assert!(
            matches!(loan.target(),UnitLoanTarget::Place(place) if place.root().source_unit()==source
            && place.as_field_path()==Some(&[second.symbol()][..]))
        );
        assert_eq!(
            loan.kind(),
            lang_frontend::ownership_checking::LoanKind::Shared
        );
        let (lowered, routes) = observe(|| unit.lower_entry(entry));
        let error = lowered
            .err()
            .expect("the newly bounded one-field proof must not admit another field path");
        assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
        let rejected = error.span.expect("actual source rejection");
        assert_eq!(rejected.source_id(), scope.source_id());
        assert_eq!(unit.sources().slice(rejected), Ok("holder.second"));
        assert!(!routes.values().any(|rows| {
            rows.iter()
                .any(|(_, start, end)| (*start, *end) == (scope.start(), scope.end()))
        }));
    }
}
