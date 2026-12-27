//! Strict physical acceptance, deliberately separate from the historical
//! refusal/cleanup observation. No migration claim until both real layouts pass.
use super::{SymbolKind, UnitSource, observe, original_source};
use crate::ssa::{
    model::{
        BlockId, ClosureCaptureOperand, ComparisonOperator, EntityId, Function, InstructionId,
        LoanKind, Operation, PlaceAccess, ScalarConstant, TerminatorKind, ValueId,
    },
    verify::verify_program,
};
use lang_frontend::{
    parser::Expression,
    type_checking::{
        BuiltinType, ExpressionCategory, ParameterMode, UnitCallTarget, UnitExpressionId,
    },
};
use std::collections::{BTreeMap, BTreeSet};

const FACTORY: &str = "make(Data(10))";
const INVOKE: &str = "make(Data(10))(4)";
const EARLY_INVOKE: &str = "make(Data(10))(if (flag) { return } else { 4 })";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Factory,
    Invoke,
    LoanEnd,
    Drop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScalarProof {
    Four,
    Fourteen,
    Result,
    ResultPredicate,
    OkString,
}

#[derive(Clone, Copy)]
struct AuthoredSites {
    factory: InstructionId,
    invoke: InstructionId,
    root: EntityId,
    four: InstructionId,
    fourteen: InstructionId,
    compare: InstructionId,
    print: InstructionId,
    ok_literal: Option<InstructionId>,
    selector: Option<ValueId>,
}

#[derive(Clone, Default)]
struct Path {
    visited: BTreeSet<BlockId>,
    aliases: BTreeSet<EntityId>,
    events: Vec<Event>,
    flag: Option<bool>,
    result_test: Option<bool>,
    prints: usize,
    scalar: BTreeMap<EntityId, ScalarProof>,
    argument_loans: BTreeSet<EntityId>,
}

struct Acceptance {
    retirements: BTreeSet<InstructionId>,
    four_roots: BTreeSet<InstructionId>,
    result_branch: BlockId,
}

fn path_oracle(function: &Function, sites: AuthoredSites) -> Result<Acceptance, &'static str> {
    let AuthoredSites {
        factory,
        invoke,
        root,
        four,
        fourteen,
        compare,
        print,
        ok_literal,
        selector,
    } = sites;
    // Audit every concrete output operation in this fixture's function,
    // including a second site that the path event counter would not see.
    // The current SSA model has exactly these four stdout/stderr primitives.
    let outputs = function
        .instructions
        .iter()
        .filter(|row| {
            matches!(
                row.operation,
                Operation::PrintLiteral { .. }
                    | Operation::PrintString { .. }
                    | Operation::StdoutWrite { .. }
                    | Operation::StderrWrite { .. }
            )
        })
        .map(|row| row.id)
        .collect::<Vec<_>>();
    if outputs.as_slice() != [print] {
        return Err("unexpected physical output site");
    }
    let mut work = vec![(function.entry_block().ok_or("entry")?, Path::default())];
    let mut branches = BTreeSet::new();
    let mut exits = 0;
    let mut retirements = BTreeSet::new();
    let mut four_roots = BTreeSet::new();
    let mut result_branches = BTreeSet::new();
    while let Some((id, mut path)) = work.pop() {
        // Both fixtures are acyclic. Certify every reachable exit, never only
        // the first one or an unbounded path with a recurrence suppressed.
        if !path.visited.insert(id) {
            return Err("unexpected cycle");
        }
        let block = function.block(id).ok_or("block")?;
        for &instruction in &block.instructions {
            let inst = function.instruction(instruction).ok_or("instruction")?;
            if instruction == factory {
                if !path.aliases.is_empty() || inst.results.as_slice() != [root] {
                    return Err("factory result");
                }
                path.aliases.insert(root);
                path.events.push(Event::Factory);
                continue;
            }
            if instruction == four || instruction == fourteen {
                let (integer, proof) = if instruction == four {
                    (4, ScalarProof::Four)
                } else {
                    (14, ScalarProof::Fourteen)
                };
                let [value @ EntityId::Value(_)] = inst.results.as_slice() else {
                    return Err("authored scalar constant result");
                };
                if inst.operation != Operation::Constant(ScalarConstant::Integer(integer)) {
                    return Err("wrong authored scalar constant");
                }
                path.scalar.insert(*value, proof);
            }
            if Some(instruction) == ok_literal {
                let Operation::StringLiteral { bytes, .. } = &inst.operation else {
                    return Err("actual output String literal");
                };
                let [value @ EntityId::Value(_)] = inst.results.as_slice() else {
                    return Err("actual output String owner");
                };
                if bytes.as_slice() != b"ok" {
                    return Err("wrong authored output String bytes");
                }
                path.scalar.insert(*value, ScalarProof::OkString);
            }
            if instruction == compare {
                let Operation::Compare {
                    operator: ComparisonOperator::Equal,
                    left,
                    right,
                } = inst.operation
                else {
                    return Err("result comparison operator");
                };
                if path.events != [Event::Factory, Event::Invoke, Event::LoanEnd, Event::Drop]
                    || path.scalar.get(&EntityId::Value(left)) != Some(&ScalarProof::Result)
                    || path.scalar.get(&EntityId::Value(right)) != Some(&ScalarProof::Fourteen)
                {
                    return Err("result comparison operands or cleanup order");
                }
                let [predicate @ EntityId::Value(_)] = inst.results.as_slice() else {
                    return Err("actual comparison result");
                };
                path.scalar.insert(*predicate, ScalarProof::ResultPredicate);
            }
            if instruction == print {
                if path.result_test != Some(true) || path.prints != 0 {
                    return Err("output not on actual successful comparison branch");
                }
                match &inst.operation {
                    Operation::PrintLiteral { bytes }
                        if ok_literal.is_none() && bytes.as_slice() == b"ok\n" => {}
                    Operation::PrintString { value }
                        if ok_literal.is_some()
                            && path.scalar.get(&EntityId::Loan(*value))
                                == Some(&ScalarProof::OkString) => {}
                    _ => return Err("wrong physical output operation or payload"),
                }
                path.prints += 1;
            }
            match &inst.operation {
                Operation::CallableInvoke {
                    callable,
                    arguments,
                } if instruction == invoke => {
                    if !path.aliases.contains(&EntityId::Value(*callable)) {
                        return Err("invoke owner");
                    }
                    let [argument @ EntityId::Loan(_)] = arguments.as_slice() else {
                        return Err("actual shared Int callable argument");
                    };
                    if path.scalar.get(argument) != Some(&ScalarProof::Four) {
                        return Err("wrong callable argument producer");
                    }
                    let [result @ EntityId::Value(_)] = inst.results.as_slice() else {
                        return Err("actual Int invocation result");
                    };
                    path.argument_loans.insert(*argument);
                    path.scalar.insert(*result, ScalarProof::Result);
                    path.events.push(Event::Invoke);
                }
                Operation::BorrowEnd { loan }
                    if path.argument_loans.contains(&EntityId::Loan(*loan)) =>
                {
                    path.events.push(Event::LoanEnd);
                }
                Operation::Drop { owner } if path.aliases.contains(&EntityId::Value(*owner)) => {
                    path.events.push(Event::Drop);
                    retirements.insert(instruction);
                }
                _ if inst
                    .operation
                    .entities()
                    .iter()
                    .any(|entity| path.aliases.contains(entity)) =>
                {
                    return Err("unaccounted closure use");
                }
                _ => {}
            }
            // Preserve exact proof through the ordinary scalar storage/
            // shared loan/read/copy chain. No inference by type or literal
            // value alone; only these authored producers seed the map.
            let input = match inst.operation {
                Operation::RootPlace { owner } => Some(EntityId::Value(owner)),
                Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                } => Some(EntityId::Place(place)),
                Operation::SharedReborrow { source } => Some(EntityId::Loan(source)),
                Operation::Read {
                    source: PlaceAccess::Place(place),
                } => Some(EntityId::Place(place)),
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                } => Some(EntityId::Loan(loan)),
                Operation::Copy { source } => Some(EntityId::Value(source)),
                _ => None,
            };
            if let Some(proof) = input.and_then(|entity| path.scalar.get(&entity).copied()) {
                let [output] = inst.results.as_slice() else {
                    return Err("scalar transport output");
                };
                if proof == ScalarProof::Four
                    && matches!(inst.operation, Operation::RootPlace { .. })
                {
                    four_roots.insert(instruction);
                }
                // A String payload is authenticated only through its actual
                // owner/place/shared-loan transport, never through a value
                // copy or read of a differently represented String.
                if proof != ScalarProof::OkString
                    || matches!(
                        inst.operation,
                        Operation::RootPlace { .. }
                            | Operation::BorrowBegin {
                                kind: LoanKind::Shared,
                                ..
                            }
                            | Operation::SharedReborrow { .. }
                    )
                {
                    path.scalar.insert(*output, proof);
                }
            }
            if let Operation::BorrowEnd { loan } = inst.operation
                && path.scalar.get(&EntityId::Loan(loan)) == Some(&ScalarProof::OkString)
            {
                path.scalar.remove(&EntityId::Loan(loan));
            }
        }
        let term = &block.terminator.as_ref().ok_or("terminator")?.kind;
        let mut push =
            |edge: &crate::ssa::model::Edge, flag: Option<bool>, result: Option<bool>| {
                let target = function.block(edge.target).ok_or("target")?;
                if edge.arguments.len() != target.parameters.len() {
                    return Err("edge arity");
                }
                let mut state = path.clone();
                if let Some(flag) = flag {
                    if state.flag.replace(flag).is_some() {
                        return Err("duplicate selector");
                    }
                }
                if let Some(result) = result {
                    if state.result_test.replace(result).is_some() {
                        return Err("duplicate result comparison branch");
                    }
                }
                let mut transferred = 0;
                for (&argument, &formal) in edge.arguments.iter().zip(&target.parameters) {
                    if path.aliases.contains(&argument) {
                        transferred += 1;
                        state.aliases.insert(formal);
                    }
                    if let Some(proof) = path.scalar.get(&argument) {
                        state.scalar.insert(formal, *proof);
                    }
                    if path.argument_loans.contains(&argument) {
                        state.argument_loans.insert(formal);
                    }
                }
                if transferred > 1 {
                    return Err("duplicated owner on edge");
                }
                work.push((target.id, state));
                Ok(())
            };
        match term {
            TerminatorKind::Branch(edge) => push(edge, None, None)?,
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if selector == Some(*condition) {
                    if path.events != [Event::Factory] || path.result_test.is_some() {
                        return Err("argument guard position");
                    }
                    push(when_true, Some(true), None)?;
                    push(when_false, Some(false), None)?;
                } else if path.scalar.get(&EntityId::Value(*condition))
                    == Some(&ScalarProof::ResultPredicate)
                {
                    if path.events != [Event::Factory, Event::Invoke, Event::LoanEnd, Event::Drop]
                        || path.flag == Some(true)
                        || (selector.is_some() && path.flag != Some(false))
                    {
                        return Err("result predicate position");
                    }
                    result_branches.insert(id);
                    push(when_true, None, Some(true))?;
                    push(when_false, None, Some(false))?;
                } else {
                    return Err("unrecognized physical selector");
                }
            }
            TerminatorKind::Return { values } => {
                if !values.is_empty() {
                    return Err("caller must return Unit");
                }
                match (selector, path.flag, path.result_test) {
                    (None, None, Some(result)) | (Some(_), Some(false), Some(result))
                        if path.events
                            == [Event::Factory, Event::Invoke, Event::LoanEnd, Event::Drop]
                            && path.prints == usize::from(result) => {}
                    (Some(_), Some(true), None)
                        if path.events == [Event::Factory, Event::Drop] && path.prints == 0 => {}
                    _ => return Err("wrong cleanup on an actual return path"),
                }
                branches.insert((path.flag, path.result_test));
                exits += 1;
            }
            _ => return Err("unexpected exit"),
        }
    }
    let expected = if selector.is_some() {
        BTreeSet::from([
            (Some(true), None),
            (Some(false), Some(true)),
            (Some(false), Some(false)),
        ])
    } else {
        BTreeSet::from([(None, Some(true)), (None, Some(false))])
    };
    if branches != expected || exits != expected.len() {
        return Err("missing or additional actual exit");
    }
    let [result_branch] = result_branches.into_iter().collect::<Vec<_>>()[..] else {
        return Err("unique actual result comparison branch");
    };
    if retirements.is_empty() || four_roots.is_empty() {
        return Err("missing actual owner or argument storage");
    }
    Ok(Acceptance {
        retirements,
        four_roots,
        result_branch,
    })
}

fn actual_physical(source: &str, early: bool, rooted: bool) {
    let unit = if rooted {
        UnitSource::analyze_rooted("p/main.ko", source)
    } else {
        UnitSource::analyze("p/main.ko", source)
    }
    .expect("authored fixture");
    unit.assert_frontend_clean();
    let main = unit.declaration("main", SymbolKind::Function);
    let caller = if early {
        unit.declaration("run", SymbolKind::Function)
    } else {
        main
    };
    let make = unit.declaration("make", SymbolKind::Function);
    let caller_span = unit.declaration_span(caller);
    let make_span = unit.declaration_span(make);
    let source_unit = unit.names().names().index().declarations()[caller.index()].source_unit();
    let ast = unit.parsed().ast().expressions();
    let [outer] = ast
        .iter()
        .filter_map(|(id, node)| {
            let span = node.span();
            (span.source_id() == caller_span.source_id()
                && span.start() >= caller_span.start()
                && span.end() <= caller_span.end()
                && unit.sources().slice(span) == Ok(if early { EARLY_INVOKE } else { INVOKE }))
            .then_some(id)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored outer call");
    };
    let Expression::Call {
        callee, arguments, ..
    } = ast.get(outer).unwrap().payload()
    else {
        panic!("actual outer call syntax");
    };
    assert_eq!(
        unit.sources().slice(ast.get(*callee).unwrap().span()),
        Ok(FACTORY)
    );
    let [argument] = arguments.as_slice() else {
        panic!("one authored scalar argument");
    };
    let argument = UnitExpressionId::new(source_unit, argument.value);
    let typed = unit.types();
    let outer = typed
        .call(UnitExpressionId::new(source_unit, outer))
        .unwrap();
    let int = typed.types().builtin(BuiltinType::Int).unwrap();
    let [mapping] = outer.arguments() else {
        panic!("one actual typed ABI mapping");
    };
    assert_eq!(outer.target(), UnitCallTarget::FunctionValue);
    assert!(outer.receiver().is_none());
    assert_eq!(outer.return_type(), int);
    assert_eq!(mapping.parameter_index(), 0);
    assert_eq!(mapping.argument_index(), 0);
    assert_eq!(mapping.mode(), ParameterMode::Borrow);
    assert_eq!(mapping.category(), ExpressionCategory::Temporary);
    assert_eq!(mapping.parameter_type(), int);
    assert_eq!(typed.expression_type(argument), Some(int));
    let ((program, entry), completed) = {
        let (lowered, completed) = observe(|| unit.lower_entry(main));
        (
            lowered.expect("strict physical acceptance requires actual lowering"),
            completed,
        )
    };
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let module = program.module(entry.module()).unwrap();
    let [function] = module
        .functions
        .iter()
        .filter(|f| f.origin.span() == caller_span)
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual authored caller");
    };
    let [maker] = module
        .functions
        .iter()
        .filter(|f| f.origin.span() == make_span)
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual authored factory");
    };
    for worker in [function, maker] {
        let routes = completed
            .iter()
            .filter_map(|(route, rows)| {
                let span = worker.origin.span();
                rows.contains(&(worker.name.clone(), span.start(), span.end()))
                    .then_some(*route)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            routes,
            ["refine"],
            "actual authored ordinary route: {}",
            worker.name
        );
    }

    // The concrete closure formed by make is the return value; its owned
    // capture is the exact single incoming resource, not another holder.
    let [body] = maker.blocks.as_slice() else {
        panic!("expected the pure factory's unique reachable entry body");
    };
    assert_eq!(maker.entry_block(), Some(body.id));
    let [EntityId::Value(capture)] = body.parameters.as_slice() else {
        panic!("actual owned factory formal");
    };
    let [form] = maker
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::ClosureConstruct { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual factory environment");
    };
    let Operation::ClosureConstruct { ref captures, .. } = form.operation else {
        unreachable!()
    };
    assert_eq!(
        captures.as_slice(),
        &[ClosureCaptureOperand::Owned(*capture)]
    );
    let [EntityId::Value(returned)] = form.results.as_slice() else {
        panic!("concrete closure result");
    };
    assert_eq!(form.block, body.id);
    assert_eq!(
        body.instructions
            .iter()
            .filter(|&&id| id == form.id)
            .count(),
        1
    );
    assert!(matches!(&body.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return { values } if values.as_slice() == [*returned]));
    assert!(
        !maker.instructions.iter().any(|inst| {
            matches!(inst.operation, Operation::Drop { owner } if owner == *capture)
        })
    );

    let at = |inst: &crate::ssa::model::Instruction, authored: &str| {
        inst.origin.span().source_id() == caller_span.source_id()
            && unit.sources().slice(inst.origin.span()) == Ok(authored)
    };
    let [factory] = function
        .instructions
        .iter()
        .filter(|inst| at(inst, FACTORY) && matches!(inst.operation, Operation::DirectCall { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique source-qualified factory call");
    };
    let Operation::DirectCall {
        callee,
        receiver: None,
        ref arguments,
    } = factory.operation
    else {
        panic!("ordinary direct factory call");
    };
    assert_eq!(callee, maker.id);
    let [EntityId::Value(argument)] = arguments.as_slice() else {
        panic!("one actual owner delivered to factory");
    };
    let [allocated] = function
        .instructions
        .iter()
        .filter(|inst| {
            at(inst, "Data(10)") && matches!(inst.operation, Operation::HeapAllocate { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual source-owned allocation");
    };
    assert_eq!(allocated.results, [EntityId::Value(*argument)]);
    let [root @ EntityId::Value(_)] = factory.results.as_slice() else {
        panic!("actual returned closure owner");
    };
    assert_ne!(*root, EntityId::Value(*argument));
    assert!(
        !function.instructions.iter().any(|inst| {
            matches!(inst.operation, Operation::Drop { owner } if owner == *argument)
        })
    );
    let [invoke] = function
        .instructions
        .iter()
        .filter(|inst| {
            at(inst, if early { EARLY_INVOKE } else { INVOKE })
                && matches!(inst.operation, Operation::CallableInvoke { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique physical authored invocation");
    };
    let selector = early.then(|| {
        let [EntityId::Loan(flag)] = function.blocks[0].parameters.as_slice() else {
            panic!("actual Borrow Boolean formal");
        };
        let [read] = function.instructions.iter().filter(|inst| {
            at(inst, "flag")
                && matches!(inst.operation, Operation::Read { source: PlaceAccess::Loan(loan) } if loan == *flag)
        }).collect::<Vec<_>>()[..] else {
            panic!("source-qualified selector read");
        };
        let [EntityId::Value(value)] = read.results.as_slice() else {
            panic!("actual selector value");
        };
        *value
    });
    let unique = |authored: &str, operation: fn(&Operation) -> bool| {
        let [row] = function
            .instructions
            .iter()
            .filter(|inst| at(inst, authored) && operation(&inst.operation))
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique actual source-qualified physical producer {authored}");
        };
        row.id
    };
    let four = unique("4", |op| {
        matches!(op, Operation::Constant(ScalarConstant::Integer(4)))
    });
    let fourteen = unique("14", |op| {
        matches!(op, Operation::Constant(ScalarConstant::Integer(14)))
    });
    let compare = unique("result == 14", |op| {
        matches!(
            op,
            Operation::Compare {
                operator: ComparisonOperator::Equal,
                ..
            }
        )
    });
    let print = unique("println(\"ok\")", |op| {
        matches!(
            op,
            Operation::PrintString { .. } | Operation::PrintLiteral { .. }
        )
    });
    let ok_literal = match &function.instruction(print).unwrap().operation {
        Operation::PrintLiteral { bytes } => {
            assert_eq!(bytes.as_slice(), b"ok\n");
            None
        }
        Operation::PrintString { .. } => Some(unique(
            "\"ok\"",
            |op| matches!(op, Operation::StringLiteral { bytes, .. } if bytes.as_slice() == b"ok"),
        )),
        _ => unreachable!(),
    };
    let sites = AuthoredSites {
        factory: factory.id,
        invoke: invoke.id,
        root: *root,
        four,
        fourteen,
        compare,
        print,
        ok_literal,
        selector,
    };
    let acceptance = path_oracle(function, sites)
        .expect("one exact owner retirement on every actual ordinary exit");

    // Negative controls are mutations of the actual emitted function and
    // exercise this oracle, not claims that generic SSA verification rejects
    // behavior-preserving-looking swaps.
    for retirement in acceptance.retirements {
        let drop = function.instruction(retirement).unwrap();
        for lost in [true, false] {
            let mut changed = function.clone();
            let block = &mut changed.blocks[drop.block.index()];
            let at = block
                .instructions
                .iter()
                .position(|&id| id == drop.id)
                .unwrap();
            if lost {
                block.instructions.remove(at);
            } else {
                block.instructions.insert(at, drop.id);
            }
            assert!(path_oracle(&changed, sites).is_err());
        }
        let mut changed = function.clone();
        changed.instructions[drop.id.index()].operation = Operation::Drop { owner: *argument };
        assert!(path_oracle(&changed, sites).is_err());
    }
    // Change only the payload of the actual output operation/producer;
    // keep its identity, ABI and source provenance, so the oracle must
    // detect the incorrect bytes independently of generic SSA validation.
    let mut wrong_output = function.clone();
    match ok_literal {
        Some(literal) => {
            let Operation::StringLiteral { bytes, .. } =
                &mut wrong_output.instructions[literal.index()].operation
            else {
                unreachable!()
            };
            *bytes = b"no".to_vec();
        }
        None => {
            let Operation::PrintLiteral { bytes } =
                &mut wrong_output.instructions[print.index()].operation
            else {
                unreachable!()
            };
            *bytes = b"no\n".to_vec();
        }
    }
    assert!(matches!(
        path_oracle(&wrong_output, sites),
        Err("wrong authored output String bytes" | "wrong physical output operation or payload")
    ));

    // Introduce a second, distinct output operation. This deliberately
    // mutates the oracle input (not a claim the changed SSA is valid).
    // The all-output-site check must reject it before following a path.
    let mut extra_output = function.clone();
    extra_output.instructions[sites.four.index()].operation = Operation::PrintLiteral {
        bytes: b"extra\n".to_vec(),
    };
    assert!(matches!(
        path_oracle(&extra_output, sites),
        Err("unexpected physical output site")
    ));
    // Same ABI, same physical producer identity, but the invocation now
    // sees another scalar: the authored argument proof must reject it.
    let mut wrong_argument = function.clone();
    wrong_argument.instructions[sites.four.index()].operation =
        Operation::Constant(ScalarConstant::Integer(5));
    assert!(path_oracle(&wrong_argument, sites).is_err());
    // A second independent wrong-argument mutation changes the real
    // source storage without redirecting the physical callable loan. The
    // earlier authored constructor's Int 10 is a distinct same-type value.
    // Follow the actual visited Four->RootPlace chain, never assume the
    // CallableInvoke argument is the direct result of Constant.
    let ten = unique("10", |op| {
        matches!(op, Operation::Constant(ScalarConstant::Integer(10)))
    });
    let [EntityId::Value(other)] = function.instruction(ten).unwrap().results.as_slice() else {
        panic!("actual other Int");
    };
    let [four_value] = function.instruction(sites.four).unwrap().results.as_slice() else {
        panic!("actual authored Int");
    };
    assert_eq!(
        function.entity(*four_value).unwrap().ty,
        function.entity(EntityId::Value(*other)).unwrap().ty
    );
    let mut wrong_root = function.clone();
    for root in acceptance.four_roots {
        let inst = &mut wrong_root.instructions[root.index()];
        assert!(matches!(inst.operation, Operation::RootPlace { .. }));
        inst.operation = Operation::RootPlace { owner: *other };
    }
    assert!(path_oracle(&wrong_root, sites).is_err());
    // Wrong actual result source, with the same Int type on both operands.
    let mut wrong_result = function.clone();
    let Operation::Compare { left, right, .. } =
        &mut wrong_result.instructions[sites.compare.index()].operation
    else {
        unreachable!()
    };
    *left = *right;
    assert!(path_oracle(&wrong_result, sites).is_err());
    // Swap the physically authenticated post-invocation result branch.
    let mut wrong_polarity = function.clone();
    // Use the actual reached branch identity from the path oracle,
    // including cases where the comparison value traveled as a block column.
    let term = wrong_polarity.blocks[acceptance.result_branch.index()]
        .terminator
        .as_mut()
        .unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut term.kind
    else {
        unreachable!()
    };
    std::mem::swap(when_true, when_false);
    assert!(path_oracle(&wrong_polarity, sites).is_err());
    if let Some(selector) = selector {
        let mut changed = function.clone();
        {
            let mut terms = changed.blocks.iter_mut().filter_map(|block| {
                let term = block.terminator.as_mut()?;
                matches!(term.kind, TerminatorKind::Conditional { condition, .. } if condition == selector)
                    .then_some(term)
            });
            let term = terms.next().expect("actual selector branch");
            assert!(terms.next().is_none(), "unique actual selector branch");
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &mut term.kind
            else {
                unreachable!()
            };
            std::mem::swap(when_true, when_false);
        }
        assert!(path_oracle(&changed, sites).is_err());
    }
}

#[test]
fn original_and_argument_return_retire_exact_factory_owner_once() {
    let original = original_source();
    let early = original
        .split_once("fun main(): Unit")
        .unwrap()
        .0
        .to_string()
        + "fun run(flag: Boolean): Unit { val result = make(Data(10))(if (flag) { return } else { 4 }); if (result == 14) { println(\"ok\") } }\nfun main(): Unit { run(true); run(false) }";
    for rooted in [false, true] {
        actual_physical(&original, false, rooted);
        actual_physical(&early, true, rooted);
    }
}
