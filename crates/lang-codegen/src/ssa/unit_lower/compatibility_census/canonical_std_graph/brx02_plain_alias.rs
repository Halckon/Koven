//! Opt-in ordinary Unit gate probe of the original BR-X02 lexical lineage.
use super::{observe, register_standard};
use crate::{
    native::owned_unit_process_program,
    ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::{parameter, result},
        model::{EntityId, Function, Instruction, LoanKind, Operation, Origin, TerminatorKind},
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        BorrowBindingStorage, UnitDropPoint, UnitLoanTarget, owned_compilation_unit_view,
    },
    parser::{Expression, Statement},
    source::SourceMap,
    type_checking::{
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitExpressionId,
        UnitTypeKind, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

#[test]
#[ignore = "BR-X02 actual ordinary FE/SSA/LLVM first gate; not yet measured"]
fn ordinary_plain_alias_chain_and_cursor_record_actual_gate() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/borrow_cursor_cli/plain_alias_probe.rs"
    ))
    .split_once("const SOURCE: &str = r#\"")
    .unwrap()
    .1
    .split_once("\"#;")
    .unwrap()
    .0;
    for (root, path) in [("single", "main.ko"), ("src", "Main.ko")] {
        let mut sources = SourceMap::new();
        let user = sources.add_source(path, source).unwrap();
        let mut descriptors = vec![UnitSourceDescriptor::new(root, path, user)];
        let (mut names, mut types) = standard_environments();
        register_standard(&mut sources, &mut descriptors, &mut names, &mut types);
        let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
        let names = snapshot.validated_names().expect("actual name admission");
        let sources = snapshot.sources();
        let inputs = snapshot.inputs();
        let file = inputs
            .iter()
            .find(|row| row.source_id() == user)
            .unwrap()
            .parsed();
        let [entry] = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|d| {
                d.name() == "main"
                    && d.name_span().source_id() == user
                    && file.roots().contains(&d.root())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual source main")
        };
        let unit = entry.source_unit();
        let scope = file.ast().items().get(entry.root()).unwrap().span();
        let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
        assert!(
            raw.diagnostics().is_empty(),
            "{root}: {:?}",
            raw.diagnostics()
        );
        complete_compilation_unit_types(sources, &inputs, names, &types, &raw)
            .expect("actual final type admission");
        let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &types, raw)
            .unwrap()
            .into_result()
            .expect("actual ownership products");
        assert!(
            owned.diagnostics().is_empty() && owned.deferred().is_empty(),
            "{root}: diagnostics={:?} deferred={:?}",
            owned.diagnostics(),
            owned.deferred()
        );
        let facts = owned.borrow_results();
        let ast = file.ast();
        let binding = |text| {
            let [row] = facts
                .bindings()
                .iter()
                .filter(|r| {
                    r.initializer().source_unit() == unit
                        && sources.slice(
                            ast.expressions()
                                .get(r.initializer().expression())
                                .unwrap()
                                .span(),
                        ) == Ok(text)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual initializer: {text}")
            };
            row
        };
        let a = binding("list.branch");
        let b = binding("a.child");
        let cur = binding("list.head");
        assert_eq!(facts.bindings().len(), 3);
        assert!(!a.is_cursor() && !b.is_cursor() && cur.is_cursor());
        let UnitLoanTarget::Place(root_place) = cur.origin() else {
            panic!("actual cursor root")
        };
        assert!(root_place.is_root());
        assert_eq!(a.parent(), None);
        assert_eq!(b.parent(), Some(a.binding()));
        assert_eq!(cur.parent(), None);
        assert!(
            [a, b, cur]
                .into_iter()
                .all(|row| row.storage() == BorrowBindingStorage::BorrowedStorage
                    && row.source_loan().is_none())
        );
        let UnitLoanTarget::Place(a_place) = a.origin() else {
            panic!("actual a source")
        };
        assert_eq!(a_place.root(), root_place.root());
        // The frontend preserves the parent lease rather than fabricating an
        // extra address for the child's physical projection.
        assert_eq!(b.origin(), a.origin());
        let t = typed.types();
        let projection = |expression: UnitExpressionId, expected| {
            assert_eq!(expression.source_unit(), unit);
            let p = t
                .aggregate_projection(expression)
                .expect("actual typed field");
            assert_eq!(p.expression(), expression);
            assert_eq!(p.kind(), UnitAggregateProjectionKind::Field);
            let UnitAggregateProjectionReceiver::Expression(receiver) = p.receiver() else {
                panic!("actual explicit field source")
            };
            assert_eq!(receiver.source_unit(), unit);
            let node = ast.expressions().get(receiver.expression()).unwrap();
            assert!(matches!(node.payload(), Expression::Name));
            let [reference] = names.names().references_at(unit, node.span()) else {
                panic!("one actual receiver reference")
            };
            assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(expected));
            let receiver_ty = t.symbol_type(expected).unwrap();
            // Narrowed cursor reads may refine the nullable receiver type.
            let receiver_ty = t
                .non_null_use(receiver)
                .map_or(receiver_ty, |row| row.narrowed_type());
            let Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) = t.types().get(receiver_ty)
            else {
                panic!("actual class receiver")
            };
            assert!(arguments.is_empty());
            let nominal = t
                .signatures()
                .declaration(*declaration)
                .unwrap()
                .nominal()
                .unwrap();
            let [index] = nominal
                .fields()
                .iter()
                .enumerate()
                .filter_map(|(i, field)| {
                    (field.symbol() == p.field() && field.ty() == p.ty()).then_some(i)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual declared field index")
            };
            (p.field(), index)
        };
        let (branch_field, branch_index) = projection(a.initializer(), root_place.root());
        let (child_field, child_index) = projection(b.initializer(), a.binding());
        let (head_field, head_index) = projection(cur.initializer(), root_place.root());
        assert_eq!(a_place.as_field_path(), Some([branch_field].as_slice()));
        assert_ne!(branch_field, child_field);
        assert_ne!(branch_field, head_field);
        assert!(owned.formed_owned_locals().contains(&root_place.root()));
        let ends = facts.ends();
        let end = |symbol| {
            let [(ordinal, row)] = ends
                .iter()
                .enumerate()
                .filter(|(_, r)| r.binding() == symbol)
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual lexical end")
            };
            (ordinal, row.point())
        };
        let (b_order, b_end) = end(b.binding());
        let (a_order, a_end) = end(a.binding());
        assert_eq!(b_end, a_end);
        assert!(b_order < a_order);
        let UnitDropPoint::AfterStatement(alias_end) = a_end else {
            panic!("actual ordinary lexical end")
        };
        let end_span = ast.statements().get(alias_end.statement()).unwrap().span();
        assert_eq!(alias_end.source_unit(), unit);
        assert!(end_span.end() < cur.marker_span().start());
        let (_, cursor_end) = end(cur.binding());
        let UnitDropPoint::AfterStatement(cursor_end) = cursor_end else {
            panic!("actual source cursor end")
        };
        assert_eq!(cursor_end.source_unit(), unit);
        let cursor_end_node = ast.statements().get(cursor_end.statement()).unwrap();
        assert!(matches!(cursor_end_node.payload(), Statement::While { .. }));
        let [rebind] = facts.rebinds() else {
            panic!("actual direct-place rebind")
        };
        assert_eq!(rebind.binding(), cur.binding());
        assert!(rebind.source_loan().is_none());
        assert_eq!(
            sources.slice(
                ast.expressions()
                    .get(rebind.value().expression())
                    .unwrap()
                    .span()
            ),
            Ok("cur.next")
        );
        let (_, next_index) = projection(rebind.value(), cur.binding());
        let rebind_span = ast
            .expressions()
            .get(rebind.assignment().expression())
            .unwrap()
            .span();
        let a_span = ast
            .expressions()
            .get(a.initializer().expression())
            .unwrap()
            .span();
        let b_span = ast
            .expressions()
            .get(b.initializer().expression())
            .unwrap()
            .span();
        let cur_span = ast
            .expressions()
            .get(cur.initializer().expression())
            .unwrap()
            .span();
        let owned = owned.validate().expect("actual validated ownership");
        let view =
            owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned).unwrap();
        let files = inputs
            .iter()
            .map(|input| input.parsed())
            .collect::<Vec<_>>();
        let legacy_gate = view.ownership().field_replacements().is_empty()
            && view.types().ownership_primitives().is_empty();
        // Match the ordinary preflight's legacy_gate condition, never force a
        // different provider. The public binary omits the precise error span.
        let binding_stage = crate::ssa::unit_lower::validate_bindings(
            &files,
            view.names(),
            view.types(),
            view.ownership(),
            legacy_gate,
        );
        println!("BR-X02 {root}: legacy_gate={legacy_gate} exact binding stage={binding_stage:?}");
        if let Err(error) = &binding_stage {
            println!(
                "BR-X02 {root}: source-specific binding error = {:?}",
                error.span.map(|span| sources.slice(span))
            );
        }
        let (lowered, completed) = observe(|| owned_unit_process_program(&view, entry.id().into()));
        println!("BR-X02 {root}: actual routes={completed:?}");
        let (program, plan) = lowered.unwrap_or_else(|error| {
            panic!(
                "{root}: actual lowering error={error:?}; source={:?}",
                error.span().map(|span| sources.slice(span))
            )
        });
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry_plan(&program, plan).unwrap();
        let id = plan.function();
        let f = program.module(id.module()).unwrap().function(id).unwrap();
        assert_eq!(f.origin, Origin::Source(scope));
        let key = (f.name.clone(), scope.start(), scope.end());
        let routes = completed
            .iter()
            .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
            .collect::<Vec<_>>();
        assert_eq!(routes, ["refine"]);
        assert!(binding_stage.is_ok());
        // Only a truly verified physical program may satisfy the actual
        // source loan order. The current known refusal never reaches here.
        assert_physical(
            f,
            a_span,
            b_span,
            cur_span,
            rebind_span,
            [branch_index, child_index, head_index, next_index],
            sources,
        );
    }
}

fn assert_physical(
    function: &Function,
    a_span: lang_frontend::source::Span,
    b_span: lang_frontend::source::Span,
    cur_span: lang_frontend::source::Span,
    rebind_span: lang_frontend::source::Span,
    [branch_index, child_index, head_index, next_index]: [usize; 4],
    sources: &SourceMap,
) {
    let contains = |row: &Instruction, span: lang_frontend::source::Span| {
        let actual = row.origin.span();
        actual.source_id() == span.source_id()
            && actual.start() <= span.start()
            && span.end() <= actual.end()
    };
    let field = |span, index| {
        let [row]=function.instructions.iter().filter(|row|contains(row,span)&&matches!(row.operation,Operation::SharedHeapFieldLoan{field,..} if field==index)).collect::<Vec<_>>()[..] else {panic!("one actual field projection for {:?}", sources.slice(span))};
        let Operation::SharedHeapFieldLoan { base, .. } = row.operation else {
            unreachable!()
        };
        let [result @ EntityId::Loan(_)] = row.results.as_slice() else {
            panic!("actual physical field loan")
        };
        (row, EntityId::Loan(base), *result)
    };
    let (a, a_root, a_loan) = field(a_span, branch_index);
    let (b, b_parent, b_loan) = field(b_span, child_index);
    assert!(same_producer(function, b_parent, a_loan));
    let end = |loan| {
        let [end]=function.instructions.iter().filter(|row|matches!(row.operation,Operation::BorrowEnd{loan:id} if same_producer(function,EntityId::Loan(id),loan))).collect::<Vec<_>>()[..] else {panic!("one actual loan end {loan:?}")};
        end
    };
    let before = |first: &Instruction, second: &Instruction| {
        assert_eq!(first.block, second.block, "straight-line lexical region");
        let ids = &function.block(first.block).unwrap().instructions;
        let index = |id| ids.iter().position(|actual| *actual == id).unwrap();
        assert!(index(first.id) < index(second.id));
    };
    before(a, b);
    before(b, end(b_loan));
    before(end(b_loan), end(a_loan));
    before(end(a_loan), end(a_root));
    let rebases = |span| {
        function
            .instructions
            .iter()
            .filter(|row| {
                contains(row, span) && matches!(row.operation, Operation::SharedLoanRebase { .. })
            })
            .collect::<Vec<_>>()
    };
    let rebase_parts = |row: &Instruction| {
        let Operation::SharedLoanRebase { root, source } = row.operation else {
            unreachable!()
        };
        let [result @ EntityId::Loan(_)] = row.results.as_slice() else {
            panic!("one actual rebase result")
        };
        (EntityId::Loan(root), EntityId::Loan(source), *result)
    };
    let declarations = rebases(cur_span);
    let [initial] = declarations.as_slice() else {
        panic!("one declaration rebase")
    };
    let (root, initial_source, initial_cursor) = rebase_parts(initial);
    let (head, head_parent, head_source) = field(cur_span, head_index);
    assert!(same_producer(function, head_parent, root));
    assert_eq!(initial_source, head_source);
    before(end(a_root), head);
    before(head, initial);
    before(initial, end(head_source));

    let updates = rebases(rebind_span);
    let [first, second] = updates.as_slice() else {
        panic!("two exact rebases of the authored assignment")
    };
    let (first_root, first_source, next) = rebase_parts(first);
    let (second_root, second_source, rebound) = rebase_parts(second);
    assert_ne!(next, rebound);
    assert_ne!(rebound, initial_cursor);
    assert!(same_producer(function, first_root, root));
    assert!(same_producer(function, second_root, root));
    assert_eq!(second_source, next);
    let (next_field, next_parent, next_source) = field(rebind_span, next_index);
    assert_eq!(first_source, next_source);
    before(next_field, first);
    before(first, end(next_source));

    let expected_generations = std::collections::BTreeSet::from([initial_cursor, rebound]);
    let old_generation = |entity| producer_roots(function, entity) == expected_generations;
    // The source of cur.next is the non-null view of the *old* transported
    // cursor generation. Do not infer that view from the same target type.
    let [(view, old_source)] = function
        .blocks
        .iter()
        .filter_map(|block| {
            let TerminatorKind::NullableLoanBranch { source, view, .. } =
                &block.terminator.as_ref()?.kind
            else {
                return None;
            };
            same_producer(function, next_parent, EntityId::Loan(*view))
                .then_some((EntityId::Loan(*view), EntityId::Loan(*source)))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual nullable cursor view for next field")
    };
    assert!(old_generation(old_source));
    let old_end = |row: &&Instruction| {
        row.block == second.block
            && matches!(row.operation, Operation::BorrowEnd { loan } if old_generation(EntityId::Loan(loan)))
    };
    let [old_end] = function
        .instructions
        .iter()
        .filter(old_end)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual old cursor retirement in rebind block")
    };
    before(end(next_source), end(view));
    before(end(view), old_end);
    before(old_end, second);
    before(second, end(next));
    let owner = |loan| {
        let [begin] = function
            .instructions
            .iter()
            .filter(|row| {
                matches!(
                    row.operation,
                    Operation::BorrowBegin {
                        kind: LoanKind::Shared,
                        ..
                    }
                ) && row
                    .results
                    .iter()
                    .any(|result| same_producer(function, loan, *result))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual original resource root lease")
        };
        let Operation::BorrowBegin { place, .. } = begin.operation else {
            unreachable!()
        };
        let [root_place] = function
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation, Operation::RootPlace { .. })
                    && row
                        .results
                        .iter()
                        .any(|result| same_producer(function, EntityId::Place(place), *result))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual owner place")
        };
        let Operation::RootPlace { owner } = root_place.operation else {
            unreachable!()
        };
        (EntityId::Value(owner), root_place.results[0])
    };
    let (original_owner, _) = owner(a_root);
    let (cursor_owner, cursor_place) = owner(root);
    assert!(same_producer(function, cursor_owner, original_owner));
    let [consume] = function.instructions.iter().filter(|row|
        sources.slice(row.origin.span())==Ok("consume(list)")
            && matches!(&row.operation, Operation::DirectCall{receiver:None,arguments,..} if arguments.len()==1)
    ).collect::<Vec<_>>()[..] else {panic!("one actual owner delivery")};
    let Operation::DirectCall { arguments, .. } = &consume.operation else {
        unreachable!()
    };
    let [consumed @ EntityId::Value(_)] = arguments.as_slice() else {
        panic!("actual owner operand")
    };
    let cursor_exit = function.instructions.iter().filter(|row| {
        row.block == consume.block
            && matches!(row.operation, Operation::BorrowEnd { loan } if old_generation(EntityId::Loan(loan)))
    }).collect::<Vec<_>>();
    let [cursor_exit] = cursor_exit.as_slice() else {
        panic!("one actual cursor generation retirement at loop exit")
    };
    before(cursor_exit, end(root));
    if same_producer(function, *consumed, original_owner) {
        before(end(root), consume);
    } else {
        let roots = producer_roots(function, *consumed);
        let [taken] = roots.iter().copied().collect::<Vec<_>>()[..] else {
            panic!("one actual consumed root-place take producer")
        };
        let take = result(function, taken).expect("actual consumed owner producer");
        let Operation::RootPlaceTake { owner, place } = take.operation else {
            panic!("consumed owner is not a root-place take")
        };
        assert!(same_producer(
            function,
            EntityId::Value(owner),
            original_owner
        ));
        assert!(same_producer(
            function,
            EntityId::Place(place),
            cursor_place
        ));
        assert_eq!(take.results.as_slice(), [taken]);
        before(end(root), take);
        before(take, consume);
    }
}

// Follow ordinary transport columns across *all* real incoming edges, including
// NullableLoanBranch's implicit view (the view itself is an independent origin).
// A loop-carried cursor is precisely the set {initial rebase, writeback rebase}.
fn producer_roots(function: &Function, entity: EntityId) -> std::collections::BTreeSet<EntityId> {
    use std::collections::BTreeSet;
    let mut pending = vec![entity];
    let mut seen = BTreeSet::new();
    let mut roots = BTreeSet::new();
    while let Some(value) = pending.pop() {
        if !seen.insert(value) {
            continue;
        }
        if let Some((block, index)) = parameter(function, value)
            && Some(block) != function.entry_block()
        {
            let mut incoming = 0;
            for from in &function.blocks {
                let Some(term) = &from.terminator else {
                    continue;
                };
                let edges = match &term.kind {
                    TerminatorKind::Branch(edge) => vec![(edge, None)],
                    TerminatorKind::Conditional {
                        when_true,
                        when_false,
                        ..
                    } => vec![(when_true, None), (when_false, None)],
                    TerminatorKind::NullableBranch {
                        when_null,
                        when_non_null,
                        view,
                        ..
                    }
                    | TerminatorKind::NullableLoanBranch {
                        when_null,
                        when_non_null,
                        view,
                        ..
                    } => vec![
                        (when_null, None),
                        (when_non_null, Some(EntityId::Loan(*view))),
                    ],
                    _ => Vec::new(),
                };
                for (edge, view) in edges.into_iter().filter(|(edge, _)| edge.target == block) {
                    incoming += 1;
                    if view == Some(value) {
                        assert_eq!(
                            index,
                            edge.arguments.len(),
                            "implicit nullable payload column"
                        );
                        roots.insert(value);
                    } else {
                        let input = edge.arguments[index];
                        assert_eq!(
                            function.entity(input).unwrap().ty,
                            function.entity(value).unwrap().ty
                        );
                        pending.push(input);
                    }
                }
            }
            assert_ne!(incoming, 0, "actual incoming transport");
        } else {
            roots.insert(value);
        }
    }
    roots
}

pub(super) fn same_producer(function: &Function, actual: EntityId, expected: EntityId) -> bool {
    producer_roots(function, actual) == std::collections::BTreeSet::from([expected])
}
