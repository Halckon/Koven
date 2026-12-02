use crate::ssa::refine_subset_tests::route;

#[test]
fn ordinary_owned_string_identity_does_not_need_a_route_anchor() {
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};

    for source in [
        "fun f(own text: String): String { val anchor: Int? = null; return text }",
        "fun f(own text: String): String = text",
    ] {
        let (result, routed) = route(source);
        let program = result.expect("ordinary Unit lowers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "own String return must refine without an unrelated trigger: {source}"
        );
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let [EntityId::Value(owner)] = function
            .block(function.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("one original String owner")
        };
        assert!(function.blocks.iter().any(|block| matches!(
            block.terminator.as_ref().map(|term| &term.kind),
            Some(TerminatorKind::Return { values }) if values.as_slice() == [*owner]
        )));
        assert!(function.instructions.iter().all(|inst| !matches!(
            inst.operation,
            Operation::Drop { .. } | Operation::StringClone { .. }
        )));
    }

    let (result, routed) = route("fun f(text: String): Int = 7");
    assert!(
        !routed,
        "a borrowed parameter is not an owned entry cleanup"
    );
    crate::ssa::verify::verify_program(&result.unwrap()).unwrap();
}

#[test]
fn ordinary_unused_owned_string_retires_at_entry_before_the_literal_result() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, Operation, ScalarConstant, TerminatorKind},
    };
    use lang_frontend::{name_resolution::SymbolKind, ownership_checking::UnitDropPoint};
    let source = r#"fun f(own text: String): Int = 7
fun main(): Unit { val text = "owned".clone(); if (f(text) == 7) { println("ok") } }"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("owned-entry-drop.ko", source)
        } else {
            UnitSource::analyze("owned-entry-drop.ko", source)
        }
        .unwrap();
        let original = unit.declaration_span(unit.declaration("f", SymbolKind::Function));
        let entry_drops = unit
            .ownership()
            .drops()
            .iter()
            .filter(|drop| {
                matches!(drop.point(), UnitDropPoint::FunctionEntry(_))
                    && drop.value_origin().start() >= original.start()
                    && drop.value_origin().end() <= original.end()
            })
            .collect::<Vec<_>>();
        let [drop] = entry_drops.as_slice() else {
            panic!("exact ownership proof for this entry");
        };
        assert!(!drop.is_conditional_temporary());
        assert_eq!(unit.sources().slice(drop.value_origin()).unwrap(), "text");
        let entry = unit.declaration("main", SymbolKind::Function);
        let (result, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
        let (program, entry) = result.unwrap();
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.origin.span() == original)
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let main = program.modules[0].function(entry).unwrap();
        let clones = main
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation, Operation::StringClone { .. })
                    && unit.sources().slice(row.origin.span()).unwrap() == r#""owned".clone()"#
            })
            .collect::<Vec<_>>();
        let [clone] = clones.as_slice() else {
            panic!("one real runtime String allocation via clone");
        };
        let [owned @ EntityId::Value(_)] = clone.results.as_slice() else {
            panic!("runtime-allocated String owner");
        };
        let calls = main
            .instructions
            .iter()
            .filter_map(|row| match &row.operation {
                Operation::DirectCall {
                    callee,
                    receiver: None,
                    arguments,
                } if *callee == f.id
                    && unit.sources().slice(row.origin.span()).unwrap() == "f(text)" =>
                {
                    Some(arguments.as_slice())
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            calls,
            [&[*owned][..]],
            "transfer the actual clone to the entry sink"
        );
        let [block] = f.blocks.as_slice() else {
            panic!("non-branching sink");
        };
        let [EntityId::Value(input)] = block.parameters.as_slice() else {
            panic!("the actual entry String owner");
        };
        let [drop, constant] = block.instructions.as_slice() else {
            panic!("only entry release and result literal");
        };
        assert_eq!(
            f.instruction(*drop).unwrap().operation,
            Operation::Drop { owner: *input }
        );
        let constant = f.instruction(*constant).unwrap();
        assert_eq!(
            constant.operation,
            Operation::Constant(ScalarConstant::Integer(7))
        );
        let [EntityId::Value(result)] = constant.results.as_slice() else {
            panic!("physical literal result");
        };
        assert!(matches!(&block.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { values } if values.as_slice() == [*result]));
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(&run_counted_allocations_in_order(&llvm, &[0]), b"ok\n");
    }
}

#[test]
fn ordinary_owned_string_entry_drop_precedes_a_checked_scalar_body() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, Operation},
    };
    use lang_frontend::name_resolution::SymbolKind;

    const DECL: &str =
        "fun f(own text: String, own initial: Int): Int { var i = initial; i += 1; return i }";
    let source = format!(
        "{DECL}\nfun main(): Unit {{ val text = \"owned\".clone(); if (f(text, 4) == 5) {{ println(\"ok\") }} }}"
    );
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("owned-string-scalar-entry.ko", &source)
        } else {
            UnitSource::analyze("owned-string-scalar-entry.ko", &source)
        }
        .unwrap();
        let original = unit.declaration_span(unit.declaration("f", SymbolKind::Function));
        let entry = unit.declaration("main", SymbolKind::Function);
        let (result, routes) = crate::ssa::refine::observe_routing(|| unit.lower_entry(entry));
        let (program, entry) = result.unwrap();
        let module = &program.modules[0];
        let f = module
            .functions
            .iter()
            .find(|f| f.origin.span() == original)
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let block = f.block(f.entry_block().unwrap()).unwrap();
        let [EntityId::Value(owner), EntityId::Value(initial)] = block.parameters.as_slice() else {
            panic!("the actual owned String and Value Int parameters");
        };
        let entry_rows = block
            .instructions
            .iter()
            .map(|instruction| f.instruction(*instruction).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(entry_rows[0].operation, Operation::Drop { owner: *owner });
        let arithmetic = entry_rows
            .iter()
            .filter(|row| matches!(row.operation, Operation::CheckedArithmetic { .. }))
            .collect::<Vec<_>>();
        let [arithmetic] = arithmetic.as_slice() else {
            panic!("one checked scalar operation on the actual entry path");
        };
        assert!(
            matches!(arithmetic.operation, Operation::CheckedArithmetic { left, .. } if left == *initial)
        );
        assert_eq!(
            f.instructions
                .iter()
                .filter(|row| matches!(row.operation, Operation::Drop { .. }))
                .count(),
            1
        );
        let main = module.function(entry).unwrap();
        let clones = main
            .instructions
            .iter()
            .filter_map(|row| match (&row.operation, row.results.as_slice()) {
                (Operation::StringClone { .. }, [owner @ EntityId::Value(_)]) => Some(*owner),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [clone] = clones.as_slice() else {
            panic!("one real native heap String allocation");
        };
        assert!(main.instructions.iter().any(|row| matches!(&row.operation,
            Operation::DirectCall { callee, receiver: None, arguments }
                if *callee == f.id && matches!(arguments.as_slice(), [actual, EntityId::Value(_)] if actual == clone)
        )));
        crate::ssa::verify::verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(&run_counted_allocations_in_order(&llvm, &[0]), b"ok\n");
    }

    let borrowed = DECL.replace("own text:", "text:");
    let (program, routed) = route(&borrowed);
    assert!(!routed, "borrowed String has no owned entry Drop");
    crate::llvm::render_verified_program(&program.unwrap()).unwrap();
}
