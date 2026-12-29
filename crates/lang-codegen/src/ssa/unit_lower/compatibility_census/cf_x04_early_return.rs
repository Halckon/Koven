//! Exact CF-X04 early Return; authenticate actual FE Move delivery and the
//! actual default (ordinary or sealed prepared) SSA instead of constructing it.
use super::{SymbolKind, observe};
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::result,
    model::{
        BlockId, EntityId, EntityType, Function, InstructionId, Operation, Origin, PlaceAccess,
        SsaTypeKind, TerminatorKind,
    },
    refine_subset_tests::from_same_producer,
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        UnitDropTarget, UnitValueDeliveryKind, owned_compilation_unit_view,
        prepared_resource_refine_view,
    },
    parser::Expression,
    source::{SourceMap, Span},
    type_checking::{
        UnitCallTarget, UnitExpressionId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};
use std::collections::BTreeSet;

const MAIN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/src/frozen_project_routes/cf_x04/Main.ko.in"
));
const FIRST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/src/frozen_project_routes/cf_x04/SinkFirst.ko.in"
));
const SECOND: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/src/frozen_project_routes/cf_x04/SinkSecond.ko.in"
));

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Sink(usize),
    Drop(usize),
    Join,
}

fn one<T>(mut rows: impl Iterator<Item = T>) -> Option<T> {
    let first = rows.next()?;
    rows.next().is_none().then_some(first)
}
fn formed(
    f: &Function,
    span: Span,
    literal: Span,
    bytes: &[u8],
) -> Option<(EntityId, [InstructionId; 3])> {
    let allocation = one(f.instructions.iter().filter(|row| {
        row.origin == Origin::Source(span)
            && matches!(row.operation, Operation::HeapAllocate { .. })
    }))?;
    let Operation::HeapAllocate { payload, .. } = allocation.operation else {
        return None;
    };
    let payload = result(f, EntityId::Value(payload))?;
    let Operation::AggregateConstruct { ref fields, .. } = payload.operation else {
        return None;
    };
    if payload.origin != Origin::Source(span) {
        return None;
    }
    let [field] = fields.as_slice() else {
        return None;
    };
    let row = result(f, EntityId::Value(*field))?;
    if row.origin != Origin::Source(literal)
        || !matches!(&row.operation,Operation::StringLiteral{bytes:actual,..} if actual==bytes)
    {
        return None;
    }
    let [owner @ EntityId::Value(_)] = allocation.results.as_slice() else {
        return None;
    };
    Some((*owner, [row.id, payload.id, allocation.id]))
}

struct OutputTape {
    ids: Vec<InstructionId>,
    print: InstructionId,
}

// Determine the exact one authored output tape from actual SSA producers.
// Outside these IDs only the exact selected sink and named owner drops may
// execute. The generic verifier is insufficient to distinguish extra effects.
fn output_tape(f: &Function, output: Span, literal_span: Span) -> Option<OutputTape> {
    let print = one(f.instructions.iter().filter(|row| {
        matches!(
            row.operation,
            Operation::PrintLiteral { .. } | Operation::PrintString { .. }
        )
    }))?;
    if print.origin != Origin::Source(output) || !print.results.is_empty() {
        return None;
    }
    let ids = match &print.operation {
        Operation::PrintLiteral { bytes } if bytes == b"join\n" => vec![print.id],
        Operation::PrintString { value } => {
            let begin = result(f, EntityId::Loan(*value))?;
            let Operation::BorrowBegin {
                place,
                kind: crate::ssa::model::LoanKind::Shared,
            } = begin.operation
            else {
                return None;
            };
            let place = result(f, EntityId::Place(place))?;
            let Operation::RootPlace { owner } = place.operation else {
                return None;
            };
            let literal = result(f, EntityId::Value(owner))?;
            if literal.origin != Origin::Source(literal_span)
                || !matches!(&literal.operation,Operation::StringLiteral{bytes,..} if bytes==b"join")
            {
                return None;
            }
            let end = one(f
                .instructions
                .iter()
                .filter(|row| row.operation == Operation::BorrowEnd { loan: *value }))?;
            let drop = one(f.instructions.iter().filter(|row| {
                matches!(row.operation,Operation::Drop{owner:dropped}
                if from_same_producer(f,EntityId::Value(dropped),EntityId::Value(owner)))
            }))?;
            if !end.results.is_empty() || !drop.results.is_empty() {
                return None;
            }
            vec![literal.id, place.id, begin.id, print.id, end.id, drop.id]
        }
        _ => return None,
    };
    (ids.iter().copied().collect::<BTreeSet<_>>().len() == ids.len()).then_some(OutputTape {
        ids,
        print: print.id,
    })
}

fn walk(
    f: &Function,
    mut block: BlockId,
    roots: [EntityId; 3],
    sinks: [crate::ssa::model::FunctionId; 2],
    calls: [Span; 2],
    output: &OutputTape,
) -> Option<(BTreeSet<BlockId>, Vec<Event>, Span, usize)> {
    let mut visited = BTreeSet::new();
    let mut events = Vec::new();
    let mut output_progress = 0;
    loop {
        if !visited.insert(block) {
            return None;
        }
        let b = f.block(block)?;
        for id in &b.instructions {
            let row = f.instruction(*id)?;
            if output.ids.contains(id) {
                if output.ids.get(output_progress) != Some(id) {
                    return None;
                }
                output_progress += 1;
                if *id == output.print {
                    events.push(Event::Join);
                }
                continue;
            }
            if output_progress > 0 && output_progress < output.ids.len() {
                return None;
            }
            match &row.operation {
                Operation::DirectCall {
                    callee,
                    arguments,
                    receiver: None,
                } => {
                    let i = sinks.iter().position(|x| x == callee)?;
                    let [owner] = arguments.as_slice() else {
                        return None;
                    };
                    if !row.results.is_empty()
                        || row.origin != Origin::Source(calls[i])
                        || !from_same_producer(f, *owner, roots[2 * i])
                    {
                        return None;
                    }
                    events.push(Event::Sink(i));
                }
                Operation::Drop { owner } => {
                    let i = roots
                        .iter()
                        .position(|root| from_same_producer(f, EntityId::Value(*owner), *root))?;
                    if !row.results.is_empty() {
                        return None;
                    }
                    events.push(Event::Drop(i));
                }
                // Refuse every unaccounted operation, including writes,
                // indirect calls, other allocations/drops, and extra loans.
                _ => return None,
            }
        }
        let term = b.terminator.as_ref()?;
        match &term.kind {
            TerminatorKind::Branch(edge) => block = edge.target,
            TerminatorKind::Return { values } if values.is_empty() => {
                let Origin::Source(at) = term.origin else {
                    return None;
                };
                return Some((visited, events, at, output_progress));
            }
            _ => return None,
        }
    }
}

struct PathWitness {
    formation_ops: [InstructionId; 9],
    formation_spans: [Span; 3],
    formation_literals: [Span; 3],
    join_literal: Span,
    roots: [EntityId; 3],
    sinks: [crate::ssa::model::FunctionId; 2],
    calls: [Span; 2],
    condition: Span,
    control: Span,
    output: Span,
    returns: [Span; 2],
}

fn paths(f: &Function, witness: &PathWitness) -> Option<()> {
    let PathWitness {
        formation_ops,
        formation_spans,
        formation_literals,
        join_literal,
        roots,
        sinks,
        calls,
        condition,
        control,
        output,
        returns,
    } = *witness;
    for (i, bytes) in [
        b"first".as_slice(),
        b"sentinel".as_slice(),
        b"second".as_slice(),
    ]
    .into_iter()
    .enumerate()
    {
        let (actual, ids) = formed(f, formation_spans[i], formation_literals[i], bytes)?;
        if actual != roots[i] || ids != formation_ops[3 * i..3 * i + 3] {
            return None;
        }
    }
    let entry = f.block(f.entry_block()?)?;
    let [formal] = entry.parameters.as_slice() else {
        return None;
    };
    let read = one(f.instructions.iter().filter(|row| {
        row.origin == Origin::Source(condition) && matches!(row.operation, Operation::Read { .. })
    }))?;
    let Operation::Read {
        source: PlaceAccess::Loan(loan),
    } = read.operation
    else {
        return None;
    };
    if !from_same_producer(f, EntityId::Loan(loan), *formal) {
        return None;
    }
    let [EntityId::Value(pred)] = read.results.as_slice() else {
        return None;
    };
    let branch = f.block(read.block)?.terminator.as_ref()?;
    let TerminatorKind::Conditional {
        condition: actual,
        when_true,
        when_false,
    } = &branch.kind
    else {
        return None;
    };
    if actual != pred
        || branch.origin != Origin::Source(control)
        || when_true.target == when_false.target
    {
        return None;
    }
    // The actual entry may reach the selector through pure branch edges.
    // Require the resulting prefix tape to be exactly the three authenticated
    // formation chains followed by the one authored selector read.
    let mut prefix = BTreeSet::new();
    let mut current = entry.id;
    let mut prefix_ops = Vec::new();
    loop {
        if !prefix.insert(current) {
            return None;
        }
        let b = f.block(current)?;
        prefix_ops.extend_from_slice(&b.instructions);
        if current == read.block {
            break;
        }
        let TerminatorKind::Branch(edge) = &b.terminator.as_ref()?.kind else {
            return None;
        };
        current = edge.target;
    }
    let expected: Vec<_> = formation_ops.into_iter().chain([read.id]).collect();
    if prefix_ops != expected {
        return None;
    }
    let tape = output_tape(f, output, join_literal)?;
    let (yes, y_events, y_ret, y_output) = walk(f, when_true.target, roots, sinks, calls, &tape)?;
    let (no, n_events, n_ret, n_output) = walk(f, when_false.target, roots, sinks, calls, &tape)?;
    println!("CF-X04 true={y_events:?} return={y_ret:?}; false={n_events:?} return={n_ret:?}");
    (yes.is_disjoint(&no)
        && yes.is_disjoint(&prefix)
        && no.is_disjoint(&prefix)
        && y_output == 0
        && n_output == tape.ids.len()
        && y_ret == returns[0]
        && n_ret == returns[1]
        && y_events == [Event::Sink(0), Event::Drop(2), Event::Drop(1)]
        && n_events == [Event::Sink(1), Event::Join, Event::Drop(1), Event::Drop(0)])
    .then_some(())
}

#[test]
#[ignore = "CF-X04 actual source-qualified FE/SSA early-return proof in both source layouts"]
fn cf_x04_early_return_actual_move_and_physical_cleanup() {
    for reverse in [false, true] {
        let mut files = [
            ("Main.ko", MAIN),
            ("SinkFirst.ko", FIRST),
            ("SinkSecond.ko", SECOND),
        ];
        if reverse {
            files.reverse()
        }
        let mut sources = SourceMap::new();
        let mut descriptors = Vec::new();
        for (path, text) in files {
            let sid = sources.add_source(format!("src/{path}"), text).unwrap();
            descriptors.push(UnitSourceDescriptor::new("src", path, sid));
        }
        let (env, types) = standard_environments();
        let snapshot = analyze_unit_names(sources, descriptors, env).unwrap();
        assert!(snapshot.names().diagnostics().is_empty());
        let names = snapshot.validated_names().unwrap();
        let sources = snapshot.sources();
        let inputs = snapshot.inputs();
        let decl = |path, text, name| {
            let input = one(inputs.iter().filter(|row| {
                row.root_identity() == Some("src")
                    && row.logical_path() == Some(path)
                    && sources.source_text(row.source_id()) == Ok(text)
            }))
            .unwrap();
            one(names.names().index().declarations().iter().filter(|row| {
                row.kind() == SymbolKind::Function
                    && row.name_span().source_id() == input.source_id()
                    && sources.slice(row.name_span()) == Ok(name)
            }))
            .unwrap()
        };
        let work = decl("Main.ko", MAIN, "work");
        let main = decl("Main.ko", MAIN, "main");
        let sinks = [
            decl("SinkFirst.ko", FIRST, "sinkFirst"),
            decl("SinkSecond.ko", SECOND, "sinkSecond"),
        ];
        let work_file = one(inputs
            .iter()
            .filter(|row| row.source_id() == work.name_span().source_id()))
        .unwrap()
        .parsed();
        let ast = work_file.ast();
        let worker = ast.items().get(work.root()).unwrap().span();
        let exact = |text| {
            let (id, node) = one(ast.expressions().iter().filter(|(_, node)| {
                let s = node.span();
                s.start() >= worker.start()
                    && s.end() <= worker.end()
                    && sources.slice(s) == Ok(text)
            }))
            .unwrap();
            (UnitExpressionId::new(work.source_unit(), id), node.span())
        };
        let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
        assert!(raw.diagnostics().is_empty());
        complete_compilation_unit_types(sources, &inputs, names, &types, &raw).unwrap();
        let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &types, raw)
            .unwrap()
            .into_result()
            .expect("actual basic ownership product");
        assert!(owned.diagnostics().is_empty());
        let t = typed.types();
        let calls = ["sinkFirst(first)", "sinkSecond(second)"].map(exact);
        for ((call, _), target) in calls.into_iter().zip(sinks) {
            let descriptor = t.call(call).unwrap();
            assert_eq!(
                descriptor.target(),
                UnitCallTarget::Declaration(target.id())
            );
            let node = ast.expressions().get(call.expression()).unwrap();
            let Expression::Call { arguments, .. } = node.payload() else {
                panic!("actual sink")
            };
            let [arg] = arguments.as_slice() else {
                panic!("sole actual argument")
            };
            let operand = ast.expressions().get(arg.value).unwrap();
            let [reference] = names
                .names()
                .references_at(work.source_unit(), operand.span())
            else {
                panic!("one actual source reference")
            };
            let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
                panic!("actual local root")
            };
            let arg = UnitExpressionId::new(work.source_unit(), arg.value);
            let delivery = one(owned
                .value_deliveries()
                .iter()
                .filter(|row| row.call() == call && row.argument() == arg))
            .unwrap();
            assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
            assert!(
                delivery
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == *symbol)
            );
            assert_eq!(owned.call_may_dispatch(call), Some(true));
        }
        for row in owned.drops().iter().filter(|row| {
            matches!(row.target(), UnitDropTarget::Named(_))
                && row.value_origin().source_id() == worker.source_id()
                && row.value_origin().start() >= worker.start()
                && row.value_origin().end() <= worker.end()
        }) {
            println!("CF-X04 actual FE named drop {row:?}");
        }
        let (lowered, routes) = observe(|| match owned.validate() {
            Ok(owned) => {
                let view =
                    owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned)
                        .unwrap();
                crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, main.id())
            }
            Err(owned) => {
                let view =
                    prepared_resource_refine_view(sources, &inputs, names, &types, &typed, &owned)
                        .unwrap()
                        .expect("actual eligible prepared resource boundary");
                crate::ssa::unit_lower::lower_prepared_resource_unit(&view, main.id(), false, None)
                    .map(|(program, entry, formatter)| {
                        assert!(formatter.is_none());
                        (program, entry)
                    })
            }
        });
        let (mut program, entry) = lowered.expect("actual normal Unit lowering");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let f = one(module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(worker)))
        .unwrap();
        let actor = |row: &lang_frontend::name_resolution::UnitDeclaration| {
            let file = one(inputs
                .iter()
                .filter(|i| i.source_id() == row.name_span().source_id()))
            .unwrap()
            .parsed();
            let span = file.ast().items().get(row.root()).unwrap().span();
            one(module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span)))
            .unwrap()
            .id()
        };
        let sink_ids = sinks.map(actor);
        assert_eq!(
            f.instructions
                .iter()
                .filter(|row| matches!(row.operation, Operation::HeapAllocate { .. }))
                .count(),
            3
        );
        let formations = [
            ("Guard(\"first\")", "\"first\"", b"first".as_slice()),
            (
                "Guard(\"sentinel\")",
                "\"sentinel\"",
                b"sentinel".as_slice(),
            ),
            ("Guard(\"second\")", "\"second\"", b"second".as_slice()),
        ]
        .map(|(ctor, label, bytes)| {
            formed(f, exact(ctor).1, exact(label).1, bytes).expect("actual named owner formation")
        });
        let roots = formations.map(|(root, _)| root);
        let formation_ops: [InstructionId; 9] = formations
            .into_iter()
            .flat_map(|(_, ops)| ops)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert_eq!(roots.into_iter().collect::<BTreeSet<_>>().len(), 3);
        let returns = ast
            .expressions()
            .iter()
            .filter_map(|(_, n)| {
                let s = n.span();
                (s.start() >= worker.start()
                    && s.end() <= worker.end()
                    && matches!(n.payload(), Expression::Return { value: None, .. }))
                .then_some(s)
            })
            .collect::<Vec<_>>();
        let [early, terminal] = returns.as_slice() else {
            panic!("two actual source returns")
        };
        let returns = if early.start() < terminal.start() {
            [*early, *terminal]
        } else {
            [*terminal, *early]
        };
        let cond = exact("takeFirst").1;
        let control =
            exact("if (takeFirst) { sinkFirst(first); return } else { sinkSecond(second) }").1;
        let output = exact("println(\"join\")").1;
        let call_spans = calls.map(|(_, s)| s);
        let witness = PathWitness {
            formation_ops,
            formation_spans: [
                "Guard(\"first\")",
                "Guard(\"sentinel\")",
                "Guard(\"second\")",
            ]
            .map(|text| exact(text).1),
            formation_literals: ["\"first\"", "\"sentinel\"", "\"second\""]
                .map(|text| exact(text).1),
            join_literal: exact("\"join\"").1,
            roots,
            sinks: sink_ids,
            calls: call_spans,
            condition: cond,
            control,
            output,
            returns,
        };
        paths(f, &witness)
            .expect("actual branch polarity and exact per-path consumption and cleanup");
        let mut wrong = f.clone();
        let conditional = one(wrong.blocks.iter_mut().filter_map(|b| {
            let term = b.terminator.as_mut()?;
            (term.origin == Origin::Source(control)).then_some(term)
        }))
        .unwrap();
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &mut conditional.kind
        else {
            panic!("actual conditional")
        };
        std::mem::swap(when_true, when_false);
        assert!(paths(&wrong, &witness).is_none());

        // Use the actual live join loan if this lowering emitted PrintString
        // and the immutable existing type table already has Koven Int.
        // Insert the extra write immediately after PrintString, before the
        // real BorrowEnd. Otherwise use an extra verifier-valid literal
        // output without creating new types or mutating any module metadata.
        let baseline = f.clone();
        let worker_id = f.id();
        let tape = output_tape(f, witness.output, witness.join_literal).unwrap();
        let print = f.instruction(tape.print).unwrap();
        let print_block = print.block;
        let print_id = print.id;
        let output_origin = print.origin.clone();
        let original_module = format!("{module:?}");
        let original_types = module.types.clone();
        let int_kind = SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        };
        let int = module
            .type_ids
            .get(&int_kind)
            .copied()
            .filter(|ty| module.type_kind(*ty) == Some(&int_kind));
        let (operation, result_types) = match (&print.operation, int) {
            (Operation::PrintString { value }, Some(int)) => (
                Operation::StdoutWrite { source: *value },
                vec![EntityType::Value(int)],
            ),
            (Operation::PrintString { .. } | Operation::PrintLiteral { .. }, _) => (
                Operation::PrintLiteral {
                    bytes: b"unexpected\n".to_vec(),
                },
                Vec::new(),
            ),
            _ => unreachable!(),
        };
        let mut changed = baseline.clone();
        let term = changed.blocks[print_block.index()]
            .terminator
            .take()
            .unwrap();
        let (effect, _) = changed
            .append_instruction(print_block, operation, result_types, output_origin)
            .unwrap();
        let ids = &mut changed.blocks[print_block.index()].instructions;
        assert_eq!(ids.pop(), Some(effect));
        let after = ids.iter().position(|id| *id == print_id).unwrap() + 1;
        ids.insert(after, effect);
        changed.blocks[print_block.index()].terminator = Some(term);
        *program
            .module_mut(worker_id.module())
            .unwrap()
            .function_mut(worker_id)
            .unwrap() = changed;
        crate::ssa::verify::verify_program(&program)
            .expect("extra output remains ordinary-verifier-valid");
        let changed = program
            .module(worker_id.module())
            .unwrap()
            .function(worker_id)
            .unwrap();
        assert!(
            paths(changed, &witness).is_none(),
            "extra reachable output must fail the strict source tape"
        );
        *program
            .module_mut(worker_id.module())
            .unwrap()
            .function_mut(worker_id)
            .unwrap() = baseline;
        crate::ssa::verify::verify_program(&program).expect("exact original restored");
        let restored = program.module(worker_id.module()).unwrap();
        assert_eq!(restored.types, original_types, "exact original type table");
        assert_eq!(
            format!("{restored:?}"),
            original_module,
            "complete original module, including all indices and functions"
        );
        println!(
            "CF-X04 reversed-registration={reverse} actual routes={routes:?}; physical proof only, no assumed route"
        );
    }
}
