//! TM07-N: strict actual named String loan for the approved Long/Float slice.
//! Observer-off and neighboring unsupported receipt shapes remain independent.
use crate::ssa::{
    model::{
        EntityId, EntityType, FunctionId, LoanKind, Operation, Origin, Program, ScalarConstant,
        SsaTypeKind, TerminatorKind,
    },
    refine::{named_receipt, route_gate_trace},
    unit_lower::{compatibility_census::observe, lower_scalar_unit_with_entry},
    unit_lower_test_support::{analyze, parsed},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SourceUnitInput, SymbolKind},
    ownership_checking::{
        OwnershipBindingKind, UnitCallArgumentOwnershipKind, UnitDropPoint, UnitDropTarget,
        UnitLoanActionCoverage, UnitLoanTarget,
    },
    source::{SourceMap, Span},
    type_checking::{
        BuiltinType, ExpressionCategory, ParameterMode, UnitCallTarget, UnitItemId,
        standard_environments,
    },
};

const BASE: &str = "fun inspect(value: String): Int = if (true) 1 else 0\nfun run(own source: String): Unit { inspect(source) }";

fn check(long: bool, rooted: bool, renamed: bool, observer_off: bool) {
    check_branch(long, rooted, renamed, observer_off, true);
}

fn check_branch(long: bool, rooted: bool, renamed: bool, observer_off: bool, take_true: bool) {
    let (signature, builtin, expected) = if long {
        (
            "Long = if (true) 1L else 0L",
            BuiltinType::Long,
            SsaTypeKind::Integer {
                bits: 64,
                signed: true,
            },
        )
    } else {
        (
            "Float = if (true) 1.0f else 0.0f",
            BuiltinType::Float,
            SsaTypeKind::Float32,
        )
    };
    let (callee_name, caller_name, owner_name) = if renamed {
        ("readNumber", "useNumber", "payload")
    } else {
        ("inspect", "run", "source")
    };
    let mut text = BASE.replace("Int = if (true) 1 else 0", signature);
    assert_ne!(text, BASE);
    if !take_true {
        assert_eq!(text.matches("if (true)").count(), 1);
        text = text.replace("if (true)", "if (false)");
    }
    if renamed {
        text = text
            .replace("inspect", callee_name)
            .replace("run", caller_name)
            .replace("source", owner_name)
            .replace("value", "borrowedText");
    }
    let layout = if rooted { "rooted" } else { "memory" };
    let mut sources = SourceMap::new();
    let (sid, file) = parsed(&mut sources, "tm07-named.ko", &text);
    assert_eq!(sources.source_text(sid), Ok(text.as_str()));
    let input = if rooted {
        SourceUnitInput::new("root", "tm07-named.ko", sid, &file)
    } else {
        SourceUnitInput::memory_document(sid, &file)
    };
    let inputs = [input];
    let (env, types) = standard_environments();
    let (names, typed, on) = analyze(&sources, &inputs, &env, &types);
    #[cfg(feature = "loan-observation-test-support")]
    let off = if observer_off {
        use lang_frontend::ownership_checking::{
            check_compilation_unit_ownership, legacy_ownership_eq, with_loan_observation,
        };
        let owned = with_loan_observation(false, || {
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                .unwrap()
                .validate()
                .unwrap()
        });
        assert!(legacy_ownership_eq(on.ownership(), owned.ownership()));
        assert!(owned.ownership().loan_action_observations().is_empty());
        Some(owned)
    } else {
        None
    };
    #[cfg(feature = "loan-observation-test-support")]
    let owned = off.as_ref().unwrap_or(&on);
    #[cfg(not(feature = "loan-observation-test-support"))]
    let owned = {
        assert!(!observer_off);
        &on
    };
    let index = names.names().index();
    let authored = |name| {
        let [row] = index
            .declarations()
            .iter()
            .filter(|row| {
                row.name() == name
                    && row.kind() == SymbolKind::Function
                    && row.name_span().source_id() == sid
                    && file.roots().contains(&row.root())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored {name}")
        };
        let span = file.ast().items().get(row.root()).unwrap().span();
        (row, span)
    };
    let (run, caller_span) = authored(caller_name);
    let (inspect, callee_span) = authored(callee_name);
    assert_eq!(run.source_unit(), inspect.source_unit());
    let raw = typed.types();
    let concrete = raw.types().builtin(builtin).unwrap();
    let [call] = raw
        .calls()
        .iter()
        .filter(|row| row.target() == UnitCallTarget::Declaration(inspect.id()))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual inspect call")
    };
    assert_eq!(call.return_type(), concrete);
    let call_id = call.expression();
    assert_eq!(call_id.source_unit(), run.source_unit());
    let string = raw.types().builtin(BuiltinType::String).unwrap();
    let [argument] = call.arguments() else {
        panic!("one actual argument descriptor")
    };
    assert_eq!(argument.mode(), ParameterMode::Borrow);
    assert_eq!(argument.category(), ExpressionCategory::Place);
    assert_eq!(argument.parameter_type(), string);
    let call_span = file
        .ast()
        .expressions()
        .get(call_id.expression())
        .unwrap()
        .span();
    let spelling = format!("{callee_name}({owner_name})");
    assert_eq!(sources.slice(call_span), Ok(spelling.as_str()));
    let run_sig = raw
        .signatures()
        .declaration(run.id())
        .unwrap()
        .callable()
        .unwrap();
    let [formal] = run_sig.parameters() else {
        panic!("one actual owned formal")
    };
    let root = formal.symbol().unwrap();
    assert_eq!(root.source_unit(), run.source_unit());
    assert_eq!(formal.ty(), string);
    assert_eq!(formal.mode(), ParameterMode::Value);
    let product = owned.ownership();
    assert_eq!(
        product.binding_kind(root),
        Some(OwnershipBindingKind::Owned)
    );
    let [loan] = product.loans_ending_at(call_id).collect::<Vec<_>>()[..] else {
        panic!("one actual Shared argument loan")
    };
    assert_eq!(
        loan.kind(),
        lang_frontend::ownership_checking::LoanKind::Shared
    );
    assert!(matches!(loan.target(), UnitLoanTarget::Place(p) if p.is_root() && p.root() == root));
    assert_eq!(loan.end_span(), call_span);
    let [contract] = product
        .call_argument_contracts_for(call_id)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual ownership argument contract")
    };
    assert_eq!(contract.argument(), loan.argument());
    assert_eq!(contract.category(), ExpressionCategory::Place);
    assert_eq!(contract.kind(), UnitCallArgumentOwnershipKind::SharedLoan);
    assert_eq!(contract.parameter_type(), string);
    assert_eq!(contract.argument_span(), loan.begin_span());
    assert_eq!(contract.call_span(), call_span);
    assert_eq!(sources.slice(loan.begin_span()), Ok(owner_name));
    let point = UnitDropPoint::CallReturn(call_id);
    let [end] = product
        .direct_call_loan_ends()
        .iter()
        .filter(|row| row.point() == point)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact actual End")
    };
    assert_eq!(end.loan(), loan);
    assert_eq!(end.preceding_drops(), 0);
    assert_eq!(end.preceding_call_loan_ends(), 0);
    let [drop] = product
        .drops()
        .iter()
        .filter(|row| row.target() == UnitDropTarget::Named(root))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual formal retirement")
    };
    assert_eq!(drop.point(), point);
    assert_eq!(sources.slice(drop.value_origin()), Ok(owner_name));
    assert_eq!(
        drop.value_origin(),
        names.names().source_units()[root.source_unit().index()]
            .resolution()
            .symbols()[root.symbol().index()]
        .span()
    );
    let caller_item = UnitItemId::new(run.source_unit(), run.root());
    let regions = product
        .loan_action_observations()
        .iter()
        .flat_map(|o| o.regions())
        .filter(|r| r.protocol_version() == 3 && r.callable() == Some(caller_item))
        .collect::<Vec<_>>();
    if observer_off {
        assert!(regions.is_empty());
    } else {
        let [region] = regions.as_slice() else {
            panic!("exactly one actual source-qualified Complete3 region")
        };
        assert_eq!(region.coverage(), UnitLoanActionCoverage::Complete);
        assert_eq!(region.call(), call_id);
    }
    println!(
        "TM07-N {builtin:?}/{layout}: actual FE root={root:?} loan={loan:?} End={end:?} Drop={drop:?}, observer_off={observer_off}"
    );
    let (((result, routes), receipts), visited) =
        route_gate_trace::observe_partial(&[caller_span, callee_span], || {
            named_receipt::observe(|| {
                observe(|| {
                    lower_scalar_unit_with_entry(
                        &sources,
                        &inputs,
                        &names,
                        &types,
                        &typed,
                        owned,
                        run.id(),
                    )
                })
            })
        });
    println!(
        "TM07-N {builtin:?}/{layout}: route visited={visited}; completed={routes:?}; actual production named receipts={}",
        receipts.len()
    );
    let (program, entry) = match result {
        Ok(result) => result,
        Err(error) => {
            let span = error.span.expect("source-qualified first failure");
            assert!(inside(caller_span, span) || inside(callee_span, span));
            println!(
                "TM07-N {builtin:?}/{layout}: FIRST_REJECTION={error:?} source={:?}; SSA/LLVM/native not run",
                sources.slice(span)
            );
            panic!("strict numeric production control must lower: {error:?}");
        }
    };
    assert!(visited);
    verify_program(&program).unwrap();
    let llvm = crate::llvm::render_verified_program(&program).unwrap();
    #[cfg(feature = "loan-observation-test-support")]
    if observer_off {
        // Exact same source/typed analysis, only the authentic observation
        // policy changes. No receipt is reconstructed or copied into off.
        let (lowered, on_receipts) = named_receipt::observe(|| {
            lower_scalar_unit_with_entry(&sources, &inputs, &names, &types, &typed, &on, run.id())
        });
        let (observed, observed_entry) = lowered.expect("same ordinary on product");
        assert_eq!(on_receipts.len(), 1);
        let actor = observed
            .module(observed_entry.module())
            .unwrap()
            .function(observed_entry)
            .unwrap();
        assert_eq!(actor.origin, Origin::Source(caller_span));
        verify_program(&observed).unwrap();
        assert_eq!(
            crate::ssa::render_program(&observed),
            crate::ssa::render_program(&program),
            "observer cannot change emitted SSA"
        );
        assert_eq!(
            crate::llvm::render_verified_program(&observed).unwrap(),
            llvm,
            "observer cannot change emitted LLVM"
        );
    }
    let identities = assert_physical(
        &program,
        entry,
        caller_span,
        callee_span,
        call_span,
        expected,
        if long {
            ScalarConstant::Integer(if take_true { 1 } else { 0 })
        } else {
            ScalarConstant::Float32((if take_true { 1.0_f32 } else { 0.0_f32 }).to_bits())
        },
    );
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    let expected_count = usize::from(!observer_off);
    assert_eq!(receipts.len(), expected_count);
    if let [receipt] = receipts.as_slice() {
        let [region] = regions.as_slice() else {
            panic!("source region")
        };
        assert_eq!(receipt.ids, region.action_ids().collect::<Vec<_>>());
        assert_eq!(receipt.callable, caller_item);
        assert_eq!(receipt.call, call_id);
        assert_eq!(receipt.caller, entry);
        let [root, begin, _, _, _] = caller.instructions.as_slice() else {
            panic!("five actual rows")
        };
        let [owner] = caller.blocks[0].parameters.as_slice() else {
            panic!("actual owner")
        };
        let [place] = root.results.as_slice() else {
            panic!("actual place")
        };
        let [loan] = begin.results.as_slice() else {
            panic!("actual loan")
        };
        assert_eq!(
            receipt.instructions,
            caller
                .instructions
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>()
        );
        assert_eq!(receipt.entities, [*owner, *place, *loan]);
    }
    for (name, span) in [(identities.0, caller_span), (identities.1, callee_span)] {
        let key = (name, span.start(), span.end());
        let paths = routes
            .iter()
            .filter_map(|(&path, rows)| rows.contains(&key).then_some(path))
            .collect::<Vec<_>>();
        assert!(paths.len() <= 1, "ambiguous actual route: {paths:?}");
        if !observer_off {
            assert_eq!(
                paths,
                ["refine"],
                "ordinary numeric named actor must actually Refine"
            );
        }
        println!(
            "TM07-N {builtin:?}/{layout}: actor={key:?}; route={paths:?} (empty=unclassified)"
        );
    }
    println!(
        "TM07-N {builtin:?}/{layout}: SSA_LLVM_VERIFIED, exact Shared loan End then owner Drop, observer_off={observer_off}; LLVM bytes={}; native not run",
        llvm.len()
    );
}

fn inside(scope: Span, span: Span) -> bool {
    scope.source_id() == span.source_id()
        && scope.start() <= span.start()
        && span.end() <= scope.end()
}

fn assert_physical(
    program: &Program,
    entry: FunctionId,
    caller_span: Span,
    callee_span: Span,
    call_span: Span,
    expected: SsaTypeKind,
    expected_constant: ScalarConstant,
) -> (String, String) {
    let module = program.module(entry.module()).unwrap();
    let caller = module.function(entry).unwrap();
    assert_eq!(caller.origin, Origin::Source(caller_span));
    let [callee] = module
        .functions
        .iter()
        .filter(|f| f.origin == Origin::Source(callee_span))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual callee FID")
    };
    assert_ne!(callee.id(), entry);
    let [block] = caller.blocks.as_slice() else {
        panic!("one caller block")
    };
    let [EntityId::Value(owner)] = block.parameters.as_slice() else {
        panic!("one owner")
    };
    let EntityType::Value(string_ty) = caller.entity(EntityId::Value(*owner)).unwrap().ty else {
        panic!("owned String formal")
    };
    assert_eq!(module.type_kind(string_ty), Some(&SsaTypeKind::StringOwner));
    let [EntityId::Loan(incoming)] = callee
        .block(callee.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("actual callee incoming Shared String")
    };
    let shared_string = EntityType::Loan {
        kind: LoanKind::Shared,
        target: string_ty,
    };
    assert_eq!(
        callee.entity(EntityId::Loan(*incoming)).unwrap().ty,
        shared_string
    );
    let [root, begin, call, end, drop] = block
        .instructions
        .iter()
        .map(|id| caller.instruction(*id).unwrap())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual named loan lifecycle")
    };
    let [EntityId::Place(place)] = root.results.as_slice() else {
        panic!("one root place")
    };
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        panic!("one Shared loan")
    };
    assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
    assert_eq!(
        caller.entity(EntityId::Loan(*loan)).unwrap().ty,
        shared_string
    );
    assert_eq!(
        begin.operation,
        Operation::BorrowBegin {
            place: *place,
            kind: LoanKind::Shared
        }
    );
    assert_eq!(call.origin, Origin::Source(call_span));
    assert!(
        matches!(&call.operation, Operation::DirectCall { callee: target, receiver: None, arguments } if *target == callee.id() && arguments == &[EntityId::Loan(*loan)])
    );
    let [EntityId::Value(result)] = call.results.as_slice() else {
        panic!("one scalar return")
    };
    let [result_ty] = callee.return_types.as_slice() else {
        panic!("one callee result type")
    };
    assert_eq!(module.type_kind(*result_ty), Some(&expected));
    assert_eq!(
        caller
            .entity(EntityId::Value(*result))
            .unwrap()
            .ty
            .semantic_type(),
        *result_ty
    );
    assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
    assert_eq!(drop.operation, Operation::Drop { owner: *owner });
    assert!(
        matches!(&block.terminator.as_ref().unwrap().kind, TerminatorKind::Return { values } if values.is_empty())
    );
    assert_eq!(selected_literal(callee), Some(expected_constant));
    (caller.name.clone(), callee.name.clone())
}

macro_rules! probe {
    ($name:ident, $long:expr, $rooted:expr) => {
        #[test]
        fn $name() {
            check($long, $rooted, false, false);
        }
    };
}
probe!(tm07_named_long_memory, true, false);
probe!(tm07_named_long_rooted, true, true);
probe!(tm07_named_float_memory, false, false);
probe!(tm07_named_float_rooted, false, true);

#[test]
fn tm07_named_numeric_false_both_layouts() {
    for long in [true, false] {
        for rooted in [false, true] {
            check_branch(long, rooted, false, false, false);
        }
    }
}

#[test]
fn tm07_named_numeric_renamed_both_layouts() {
    for long in [true, false] {
        for rooted in [false, true] {
            check(long, rooted, true, false);
        }
    }
}

#[cfg(feature = "loan-observation-test-support")]
#[test]
fn tm07_named_numeric_observer_off_both_layouts() {
    for long in [true, false] {
        for rooted in [false, true] {
            check(long, rooted, false, true);
        }
    }
}

// Examine the actual literal-if CFG, including the case where the literal
// branch has already been folded. No incoming Shared String operation is
// permitted; a same-width but different returned constant is not accepted.
fn selected_literal(callee: &crate::ssa::model::Function) -> Option<ScalarConstant> {
    use std::collections::{BTreeMap, BTreeSet};
    if !callee.instructions.iter().all(|row| {
        matches!(
            row.operation,
            Operation::Constant(_) | Operation::Copy { .. }
        )
    }) {
        return None;
    }
    let mut block = callee.entry_block()?;
    let mut values = BTreeMap::<crate::ssa::model::ValueId, ScalarConstant>::new();
    let mut seen = BTreeSet::new();
    loop {
        if !seen.insert(block) {
            return None;
        }
        let row = callee.block(block)?;
        for id in &row.instructions {
            let instruction = callee.instruction(*id)?;
            let [EntityId::Value(result)] = instruction.results.as_slice() else {
                return None;
            };
            let constant = match &instruction.operation {
                Operation::Constant(value) => value.clone(),
                Operation::Copy { source } => values.get(source)?.clone(),
                _ => return None,
            };
            values.insert(*result, constant);
        }
        let edge = match &row.terminator.as_ref()?.kind {
            TerminatorKind::Branch(edge) => edge,
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => match values.get(condition)? {
                ScalarConstant::Boolean(true) => when_true,
                ScalarConstant::Boolean(false) => when_false,
                _ => return None,
            },
            TerminatorKind::Return { values: returned } => {
                let [value] = returned.as_slice() else {
                    return None;
                };
                return values.get(value).cloned();
            }
            _ => return None,
        };
        let dst = callee.block(edge.target)?;
        if dst.parameters.len() != edge.arguments.len() {
            return None;
        }
        let mut transported = Vec::new();
        for (parameter, argument) in dst.parameters.iter().zip(&edge.arguments) {
            match (parameter, argument) {
                (EntityId::Value(to), EntityId::Value(from)) => {
                    transported.push((*to, values.get(from)?.clone()))
                }
                (EntityId::Loan(_), EntityId::Loan(_)) => {}
                _ => return None,
            }
        }
        for (id, value) in transported {
            values.insert(id, value);
        }
        block = edge.target;
    }
}

#[test]
fn tm07_named_numeric_adjacent_controls_keep_no_receipt() {
    for (text, label) in [
        (
            BASE.replace(
                "Int = if (true) 1 else 0",
                "Double = if (true) 1.0 else 0.0",
            ),
            "Double",
        ),
        (
            BASE.replace("Int = if (true) 1 else 0", "Long = if (true) 1L else 0L")
                .replace("own source", "source"),
            "borrowed root",
        ),
        (
            BASE.replace(
                "Int = if (true) 1 else 0",
                "Float = if (true) 1.0f else 0.0f",
            )
            .replace("inspect(source) }", "inspect(source); inspect(source) }"),
            "duplicate call",
        ),
        (
            BASE.replace("Int = if (true) 1 else 0", "Long = if (true) 1L else 0L")
                .replace("own source: String)", "own source: String, flag: Boolean)"),
            "extra formal",
        ),
    ] {
        for rooted in [false, true] {
            let mut sources = SourceMap::new();
            let (sid, file) = parsed(&mut sources, "tm07-named-adjacent.ko", &text);
            assert_eq!(sources.source_text(sid), Ok(text.as_str()));
            let input = if rooted {
                SourceUnitInput::new("root", "tm07-named-adjacent.ko", sid, &file)
            } else {
                SourceUnitInput::memory_document(sid, &file)
            };
            let inputs = [input];
            let (env, types) = standard_environments();
            let (names, typed, owned) = analyze(&sources, &inputs, &env, &types);
            let [run] = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|row| {
                    row.name() == "run"
                        && row.kind() == SymbolKind::Function
                        && row.name_span().source_id() == sid
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual caller declaration")
            };
            let item = UnitItemId::new(run.source_unit(), run.root());
            assert!(
                !owned
                    .ownership()
                    .loan_action_observations()
                    .iter()
                    .flat_map(|o| o.regions())
                    .any(|r| r.protocol_version() == 3
                        && r.callable() == Some(item)
                        && r.coverage() == UnitLoanActionCoverage::Complete),
                "{label}: adjacent Complete3 not allowed"
            );
            let (lowered, receipts) = named_receipt::observe(|| {
                lower_scalar_unit_with_entry(
                    &sources,
                    &inputs,
                    &names,
                    &types,
                    &typed,
                    &owned,
                    run.id(),
                )
            });
            assert!(
                receipts.is_empty(),
                "{label}: adjacent named receipt not allowed"
            );
            let (program, entry) = lowered.unwrap_or_else(|error| {
                panic!("{label}/{rooted}: actual legal neighbor {error:?}")
            });
            assert_eq!(
                program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap()
                    .origin,
                Origin::Source(file.ast().items().get(run.root()).unwrap().span())
            );
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            println!(
                "TM07-N adjacent {label}, rooted={rooted}, actual SSA/LLVM, no Complete3 or receipt"
            );
        }
    }
}
