use lang_frontend::{
    name_resolution::{
        SourceUnitInput, UnitReferenceTarget, index_compilation_unit,
        resolve_compilation_unit_names,
    },
    ownership_checking::{check_compilation_unit_ownership, owned_compilation_unit_view},
    source::SourceMap,
    type_checking::{
        BuiltinType, ParameterMode, UnitCallReceiverOrigin, UnitExpressionId, UnitTypeKind,
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

#[test]
fn ordinary_imported_reader_shared_entry_scalar_preserves_caller_and_retires_lists() {
    const APP: &str = r#"package app
class Reader(val tag: Int) {
        fun observe(items: List<Int>, scalar: Int): Unit {
            if (items.size == 2 && scalar == 1 && this.tag == 9) { println("observed") }
        }
        fun present(): Int = this.tag
    }
    fun id(input: List<Int>): borrow List<Int> from input = input
    fun consume(own value: List<Int>): Unit { println("moved") }
    fun run(reader: Reader, stop: Boolean, n: Int): Unit {
        val xs = listOf(7, 9)
        reader.observe(id(xs), if (stop) { return } else n)
        consume(xs)
    }
    fun entry(): Unit {
        val reader = Reader(9)
        val early = 2
        val continuing = 1
        run(reader, true, early)
        if (reader.present() == 9 && early == 2) { println("early caller live") }
        run(reader, false, continuing)
        if (reader.present() == 9 && continuing == 1) { println("normal caller live") }
    }"#;
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, parsed) =
            crate::ssa::unit_lower_test_support::parsed(&mut sources, "entry_scalar.ko", APP);
        let inputs = [if rooted {
            SourceUnitInput::new("codegen-reader", "app/entry_scalar.ko", source, &parsed)
        } else {
            SourceUnitInput::memory_document(source, &parsed)
        }];
        let (environment, types) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let unit = index
            .source_units()
            .iter()
            .find(|u| u.source_id() == source)
            .unwrap()
            .id();
        let locate = |needle| {
            let [(id, node)] = parsed
                .ast()
                .expressions()
                .iter()
                .filter(|(_, n)| sources.slice(n.span()).ok() == Some(needle))
                .collect::<Vec<_>>()[..]
            else {
                panic!("expected unique expression {needle}")
            };
            (UnitExpressionId::new(unit, id), node.span())
        };
        let (outer, _) = locate("reader.observe(id(xs), if (stop) { return } else n)");
        let (wrapper, _) = locate("if (stop) { return } else n");
        let (operand, _operand_span) = locate("id(xs)");
        let (value, value_span) = locate("n");
        let (exit, _) = locate("return");
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let [reference] = names
            .names()
            .references()
            .iter()
            .filter(|r| r.source_unit() == unit && r.span() == value_span)
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual unique immutable n reference");
        };
        let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
            panic!("n must resolve to its own entry symbol");
        };
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw).unwrap();
        let checked_types = raw.validate().expect("the scalar near-case is well typed");
        let typed = checked_types.types();
        let descriptor = typed.call(outer).unwrap();
        let receive = descriptor.receiver().unwrap();
        let UnitCallReceiverOrigin::Expression(receiver) = receive.origin() else {
            panic!("explicit immutable Reader source");
        };
        assert_eq!(receiver.source_unit(), unit);
        assert_eq!(
            sources
                .slice(
                    parsed
                        .ast()
                        .expressions()
                        .get(receiver.expression())
                        .unwrap()
                        .span()
                )
                .unwrap(),
            "reader"
        );
        assert_eq!(receive.mode(), ParameterMode::Borrow);
        let [a, b] = descriptor.arguments() else {
            panic!("two actual mapped arguments");
        };
        assert_eq!(
            (a.mode(), a.argument_index(), a.parameter_index()),
            (ParameterMode::Borrow, 0, 0)
        );
        assert_eq!(
            (b.mode(), b.argument_index(), b.parameter_index()),
            (ParameterMode::Borrow, 1, 1)
        );
        assert!(!a.crosses_thread() && !b.crosses_thread());
        assert_eq!(
            typed.types().get(b.parameter_type()),
            Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        );
        assert_eq!(typed.expression_type(wrapper), Some(b.parameter_type()));
        assert_eq!(typed.expression_type(value), Some(b.parameter_type()));
        assert_eq!(typed.symbol_type(*symbol), Some(b.parameter_type()));
        assert_eq!(typed.expression_falls_through(exit), Some(false));

        let ordinary = || {
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &checked_types)
                .unwrap()
        };
        let checked = ordinary()
            .validate()
            .expect("ordinary validated joint ownership");
        let [early] = checked.ownership().return_borrow_retirements_at(operand) else {
            panic!("actual early receipt");
        };
        let [normal] = checked.ownership().borrow_call_transports() else {
            panic!("actual normal receipt");
        };
        let scalar = normal.member_scalar().expect("real continuing child");
        assert_eq!((scalar.call(), scalar.argument()), (outer, wrapper));
        assert!(
            matches!(scalar.target(),lang_frontend::ownership_checking::UnitLoanTarget::Place(p) if p.root()==*symbol)
        );
        assert!(early.member_receiver().is_some());
        assert_eq!(early.member_receiver(), normal.member_receiver());
        let view = owned_compilation_unit_view(
            &sources,
            &inputs,
            &names,
            &types,
            &checked_types,
            &checked,
        )
        .unwrap();
        let entry = crate::ssa::unit_lower_test_support::declaration(&names, "app", "entry");
        let (program, entry) = crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, entry)
            .expect("ordinary genuine scalar reborrow must lower");
        crate::ssa::verify::verify_program(&program).expect("actual final SSA verifier");
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("verified LLVM");
        if rooted {
            use crate::native_tests::boxed_enum_tests::{
                assert_success, run_counted_allocations_in_order,
            };
            // The runner tracks the actual Reader (0), early List (1), and continuing List (2).
            // Int is Copyable and these scalar values do not make heap allocations.
            let output = run_counted_allocations_in_order(&llvm, &[1, 2, 0]);
            assert_success(
                &output,
                b"early caller live\nobserved\nmoved\nnormal caller live\n",
            );
        }
        let module = program.module(entry.module()).unwrap();
        let run = module
            .functions
            .iter()
            .find(|f| f.name.contains("run"))
            .unwrap();
        assert_exact_scalar_edges(run);
    }
    for rejected in [
        APP.replace("else n)", "else n + 0)"),
        APP.replace("else n)", "else xs.size)"),
        APP.replace("n: Int): Unit", "n: Int, extra: Int): Unit")
            .replace("true, early)", "true, early, 0)")
            .replace("false, continuing)", "false, continuing, 0)"),
    ] {
        use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
        let result = UnitSource::analyze("entry-scalar-unsupported.ko", &rejected);
        let Err(report) = result else {
            panic!("nearby expression must stay refused")
        };
        assert!(report.report.diagnostics.iter().any(|(_, diagnostic)| {
            diagnostic.code().to_string() == "L0164"
                && report.sources.slice(diagnostic.primary_span()) == Ok("id(xs)")
        }));
    }
}

fn assert_exact_scalar_edges(run: &crate::ssa::model::Function) {
    use crate::ssa::model::{Edge, EntityId, Operation as Op, TerminatorKind};
    let entry = run.block(run.entry_block().unwrap()).unwrap();
    let [EntityId::Loan(reader), _, EntityId::Loan(scalar)] = entry.parameters.as_slice() else {
        panic!("actual Reader, Boolean and scalar entry formals");
    };
    let rows = |block: &crate::ssa::model::Block| {
        block
            .instructions
            .iter()
            .map(|&id| run.instruction(id).unwrap())
            .collect::<Vec<_>>()
    };
    let original_reader_child = rows(entry)
        .into_iter()
        .find_map(|row| {
            if let (Op::SharedReborrow { source }, [EntityId::Loan(child)]) =
                (&row.operation, row.results.as_slice())
                && source == reader
            {
                Some(*child)
            } else {
                None
            }
        })
        .expect("actual Reader child from entry");
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &entry.terminator.as_ref().unwrap().kind
    else {
        panic!("real Bool split");
    };
    let alias = |edge: &Edge, original| {
        let target = run.block(edge.target).unwrap();
        let aliases = edge
            .arguments
            .iter()
            .zip(&target.parameters)
            .filter_map(|(arg, param)| (*arg == EntityId::Loan(original)).then_some(*param))
            .collect::<Vec<_>>();
        match aliases.as_slice() {
            [EntityId::Loan(loan)] => Some(*loan),
            [] => None,
            _ => panic!("unique physical edge alias"),
        }
    };
    let (list_source, list_child) = rows(entry)
        .into_iter()
        .find_map(|row| {
            if let (Op::BorrowCall { source, .. }, [EntityId::Loan(child)]) =
                (&row.operation, row.results.as_slice())
            {
                Some((*source, *child))
            } else {
                None
            }
        })
        .expect("actual List upstream and BorrowCall child");
    let early = run.block(when_true.target).unwrap();
    let normal = run.block(when_false.target).unwrap();
    let reader_early = alias(when_true, original_reader_child).unwrap();
    let reader_normal = alias(when_false, original_reader_child).unwrap();
    assert!(alias(when_true, *scalar).is_none());
    let scalar_normal = alias(when_false, *scalar).unwrap();
    let early_rows = rows(early);
    let early_ops = early_rows.iter().map(|i| &i.operation).collect::<Vec<_>>();
    let [
        Op::BorrowEnd { loan: e_child },
        Op::BorrowEnd { loan: e_source },
        Op::BorrowEnd { loan },
        Op::Drop { .. },
    ] = early_ops.as_slice()
    else {
        panic!("early must end original List prefix and Reader child, then drop, no scalar/method");
    };
    assert_eq!(Some(*e_child), alias(when_true, list_child));
    assert_eq!(Some(*e_source), alias(when_true, list_source));
    assert_eq!(*loan, reader_early);
    assert!(matches!(
        early.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return { .. }
    ));
    let normal_rows = rows(normal);
    let normal_ops = normal_rows.iter().map(|i| &i.operation).collect::<Vec<_>>();
    let [
        Op::SharedReborrow { source },
        Op::DirectCall {
            receiver: Some(EntityId::Loan(r)),
            arguments,
            ..
        },
        Op::BorrowEnd { loan: scalar_end },
        Op::BorrowEnd { loan: n_child },
        Op::BorrowEnd { loan: n_source },
        Op::BorrowEnd { loan: reader_end },
        Op::DirectCall { receiver: None, .. },
    ] = normal_ops.as_slice()
    else {
        panic!(
            "normal must reborrow without copying, dispatch once, then end children and consume; actual={normal_ops:?}"
        );
    };
    let [EntityId::Loan(new_scalar)] = normal_rows[0].results.as_slice() else {
        panic!("new scalar child");
    };
    assert_eq!(*source, scalar_normal);
    assert_eq!(*r, reader_normal);
    assert_eq!(arguments.get(1), Some(&EntityId::Loan(*new_scalar)));
    assert_eq!(*scalar_end, *new_scalar);
    assert_ne!(*scalar_end, scalar_normal);
    assert_eq!(Some(*n_child), alias(when_false, list_child));
    assert_eq!(Some(*n_source), alias(when_false, list_source));
    assert_eq!(*reader_end, reader_normal);
}
