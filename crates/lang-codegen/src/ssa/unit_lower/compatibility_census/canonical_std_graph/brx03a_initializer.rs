//! Actual original direct BorrowCall initializer; no forced routes or model fixtures.
use super::super::UnitSource;
use super::{brx02_plain_alias::same_producer, observe};
use crate::ssa::{
    model::{
        BlockId, EntityId, EntityType, Function, FunctionId, Instruction, LoanKind, Operation,
        Origin, SsaTypeKind, TerminatorKind,
    },
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::UnitLoanTarget,
    source::SourceMap,
    type_checking::{
        NominalKind, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitTypeKind,
    },
};

const TEXT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/borrow_cursor_cli/call_initializer.ko.in"
));

fn unique(f: &Function, predicate: impl Fn(&Instruction) -> bool) -> Option<&Instruction> {
    let mut rows = f.instructions.iter().filter(|row| predicate(row));
    let one = rows.next()?;
    rows.next().is_none().then_some(one)
}
fn before(f: &Function, a: &Instruction, b: &Instruction) -> bool {
    if a.block != b.block {
        return false;
    }
    let ids = &f.block(a.block).unwrap().instructions;
    matches!((ids.iter().position(|id| *id == a.id), ids.iter().position(|id| *id == b.id)), (Some(a), Some(b)) if a < b)
}

// The ordinary call emitter lowers this authored literal to exactly one
// String owner, Shared temporary loan, print, End and Drop. Track all six
// identities, not merely the count of observable output operations.
fn exact_output(
    f: &Function,
    sources: &SourceMap,
) -> Option<[crate::ssa::model::InstructionId; 6]> {
    let literal = unique(f, |row| {
        sources.slice(row.origin.span()) == Ok(r#""read""#)
            && matches!(&row.operation, Operation::StringLiteral { bytes, .. } if bytes == b"read")
    })?;
    let [EntityId::Value(owner)] = literal.results.as_slice() else {
        return None;
    };
    let place = unique(f, |row| {
        row.operation == Operation::RootPlace { owner: *owner }
    })?;
    let [EntityId::Place(place_id)] = place.results.as_slice() else {
        return None;
    };
    let begin = unique(f, |row| {
        row.operation
            == Operation::BorrowBegin {
                place: *place_id,
                kind: LoanKind::Shared,
            }
    })?;
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        return None;
    };
    let print = unique(f, |row| {
        matches!(
            row.operation,
            Operation::PrintString { .. } | Operation::PrintLiteral { .. }
        )
    })?;
    if print.operation != (Operation::PrintString { value: *loan }) {
        return None;
    }
    let end = unique(f, |row| {
        row.operation == Operation::BorrowEnd { loan: *loan }
    })?;
    let drop = unique(f, |row| row.operation == Operation::Drop { owner: *owner })?;
    let authored = |row: &Instruction, text| {
        matches!(row.origin, Origin::Source(_)) && sources.slice(row.origin.span()) == Ok(text)
    };
    if ![literal, place, begin, drop]
        .into_iter()
        .all(|row| authored(row, r#""read""#))
        || ![print, end]
            .into_iter()
            .all(|row| authored(row, r#"println("read")"#))
        || ![print, end, drop].iter().all(|row| row.results.is_empty())
        || ![literal, place, begin, print, end, drop]
            .windows(2)
            .all(|pair| before(f, pair[0], pair[1]))
    {
        return None;
    }
    Some([literal.id, place.id, begin.id, print.id, end.id, drop.id])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Exact {
    rebase: crate::ssa::model::InstructionId,
    child: crate::ssa::model::LoanId,
    branch: BlockId,
    null_target: BlockId,
}

// Authenticate the actual call operand, root and rebase via SSA definitions,
// never infer ownership from same-type slots. Both actual outgoing paths must
// end the rebased cursor then the root then retire the original owner.
fn exact(f: &Function, target: FunctionId, sources: &SourceMap) -> Option<Exact> {
    let call = unique(f, |r| {
        sources.slice(r.origin.span()) == Ok("next(node)")
            && matches!(r.operation, Operation::BorrowCall { .. })
    })?;
    let Operation::BorrowCall {
        callee,
        source,
        arguments,
    } = &call.operation
    else {
        return None;
    };
    if *callee != target || arguments.as_slice() != [EntityId::Loan(*source)] {
        return None;
    }
    let [EntityId::Loan(result)] = call.results.as_slice() else {
        return None;
    };
    let child = unique(f, |r| r.results.as_slice() == [EntityId::Loan(*source)])?;
    let Operation::SharedReborrow { source: root } = child.operation else {
        return None;
    };
    let begin = unique(f, |r| r.results.as_slice() == [EntityId::Loan(root)])?;
    let Operation::BorrowBegin {
        place,
        kind: LoanKind::Shared,
    } = begin.operation
    else {
        return None;
    };
    let place_row = unique(f, |r| r.results.as_slice() == [EntityId::Place(place)])?;
    let Operation::RootPlace { owner } = place_row.operation else {
        return None;
    };
    let allocation = unique(f, |r| {
        r.results.as_slice() == [EntityId::Value(owner)]
            && matches!(r.operation, Operation::HeapAllocate { .. })
    })?;
    if sources.slice(allocation.origin.span()) != Ok("Node(1, Node(2, null))")
        || sources.slice(place_row.origin.span()) != Ok("node")
        || sources.slice(begin.origin.span()) != Ok("node")
        || sources.slice(child.origin.span()) != Ok("node")
        || !before(f, place_row, begin)
        || !before(f, begin, child)
        || !before(f, child, call)
    {
        return None;
    }
    let rebase = unique(f, |r| {
        matches!(r.operation, Operation::SharedLoanRebase { .. })
    })?;
    if rebase.operation
        != (Operation::SharedLoanRebase {
            root,
            source: *result,
        })
    {
        return None;
    }
    let [EntityId::Loan(cursor)] = rebase.results.as_slice() else {
        return None;
    };
    let end = |loan| unique(f, |r| r.operation == Operation::BorrowEnd { loan });
    let end_result = end(*result)?;
    let end_operand = end(*source)?;
    if !before(f, call, rebase)
        || !before(f, rebase, end_result)
        || !before(f, end_result, end_operand)
    {
        return None;
    }
    let root_id = EntityId::Loan(root);
    let cursor_id = EntityId::Loan(*cursor);
    let owner_id = EntityId::Value(owner);
    let output = exact_output(f, sources)?;
    // The original body has no narrowed payload use: the ordinary condition
    // lowering emits NullableLoanIsNull with true=null, false=present. The
    // source predicate is cur != null, so only the false edge prints.
    let predicate = unique(f, |row| {
        matches!(row.operation, Operation::NullableLoanIsNull { source } if same_producer(f, EntityId::Loan(source), cursor_id))
            && sources.slice(row.origin.span()) == Ok("cur != null")
    })?;
    let [EntityId::Value(condition)] = predicate.results.as_slice() else {
        return None;
    };
    let branch = f.block(predicate.block)?;
    let TerminatorKind::Conditional {
        condition: actual,
        when_true,
        when_false,
    } = &branch.terminator.as_ref()?.kind
    else {
        return None;
    };
    if actual != condition || when_true.target == when_false.target {
        return None;
    }
    let null_target = when_true.target;
    let prefix = [
        place_row.id,
        begin.id,
        child.id,
        call.id,
        rebase.id,
        end_result.id,
        end_operand.id,
    ];
    let mut paths = vec![(
        f.entry_block()?,
        Vec::<BlockId>::new(),
        Vec::<u8>::new(),
        false,
        None,
    )];
    let mut completed = 0;
    let mut branches = 0;
    while let Some((block, mut visited, mut events, mut after_operand, present)) = paths.pop() {
        if visited.contains(&block) {
            return None;
        }
        visited.push(block);
        let rows = f.block(block)?;
        for id in &rows.instructions {
            let row = f.instruction(*id)?;
            if !after_operand {
                if *id == end_operand.id {
                    after_operand = true;
                } else if !prefix.contains(id) {
                    // Source constructors may only build their ordinary
                    // value/nullable/aggregate/heap results here. No output,
                    // unaccounted borrow/cleanup, calls or other effects.
                    let span = row.origin.span();
                    let constructor = allocation.origin.span();
                    if span.source_id() != constructor.source_id()
                        || span.start() < constructor.start()
                        || span.end() > constructor.end()
                        || !matches!(
                            row.operation,
                            Operation::Constant(_)
                                | Operation::NullableNull { .. }
                                | Operation::NullableWrap { .. }
                                | Operation::AggregateConstruct { .. }
                                | Operation::HeapAllocate { .. }
                        )
                    {
                        return None;
                    }
                }
                continue;
            }
            if *id == predicate.id {
                if present.is_some() || block != branch.id {
                    return None;
                }
                continue;
            }
            if let Some(position) = output.iter().position(|candidate| candidate == id) {
                events.push(4 + position as u8);
                continue;
            }
            match row.operation {
                Operation::BorrowEnd { loan }
                    if same_producer(f, EntityId::Loan(loan), cursor_id) =>
                {
                    events.push(1)
                }
                Operation::BorrowEnd { loan }
                    if same_producer(f, EntityId::Loan(loan), root_id) =>
                {
                    events.push(2)
                }
                Operation::Drop { owner: dropped }
                    if same_producer(f, EntityId::Value(dropped), owner_id) =>
                {
                    events.push(3)
                }
                _ => return None,
            }
        }
        match &rows.terminator.as_ref()?.kind {
            TerminatorKind::Branch(edge) => {
                paths.push((edge.target, visited, events, after_operand, present))
            }
            TerminatorKind::Conditional {
                condition: actual,
                when_true,
                when_false,
            } if block == branch.id
                && actual == condition
                && present.is_none()
                && after_operand
                && events.is_empty() =>
            {
                branches += 1;
                paths.push((
                    when_true.target,
                    visited.clone(),
                    events.clone(),
                    after_operand,
                    Some(false),
                ));
                paths.push((
                    when_false.target,
                    visited,
                    events,
                    after_operand,
                    Some(true),
                ));
            }
            TerminatorKind::Return { values }
                if values.is_empty()
                    && match present {
                        Some(false) => events == [1, 2, 3],
                        Some(true) => events == [4, 5, 6, 7, 8, 9, 1, 2, 3],
                        None => false,
                    } =>
            {
                completed += 1
            }
            _ => return None,
        }
    }
    (completed == 2 && branches == 1).then_some(Exact {
        rebase: rebase.id,
        child: *source,
        branch: branch.id,
        null_target,
    })
}

#[test]
fn brx03a_cursor_call_initializer_actual_root_callee_and_lexical_cleanup() {
    assert_eq!(TEXT.len(), 320);
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("cursor-init.ko", TEXT)
        } else {
            UnitSource::analyze("cursor-init.ko", TEXT)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let main = unit.declaration("main", SymbolKind::Function);
        let next = unit.declaration("next", SymbolKind::Function);
        let ((lowered, routes), generated) =
            super::super::generated_routes::observe(|| observe(|| unit.lower_entry(main)));
        let (mut program, entry) = lowered.expect("ordinary direct initializer actual lowering");
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert!(generated.is_empty());
        let module = program.module(entry.module()).unwrap();
        let f = module.function(entry).unwrap();
        assert_eq!(f.origin, Origin::Source(unit.declaration_span(main)));
        let callee = module
            .functions
            .iter()
            .find(|f| f.origin == Origin::Source(unit.declaration_span(next)))
            .unwrap();
        let routes_refine = routes.get("refine").expect("actual ordinary refine");
        assert_eq!(routes.len(), 1);
        for f in [f, callee] {
            let span = f.origin.span();
            assert!(routes_refine.contains(&(f.name.clone(), span.start(), span.end())));
        }
        // Existing expression-body borrow-return lowering emits the field
        // at the whole actual declaration span. Authenticate the precise
        // returned expression/formal/field separately using the real typed
        // and ownership products before inspecting that physical origin.
        println!(
            "BR-X03a rooted={rooted} actual callee origin={:?} blocks={:?} instructions={:?}",
            callee.origin, callee.blocks, callee.instructions
        );
        let signature = unit
            .types()
            .signatures()
            .declaration(next)
            .unwrap()
            .callable()
            .unwrap();
        let formal = signature.parameters()[0].symbol().unwrap();
        let contract = signature.borrow_return().unwrap();
        let [fact] = unit
            .ownership()
            .borrow_return_origins()
            .iter()
            .filter(|row| row.declaration_span() == contract.marker_span())
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual returned field fact");
        };
        let expression = fact.expression();
        assert_eq!(expression.source_unit(), formal.source_unit());
        let expr = unit
            .parsed()
            .ast()
            .expressions()
            .get(expression.expression())
            .unwrap();
        assert_eq!(unit.sources().slice(expr.span()), Ok("node.next"));
        let projection = unit.types().aggregate_projection(expression).unwrap();
        assert_eq!(projection.expression(), expression);
        assert_eq!(projection.kind(), UnitAggregateProjectionKind::Field);
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            panic!("actual field receiver");
        };
        assert_eq!(receiver.source_unit(), formal.source_unit());
        let receiver_span = unit
            .parsed()
            .ast()
            .expressions()
            .get(receiver.expression())
            .unwrap()
            .span();
        assert_eq!(unit.sources().slice(receiver_span), Ok("node"));
        let [reference] = unit
            .names()
            .names()
            .references_at(receiver.source_unit(), receiver_span)
        else {
            panic!("actual incoming formal reference");
        };
        assert_eq!(*reference.target(), UnitReferenceTarget::Symbol(formal));
        let UnitLoanTarget::Place(place) = fact.origin() else {
            panic!("actual field path");
        };
        assert_eq!(place.root(), formal);
        assert_eq!(place.as_field_path(), Some(&[projection.field()][..]));
        let owner_ty = unit.types().expression_type(receiver).unwrap();
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = unit.types().types().get(owner_ty)
        else {
            panic!("actual owning class type");
        };
        let nominal = unit
            .types()
            .signatures()
            .declaration(*declaration)
            .unwrap()
            .nominal()
            .unwrap();
        assert_eq!(nominal.kind(), NominalKind::Class);
        assert!(arguments.is_empty());
        let field_index = nominal
            .fields()
            .iter()
            .position(|field| field.symbol() == projection.field())
            .unwrap();
        let declared_field = &nominal.fields()[field_index];
        assert_eq!(unit.sources().slice(declared_field.span()), Ok("next"));
        assert_eq!(declared_field.ty(), projection.ty());
        assert_eq!(field_index, 1);

        let field = unique(callee, |r| {
            matches!(r.operation, Operation::SharedHeapFieldLoan { field, .. } if field == field_index)
                && r.origin == callee.origin
        }).expect("actual direct next field at exact declared return origin");
        let Operation::SharedHeapFieldLoan { base, .. } = field.operation else {
            unreachable!()
        };
        let args = &callee
            .block(callee.entry_block().unwrap())
            .unwrap()
            .parameters;
        assert_eq!(args.as_slice(), [EntityId::Loan(base)]);
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target: owner,
        } = callee.entity(EntityId::Loan(base)).unwrap().ty
        else {
            panic!("actual shared entry loan");
        };
        let SsaTypeKind::HeapOwner {
            payload: Some(payload),
            ..
        } = &module.types[owner.index()]
        else {
            panic!("actual entry heap layout");
        };
        let SsaTypeKind::Aggregate { fields, .. } = &module.types[payload.index()] else {
            panic!("actual concrete class payload");
        };
        let [EntityId::Loan(field_result)] = field.results.as_slice() else {
            panic!("actual field loan")
        };
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target: returned,
        } = callee.entity(EntityId::Loan(*field_result)).unwrap().ty
        else {
            panic!("actual shared returned field");
        };
        assert_eq!(fields[field_index], returned);
        assert_eq!(
            module.types[returned.index()],
            SsaTypeKind::NullableHandle { inner: owner }
        );
        assert_eq!(callee.return_types.as_slice(), [returned]);
        assert_eq!(callee.borrow_return, Some(0));
        assert_eq!(
            callee.instructions.len(),
            1,
            "only the real field projection, no incoming End or drop"
        );
        let [returned] = callee
            .blocks
            .iter()
            .filter_map(
                |block| match block.terminator.as_ref().map(|term| &term.kind) {
                    Some(TerminatorKind::BorrowReturn { loan }) => Some(*loan),
                    _ => None,
                },
            )
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual returned loan");
        };
        assert_eq!(returned, *field_result);
        let target = callee.id();
        let proof = exact(f, target, unit.sources()).unwrap_or_else(|| {
            panic!(
                "actual initializer identity and cleanup failed: blocks={:?} instructions={:?}",
                f.blocks, f.instructions
            )
        });
        println!(
            "BR-X03a rooted={rooted} actual routes={routes:?} source={:?} callee={:?}",
            f.origin, callee.origin
        );
        // Program is not Clone. Keep the actual complete baseline Function
        // and mutate only the corresponding row/edge of the same verified
        // Program. Restore the exact original function, and re-verify it,
        // between independent mutations.
        let baseline = f.clone();
        let restore = |program: &mut crate::ssa::model::Program| {
            let current = program
                .module_mut(entry.module())
                .unwrap()
                .function_mut(entry)
                .unwrap();
            *current = baseline.clone();
            assert_eq!(current, &baseline);
            assert_eq!(exact(current, target, unit.sources()), Some(proof));
            verify_program(program).expect("restored exact original verified program");
        };

        // Rebase to the same-typed child instead of the stable owner root.
        // This is an independently rejected structural/lifetime mutation,
        // not evidence of a general-verifier-valid wrong-root program.
        {
            let changed = program
                .module_mut(entry.module())
                .unwrap()
                .function_mut(entry)
                .unwrap();
            let row = changed
                .instructions
                .iter_mut()
                .find(|row| row.id == proof.rebase)
                .unwrap();
            let Operation::SharedLoanRebase { source, .. } = row.operation else {
                unreachable!()
            };
            row.operation = Operation::SharedLoanRebase {
                root: proof.child,
                source,
            };
            assert!(
                exact(changed, target, unit.sources()).is_none(),
                "wrong stable root"
            );
        }
        assert!(
            verify_program(&program).is_err(),
            "ended child cannot remain the cursor root"
        );
        restore(&mut program);

        // Swapping complete physical edges preserves ordinary SSA validity but
        // must reverse the authored null-test observation and fail this oracle.
        {
            let changed = program
                .module_mut(entry.module())
                .unwrap()
                .function_mut(entry)
                .unwrap();
            let term = changed.blocks[proof.branch.index()]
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
            assert!(
                exact(changed, target, unit.sources()).is_none(),
                "wrong null edge polarity"
            );
        }
        verify_program(&program).expect("complete branch edge swap is ordinary-verifier-valid");
        restore(&mut program);

        // Extra output in the actual null edge is executable valid SSA, not
        // a broken model that the generic verifier would already reject.
        {
            let changed = program
                .module_mut(entry.module())
                .unwrap()
                .function_mut(entry)
                .unwrap();
            let term = changed.blocks[proof.null_target.index()]
                .terminator
                .take()
                .unwrap();
            changed
                .append_instruction(
                    proof.null_target,
                    Operation::PrintLiteral {
                        bytes: b"unexpected\n".to_vec(),
                    },
                    vec![],
                    changed.origin.clone(),
                )
                .unwrap();
            changed.blocks[proof.null_target.index()].terminator = Some(term);
            assert!(
                exact(changed, target, unit.sources()).is_none(),
                "extra output in null path"
            );
        }
        verify_program(&program)
            .expect("additional literal output remains ordinary-verifier-valid");
        restore(&mut program);
    }
}
