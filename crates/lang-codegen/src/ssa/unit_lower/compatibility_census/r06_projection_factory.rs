//! D10-R06: actual route diagnosis of two still-retained exact neighbors.
//! Exact old neighbors with their newly authenticated ordinary Refine routes.
mod nonempty_prefix;
mod r06_projection_paths;
use super::{UnitSource, observe};
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::result,
    model::{
        EntityId, Function, InstructionId, LoanKind, Operation, Origin, Program, ScalarConstant,
        TerminatorKind,
    },
    refine::route_gate_trace,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::SymbolKind,
    source::Span,
    type_checking::{UnitAggregateProjectionReceiver, UnitCallTarget, UnitExpressionId},
};

const ROUTING: &str = include_str!("../../refine_subset_tests/routing.rs");
const FACTORY: &str =
    include_str!("../../refine_subset_tests/temporary_sequential_for/factory_array_unit_return.rs");

fn raw(file: &str, selector: &str, marker: &str) -> String {
    assert_eq!(file.matches(selector).count(), 1);
    file.split_once(selector)
        .unwrap()
        .1
        .split_once(marker)
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
        .to_owned()
}

fn originals() -> [(&'static str, String); 2] {
    let projection = raw(
        ROUTING,
        "fn array_for_nullable_text_projection_retires_children_before_dropping_the_root() {",
        "let source = r#\"",
    );
    assert_eq!(projection.matches("{ println(label) }").count(), 1);
    assert_eq!(projection.matches("fun f(): Unit {").count(), 1);
    let projection = projection
        .replace("{ println(label) }", "{ println(label) }; break")
        .replace("fun f(): Unit {", "fun f(): Unit { while (false) {};");
    let factory = raw(
        FACTORY,
        "fn factory_array_scalar_value_argument_preserves_only_its_real_shared_loan() {",
        "const SOURCE: &str = r#\"",
    );
    assert_eq!(factory.matches("make(7, 8)").count(), 1);
    let factory = format!(
        "fun other(): Int = 8\nfun pick(): Int = other()\n{}",
        factory.replace("make(7, 8)", "make(7, pick())")
    );
    // Exact package prefix used by routing::routes_from_entry. Independent
    // source SHA-256: projection 218fa4c7d2d6051f9048c9ee3414ed2bc5d576b1b857b85fb83931f933b7d4c5
    // factory ad92a7d52e1aad6d001d022167678f2b44ee949c514b3027f603d34785951fe1.
    let projection = format!("package p\n{projection}");
    let factory = format!("package p\n{factory}");
    assert_eq!(projection.len(), 337);
    assert_eq!(factory.len(), 445);
    [
        ("prefixed-projection-break", projection),
        ("nested-scalar-producer", factory),
    ]
}

fn in_span(outer: Span, inner: Span) -> bool {
    outer.source_id() == inner.source_id()
        && outer.start() <= inner.start()
        && inner.end() <= outer.end()
}

fn expression(unit: &UnitSource, span: Span, text: &str) -> UnitExpressionId {
    let [source] = unit.names().names().index().source_units() else {
        panic!("one exact original source")
    };
    let [id] = unit
        .parsed()
        .ast()
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            (in_span(span, node.span()) && unit.sources().slice(node.span()) == Ok(text))
                .then_some(id)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored expression {text} in actual scope")
    };
    UnitExpressionId::new(source.id(), id)
}

fn actual_function<'a>(program: &'a Program, unit: &UnitSource, spelling: &str) -> &'a Function {
    let span = unit.declaration_span(unit.declaration(spelling, SymbolKind::Function));
    let [row] = program
        .modules
        .iter()
        .flat_map(|m| &m.functions)
        .filter(|f| f.origin == Origin::Source(span))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source function {spelling}")
    };
    row
}

fn direct_call(
    unit: &UnitSource,
    program: &Program,
    caller: &Function,
    callee: &str,
    text: &str,
) -> InstructionId {
    let id = expression(unit, caller.origin.span(), text);
    let target = unit.declaration(callee, SymbolKind::Function);
    let checked = unit.types().call(id).expect("actual typed direct call");
    assert_eq!(checked.target(), UnitCallTarget::Declaration(target));
    let span = unit
        .parsed()
        .ast()
        .expressions()
        .get(id.expression())
        .unwrap()
        .span();
    let function = actual_function(program, unit, callee);
    let [physical] = caller.instructions.iter().filter(|row|
        row.origin == Origin::Source(span) &&
            matches!(row.operation, Operation::DirectCall { callee, receiver: None, .. } if callee == function.id)
    ).collect::<Vec<_>>()[..] else {
        panic!("one exact authored physical call {text}")
    };
    let owned = unit.ownership();
    println!(
        "D10-R06 actual direct {text} typed={checked:?} physical={physical:?} may_dispatch={:?} contracts={:?} deliveries={:?} loans={:?} ends={:?}",
        owned.call_may_dispatch(id),
        owned
            .call_argument_contracts()
            .iter()
            .filter(|row| row.call() == id)
            .collect::<Vec<_>>(),
        owned
            .value_deliveries()
            .iter()
            .filter(|row| row.call() == id)
            .collect::<Vec<_>>(),
        owned
            .loans()
            .iter()
            .filter(|row| row.call() == id)
            .collect::<Vec<_>>(),
        owned
            .direct_call_loan_ends()
            .iter()
            .filter(|row| row.loan().call() == id)
            .collect::<Vec<_>>()
    );
    physical.id
}

fn projection(unit: &UnitSource, program: &mut Program, function: &Function) {
    // Independently authenticate the actual three source fields and their
    // receiver chain. The existing old physical oracle is not replaced.
    let scope = function.origin.span();
    let fields = [
        "make().middle",
        "make().middle.inner",
        "make().middle.inner.text",
    ];
    let mut receiver = expression(unit, scope, "make()");
    for text in fields {
        let id = expression(unit, scope, text);
        let row = unit
            .types()
            .aggregate_projection(id)
            .expect("actual field projection");
        assert_eq!(
            row.receiver(),
            UnitAggregateProjectionReceiver::Expression(receiver)
        );
        println!("D10-R06 source projection {text} {row:?}");
        receiver = id;
    }
    direct_call(unit, program, function, "make", "make()");
    direct_call(unit, program, function, "missing", "missing()");
    // Record and independently bind the actual lowered chain, allowing the
    // old compatible root-place representation or generalized root loan.
    let projected = function
        .instructions
        .iter()
        .filter_map(|row| match (&row.operation, row.results.as_slice()) {
            (Operation::SharedHeapFieldLoan { base, .. }, [EntityId::Loan(child)]) => {
                Some((*base, *child))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(projected.len(), 3, "actual Refine whole-root projection");
    assert!(projected.windows(2).all(|pair| pair[0].1 == pair[1].0));
    let root_loan = projected[0].0;
    let leaf = projected.last().unwrap().1;
    let ordinal = |matches: &dyn Fn(&Operation) -> bool| {
        let [only] = function
            .instructions
            .iter()
            .enumerate()
            .filter_map(|(i, row)| matches(&row.operation).then_some(i))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual cleanup operation")
        };
        only
    };
    let mut previous =
        ordinal(&|op| matches!(op, Operation::NullableLoanIsNull { source } if *source == leaf));
    for loan in projected
        .iter()
        .map(|(_, child)| *child)
        .rev()
        .chain([root_loan])
    {
        let end =
            ordinal(&|op| matches!(op, Operation::BorrowEnd { loan: ended } if *ended == loan));
        assert!(previous < end);
        previous = end;
    }
    let begin = result(function, EntityId::Loan(root_loan)).unwrap();
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = begin.operation
    else {
        panic!("actual Shared root");
    };
    let root = result(function, EntityId::Place(place)).unwrap();
    let owner = match &root.operation {
        Operation::RootPlace { owner } if projected.len() == 3 => *owner,
        Operation::FieldPlace { base, .. } if projected.len() == 2 => {
            let payload = result(function, EntityId::Place(*base)).unwrap();
            let Operation::HeapPayloadPlace { owner } = payload.operation else {
                panic!("actual root's first field place");
            };
            owner
        }
        other => panic!("unrecognized actual root {other:?}"),
    };
    let producer = result(function, EntityId::Value(owner)).unwrap();
    assert!(
        matches!(producer.operation, Operation::DirectCall { callee, .. } if callee == actual_function(program, unit, "make").id)
    );
    let drop = ordinal(&|op| matches!(op, Operation::Drop { owner: actual } if *actual == owner));
    assert!(previous < drop);
    println!("D10-R06 actual projection root={owner:?} chain={projected:?} drop={drop}");
    r06_projection_paths::assert_provider_paths(program, function, unit.sources());
}

fn factory(unit: &UnitSource, program: &mut Program, function: &Function) {
    let make = direct_call(unit, program, function, "make", "make(7, pick())");
    let produce = direct_call(unit, program, function, "pick", "pick()");
    let pick = actual_function(program, unit, "pick").clone();
    let leaf = direct_call(unit, program, &pick, "other", "other()");
    let other = actual_function(program, unit, "other").clone();
    assert_nested_factory_transfer(
        program,
        unit.sources(),
        function,
        &pick,
        &other,
        [make, produce, leaf],
    );

    let owned = unit.ownership();
    let provider = expression(unit, function.origin.span(), "make(7, pick())");
    let [plan] = owned
        .iterations()
        .iter()
        .filter(|row| row.descriptor().source() == provider)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual iteration plan for this provider")
    };
    println!("D10-R06 actual nested provider={provider:?} plan={plan:?}");
}

fn assert_nested_factory_transfer(
    program: &mut Program,
    sources: &lang_frontend::source::SourceMap,
    function: &Function,
    pick: &Function,
    other: &Function,
    [make, produce, leaf]: [InstructionId; 3],
) {
    let leaf_call = pick.instruction(leaf).unwrap();
    let [EntityId::Value(ret)] = leaf_call.results.as_slice() else {
        panic!("actual leaf result")
    };
    let [entry] = pick.blocks.as_slice() else {
        panic!("one relay block")
    };
    assert_eq!(entry.instructions.as_slice(), [leaf]);
    assert!(entry.parameters.is_empty());
    assert!(
        matches!(&entry.terminator.as_ref().unwrap().kind,TerminatorKind::Return{values} if values.as_slice()==[*ret])
    );
    let [entry] = other.blocks.as_slice() else {
        panic!("one literal leaf block")
    };
    let [literal] = entry.instructions.as_slice() else {
        panic!("one literal leaf operation")
    };
    let literal = other.instruction(*literal).unwrap();
    assert!(matches!(
        literal.operation,
        Operation::Constant(ScalarConstant::Integer(8))
    ));
    let [EntityId::Value(value)] = literal.results.as_slice() else {
        panic!("actual literal result")
    };
    assert!(
        matches!(&entry.terminator.as_ref().unwrap().kind,TerminatorKind::Return{values} if values.as_slice()==[*value])
    );
    assert!(entry.parameters.is_empty());
    assert_eq!(sources.slice(literal.origin.span()), Ok("8"));
    let prove = function.instruction(produce).unwrap();
    let factory = function.instruction(make).unwrap();
    let Operation::DirectCall { arguments, .. } = &factory.operation else {
        panic!("actual factory")
    };
    let [EntityId::Loan(seed), computed @ EntityId::Value(_)] = arguments.as_slice() else {
        panic!("real Borrow and Value arguments")
    };
    assert_eq!(prove.results.as_slice(), [*computed]);
    assert_eq!(prove.block, factory.block);
    let [EntityId::Value(provider)] = factory.results.as_slice() else {
        panic!("actual provider")
    };
    let block = function.block(factory.block).unwrap();
    let rows = block
        .instructions
        .iter()
        .map(|id| function.instruction(*id).unwrap())
        .collect::<Vec<_>>();
    let position = |id| rows.iter().position(|inst| inst.id == id).unwrap();
    let [seed_begin] = rows
        .iter()
        .filter(|inst| {
            matches!(
                inst.operation,
                Operation::BorrowBegin {
                    kind: LoanKind::Shared,
                    ..
                }
            ) && inst.results.as_slice() == [EntityId::Loan(*seed)]
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one seed loan")
    };
    let (seed_place, seed_scalar) = authored_seed(function, sources, seed_begin.id)
        .expect("actual authored Int 7 root → shared loan");
    assert!(
        position(seed_scalar) < position(seed_place)
            && position(seed_place) < position(seed_begin.id)
    );
    let mut wrong = function.clone();
    wrong.instructions[seed_scalar.index()].operation =
        Operation::Constant(ScalarConstant::Integer(9));
    let id = wrong.id;
    let saved = std::mem::replace(
        program
            .module_mut(id.module())
            .unwrap()
            .function_mut(id)
            .unwrap(),
        wrong,
    );
    let verified = verify_program(program);
    let rejected = authored_seed(
        program.module(id.module()).unwrap().function(id).unwrap(),
        sources,
        seed_begin.id,
    )
    .is_none();
    *program
        .module_mut(id.module())
        .unwrap()
        .function_mut(id)
        .unwrap() = saved;
    verified.expect("same-type different seed is normally valid SSA");
    assert!(
        rejected,
        "same-type changed seed not accepted by source proof"
    );
    let [end] = rows
        .iter()
        .filter(|inst| matches!(inst.operation,Operation::BorrowEnd{loan} if loan==*seed))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact seed retirement")
    };
    let [root] = rows
        .iter()
        .filter(|inst| matches!(inst.operation,Operation::RootPlace{owner} if owner==*provider))
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual provider place")
    };
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("one provider place")
    };
    let [opening]=rows.iter().filter(|inst| matches!(inst.operation,Operation::BorrowBegin{place:actual,kind:LoanKind::Shared} if actual==*place)).collect::<Vec<_>>()[..] else{panic!("opening provider")};
    assert!(
        position(seed_begin.id) < position(produce)
            && position(produce) < position(make)
            && position(make) < position(end.id)
            && position(end.id) < position(root.id)
            && position(root.id) < position(opening.id)
    );
}

fn authored_seed(
    function: &Function,
    sources: &lang_frontend::source::SourceMap,
    begin: InstructionId,
) -> Option<(InstructionId, InstructionId)> {
    let row = function.instruction(begin)?;
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = row.operation
    else {
        return None;
    };
    let root = result(function, EntityId::Place(place))?;
    let Operation::RootPlace { owner } = root.operation else {
        return None;
    };
    let scalar = result(function, EntityId::Value(owner))?;
    (matches!(
        scalar.operation,
        Operation::Constant(ScalarConstant::Integer(7))
    ) && sources.slice(scalar.origin.span()) == Ok("7")
        && sources.slice(root.origin.span()) == Ok("7")
        && sources.slice(row.origin.span()) == Ok("7")
        && scalar.block == row.block
        && root.block == row.block)
        .then_some((root.id, scalar.id))
}

#[test]
#[ignore = "D10-R06 original projection and nested factory actual route diagnosis"]
fn original_projection_and_nested_factory_report_actual_route_and_receipts() {
    for (label, source) in originals() {
        for (layout, analyze) in [UnitSource::analyze_rooted, UnitSource::analyze]
            .into_iter()
            .enumerate()
        {
            let unit = analyze("p/main.ko", &source).expect("original legal neighbor");
            unit.assert_frontend_clean();
            let decl = unit.declaration("f", SymbolKind::Function);
            let span = unit.declaration_span(decl);
            let rooted = layout == 0;
            route_gate_trace::observe(&[(label, span.start(), span.end())], || {
                let (lowered, routes) = observe(|| unit.lower_entry(decl));
                let (mut program, entry) = lowered.unwrap_or_else(|error| {
                    panic!(
                        "D10-R06 {label} rooted={rooted} actual first-lowering failure {error:?}"
                    )
                });
                verify_program(&program).expect("actual valid SSA");
                crate::llvm::render_verified_program(&program).expect("actual valid LLVM");
                let function = actual_function(&program, &unit, "f").clone();
                assert_eq!(function.id, entry);
                let key = (function.name.clone(), span.start(), span.end());
                assert_eq!(
                    program
                        .modules
                        .iter()
                        .flat_map(|m| &m.functions)
                        .filter(|f| (
                            f.name.as_str(),
                            f.origin.span().start(),
                            f.origin.span().end()
                        ) == (key.0.as_str(), key.1, key.2))
                        .count(),
                    1
                );
                let [route] = routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>()[..]
                else {
                    panic!(
                        "D10-R06 {label} rooted={rooted} actual route unclassified or ambiguous: {routes:?}"
                    )
                };
                assert!(matches!(
                    route,
                    "refine" | "compatibility" | "legacy-no-refine-entry"
                ));
                if label == "prefixed-projection-break" {
                    assert_eq!(route, "refine", "exact inert prefix projection migration");
                    projection(&unit, &mut program, &function);
                } else {
                    assert_eq!(route, "refine", "exact one-hop scalar producer migration");
                    factory(&unit, &mut program, &function);
                }
                println!(
                    "D10-R06 {label} rooted={rooted} actual scoped drops={:?}",
                    unit.ownership()
                        .drops()
                        .iter()
                        .filter(|row| in_span(span, row.value_origin()))
                        .collect::<Vec<_>>()
                );
                for block in &function.blocks {
                    println!(
                        "D10-R06 {label} rooted={rooted} actual-block {:?} parameters={:?}",
                        block.id, block.parameters
                    );
                    for id in &block.instructions {
                        let row = function.instruction(*id).unwrap();
                        println!(
                            "  actual {:?} source={:?} results={:?}",
                            row.operation,
                            unit.sources().slice(row.origin.span()),
                            row.results
                        );
                    }
                    println!("  actual term={:?}", block.terminator);
                }
                route_gate_trace::verify(|asset, start, end| {
                    assert_eq!((asset, start, end), (label, span.start(), span.end()));
                    (span, route)
                });
            });
        }
    }
}
