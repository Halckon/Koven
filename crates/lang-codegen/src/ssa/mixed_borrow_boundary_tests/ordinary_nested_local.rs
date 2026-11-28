//! Actual ordinary lexical String borrow and owner retirement.
use crate::ssa::{
    model::{EntityId, LoanKind, Operation},
    unit_lower::lower_owned_unit_with_entry,
    unit_lower_test_support::parsed,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{check_compilation_unit_ownership, owned_compilation_unit_view},
    source::SourceMap,
    type_checking::{UnitExpressionId, check_compilation_unit_types, standard_environments},
};

#[test]
fn ordinary_nested_shared_local_uses_original_owner_and_retires_three_real_loans() {
    exercise_nested_local(false);
}

#[test]
fn ordinary_nested_shared_local_uses_the_real_factory_result_and_retires_three_loans() {
    exercise_nested_local(true);
}

fn exercise_nested_local(factory: bool) {
    const PROVIDER: &str = "fun view(source: String): borrow String from source = source";
    const APP: &str = r#"
fun sink(own value: String): Unit {}
fun run(): Unit {
    val source = "kept".clone()
    block { borrow val item = view(view(source)); println(item) }
    sink(source)
}
"#;
    let (names_env, env) = standard_environments();
    let mut cases = vec![
        (false, false, false, false),
        (true, false, false, false),
        (false, true, false, false),
        (true, true, false, false),
        (true, false, true, false),
    ];
    if factory {
        cases.push((true, false, false, true));
    }
    for (rooted, early, foreign, invalid_factory) in cases {
        let mut sources = SourceMap::new();
        let app_source = if early {
            APP.replace("    sink(source)\n", "")
                .replace("println(item) }", "sink(source); println(item) }")
        } else {
            APP.to_string()
        };
        let factory_body = if invalid_factory {
            "\"kept\""
        } else {
            "\"kept\".clone()"
        };
        let provider_text = if factory {
            format!("{PROVIDER}\nfun make(): String = {factory_body}")
        } else {
            PROVIDER.to_string()
        };
        let app_source = if factory {
            app_source.replace("\"kept\".clone()", "make()")
        } else {
            app_source
        };
        let text = if rooted {
            format!("package q\nimport p.*\n{app_source}")
        } else {
            format!("{provider_text}\n{app_source}")
        };
        let (source, app) = parsed(&mut sources, "q/app.ko", &text);
        let (provider_source, provider) = parsed(
            &mut sources,
            "p/view.ko",
            &format!("package p\n{provider_text}"),
        );
        let (foreign_source, invalid) = parsed(
            &mut sources,
            "r/invalid.ko",
            "package r\nfun sink(own v: String): Unit {}\nfun bad(): Unit { val x = \"moved\".clone(); sink(x); println(x) }",
        );
        let mut inputs = if rooted {
            vec![
                SourceUnitInput::new("root", "p/view.ko", provider_source, &provider),
                SourceUnitInput::new("root", "q/app.ko", source, &app),
            ]
        } else {
            vec![SourceUnitInput::memory_document(source, &app)]
        };
        if foreign {
            inputs.push(SourceUnitInput::new(
                "root",
                "r/invalid.ko",
                foreign_source,
                &invalid,
            ));
        }
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
            .unwrap()
            .validate()
            .unwrap();
        let check_types = || {
            check_compilation_unit_types(&sources, &inputs, &names, &env)
                .unwrap()
                .validate()
                .unwrap()
        };
        let typed = check_types();
        let declaration = |name| {
            names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.name() == name)
                .unwrap()
        };
        let run = declaration("run");
        let sink = declaration("sink");
        let view = declaration("view");
        let unit = run.source_unit();
        let locate = |spelling| {
            let mut candidates = app
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()) == Ok(spelling));
            let (id, node) = candidates.next().expect("real expression");
            assert!(candidates.next().is_none(), "{spelling}");
            (UnitExpressionId::new(unit, id), node.span())
        };
        let inner = locate("view(source)");
        let outer = locate("view(view(source))");
        let sink_call = locate("sink(source)");
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &env, &typed).unwrap();
        if early || foreign || invalid_factory {
            let (code, diagnostic_source) = if foreign {
                ("L0131", foreign_source)
            } else {
                ("L0164", source)
            };
            assert!(
                owned.diagnostics().iter().any(|d| {
                    d.code().to_string() == code
                        && d.primary_span().source_id() == diagnostic_source
                }),
                "{:?}",
                owned.diagnostics()
            );
            assert!(owned.validate().is_err());
            continue;
        }
        let owned = owned
            .validate()
            .unwrap_or_else(|rejected| panic!("{:?}", rejected.diagnostics()));
        let binding = owned
            .ownership()
            .borrow_results()
            .bindings()
            .iter()
            .find(|b| b.initializer() == outer.0)
            .expect("actual new lexical binding");
        let source_loan = binding.source_loan().expect("actual outer source");
        assert_eq!(
            (source_loan.call(), source_loan.argument()),
            (outer.0, inner.0)
        );
        let lowered =
            owned_compilation_unit_view(&sources, &inputs, &names, &env, &typed, &owned).unwrap();
        let lower = || {
            lower_owned_unit_with_entry(&lowered, run.id()).expect("real ordinary Unit assembly")
        };
        let ((program, run_fn), routes) = crate::ssa::refine::observe_routing(lower);
        verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, run_fn).unwrap();
        let module = program.module(run_fn.module()).unwrap();
        let body = module.function(run_fn).unwrap();
        assert!(
            routes.contains(&body.name),
            "actual Refine body: {routes:?}"
        );
        let [block] = body.blocks.as_slice() else {
            panic!("exact linear lexical case");
        };
        let actual = |span| {
            let mut calls = body.instructions.iter().filter(|inst| {
                inst.origin.span() == span
                    && matches!(
                        inst.operation,
                        Operation::BorrowCall { .. } | Operation::DirectCall { .. }
                    )
            });
            let row = calls.next().expect("real exact source call");
            assert!(calls.next().is_none());
            row
        };
        let inner_call = actual(inner.1);
        let outer_call = actual(outer.1);
        let consume = actual(sink_call.1);
        let Operation::BorrowCall {
            callee: provider_fn,
            arguments,
            source: root_loan,
        } = &inner_call.operation
        else {
            panic!("actual inner BorrowCall");
        };
        let root_loan = *root_loan;
        assert_eq!(arguments.as_slice(), [EntityId::Loan(root_loan)]);
        assert_eq!(
            module.function(*provider_fn).unwrap().origin.span(),
            (if rooted { &provider } else { &app })
                .ast()
                .items()
                .get(view.root())
                .unwrap()
                .span()
        );
        let [EntityId::Loan(inner_loan)] = inner_call.results.as_slice() else {
            panic!("real inner result");
        };
        let inner_loan = *inner_loan;
        assert_eq!(
            outer_call.operation,
            Operation::BorrowCall {
                callee: *provider_fn,
                arguments: vec![EntityId::Loan(inner_loan)],
                source: inner_loan,
            }
        );
        let [EntityId::Loan(outer_loan)] = outer_call.results.as_slice() else {
            panic!("real outer result");
        };
        let outer_loan = *outer_loan;
        let definition = |entity| {
            body.instructions
                .iter()
                .find(|row| row.results.as_slice() == [entity])
                .unwrap_or_else(|| panic!("missing actual definition {entity:?}"))
        };
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = definition(EntityId::Loan(root_loan)).operation
        else {
            panic!("real created backing authority");
        };
        let Operation::RootPlace { owner } = definition(EntityId::Place(place)).operation else {
            panic!("real original owner place");
        };
        let Operation::DirectCall {
            callee,
            receiver: None,
            arguments,
        } = &consume.operation
        else {
            panic!("real owning delivery");
        };
        assert_eq!(
            module.function(*callee).unwrap().origin.span(),
            app.ast().items().get(sink.root()).unwrap().span()
        );
        assert_eq!(arguments.as_slice(), [EntityId::Value(owner)]);
        if factory {
            use crate::ssa::model::TerminatorKind;
            let made = actual(locate("make()").1);
            let Operation::DirectCall {
                callee,
                receiver: None,
                arguments,
            } = &made.operation
            else {
                panic!("real owner-producing direct call");
            };
            assert!(arguments.is_empty());
            assert_eq!(made.results.as_slice(), [EntityId::Value(owner)]);
            let maker = module.function(*callee).unwrap();
            let provider_file = if rooted { &provider } else { &app };
            assert_eq!(
                maker.origin.span(),
                provider_file
                    .ast()
                    .items()
                    .get(declaration("make").root())
                    .unwrap()
                    .span()
            );
            let produced = maker
                .instructions
                .iter()
                .find(|row| matches!(row.operation, Operation::StringClone { .. }))
                .unwrap();
            let [EntityId::Value(value)] = produced.results.as_slice() else {
                panic!("one actual clone owner");
            };
            let [body] = maker.blocks.as_slice() else {
                panic!("single exact maker body");
            };
            assert_eq!(
                body.terminator.as_ref().unwrap().kind,
                TerminatorKind::Return {
                    values: vec![*value]
                }
            );
            assert!(
                !module
                    .function(run_fn)
                    .unwrap()
                    .instructions
                    .iter()
                    .any(|row| matches!(row.operation, Operation::StringClone { .. }))
            );
        }
        assert!(
            !body
                .instructions
                .iter()
                .any(|row| row.operation == Operation::Drop { owner })
        );

        let at = |id| block.instructions.iter().position(|&i| i == id).unwrap();
        let end = |loan| {
            let mut ends = body
                .instructions
                .iter()
                .filter(|row| row.operation == Operation::BorrowEnd { loan });
            let end = ends.next().expect("one physical retirement");
            assert!(ends.next().is_none(), "duplicate retirement");
            end.id
        };
        let print_span = locate("println(item)").1;
        let print = body
            .instructions
            .iter()
            .find(|row| {
                row.origin.span() == print_span
                    && matches!(row.operation, Operation::PrintString { .. })
            })
            .expect("real borrowed String observation");
        let Operation::PrintString {
            value: mut observed,
        } = print.operation
        else {
            unreachable!()
        };
        let mut seen = std::collections::BTreeSet::new();
        while observed != outer_loan {
            assert!(
                seen.insert(observed),
                "borrowed observation traces to outer result"
            );
            let Operation::SharedReborrow { source } =
                definition(EntityId::Loan(observed)).operation
            else {
                panic!("observation cannot substitute a copied owner or a different loan");
            };
            observed = source;
        }
        let [outer_end, inner_end, root_end] = [outer_loan, inner_loan, root_loan].map(end);
        assert!(
            at(inner_call.id) < at(outer_call.id)
                && at(outer_call.id) < at(print.id)
                && at(print.id) < at(outer_end)
        );
        assert!(
            at(outer_end) < at(inner_end)
                && at(inner_end) < at(root_end)
                && at(root_end) < at(consume.id)
        );

        if rooted {
            use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations};
            assert_success(&run_counted_allocations(&llvm, 1), b"kept\n");
        }
    }
}
