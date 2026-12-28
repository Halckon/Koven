//! Real static BorrowCall owned-field return; ordinary identity/forwarded
//! calls still cannot rebase. The existing root and child dependencies stay.
use super::*;

fn make_next(fixture: &mut Fixture) -> FunctionId {
    let t = fixture.types;
    fixture.function(
        "next",
        vec![t.node_opt],
        vec![shared(t.node)],
        |b, entry, p| {
            b.function.borrow_return = Some(0);
            let field = b.field(entry, p[0], NEXT);
            b.borrow_return(entry, field);
        },
    )
}

fn call(b: &mut Build<'_>, block: BlockId, callee: FunctionId, node: EntityId) -> EntityId {
    b.op(
        block,
        Operation::BorrowCall {
            callee,
            arguments: vec![node],
            source: loan(node),
        },
        shared(b.types.node_opt),
    )
}

fn errors(fixture: &Fixture) -> Vec<VerifyErrorKind> {
    verify_program(&fixture.program)
        .unwrap_err()
        .errors
        .into_iter()
        .map(|e| e.kind)
        .collect()
}

#[test]
fn static_field_return_can_rebase_while_the_old_cursor_is_live() {
    let mut fixture = Fixture::new();
    let t = fixture.types;
    let next = make_next(&mut fixture);
    verify_program(&fixture.program).unwrap();
    fixture.function("walk", vec![], vec![shared(t.list)], |b, entry, p| {
        let first = b.field(entry, p[0], HEAD);
        walk(b, entry, first, |b, block, cursor, node| {
            let returned = call(b, block, next, node);
            let advanced = b.rebase(block, p[0], returned);
            for ended in [returned, node, cursor] {
                b.end(block, ended);
            }
            advanced
        });
    });
    verify_program(&fixture.program).expect("actual field-return caller and cursor dependencies");
    crate::llvm::render_verified_program(&fixture.program)
        .expect("actual borrowed-call rebase LLVM");
}

#[test]
fn field_return_does_not_authorize_the_wrong_actual_source_or_root() {
    let mut fixture = Fixture::new();
    let t = fixture.types;
    let next = make_next(&mut fixture);
    fixture.function(
        "foreign",
        vec![],
        vec![shared(t.list), shared(t.list)],
        |b, entry, p| {
            let first = b.field(entry, p[1], HEAD);
            walk(b, entry, first, |b, block, cursor, node| {
                let returned = call(b, block, next, node);
                let advanced = b.rebase(block, p[0], returned);
                for ended in [returned, node, cursor] {
                    b.end(block, ended);
                }
                advanced
            });
        },
    );
    assert!(errors(&fixture).contains(&underived()));

    let mut fixture = Fixture::new();
    let t = fixture.types;
    let next = make_next(&mut fixture);
    let wrong = fixture.function(
        "wrong_source",
        vec![],
        vec![shared(t.list)],
        |b, entry, p| {
            let first = b.field(entry, p[0], HEAD);
            walk(b, entry, first, |b, block, cursor, node| {
                let actual = b.reborrow(block, node);
                let returned = b.op(
                    block,
                    Operation::BorrowCall {
                        callee: next,
                        arguments: vec![actual],
                        source: loan(node),
                    },
                    shared(t.node_opt),
                );
                let advanced = b.rebase(block, p[0], returned);
                for ended in [returned, actual, node, cursor] {
                    b.end(block, ended);
                }
                advanced
            });
        },
    );
    let function = fixture
        .program
        .module(fixture.module)
        .unwrap()
        .function(wrong)
        .unwrap();
    let [bad_call] = function
        .instructions
        .iter()
        .filter(|row| {
            matches!(
                &row.operation, Operation::BorrowCall { source, arguments, .. }
                if arguments.as_slice() != [EntityId::Loan(*source)]
            )
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one mismatched actual source")
    };
    let reported = verify_program(&fixture.program).unwrap_err();
    assert!(reported.errors.iter().any(|error| {
        error.location == crate::ssa::verify::VerifyLocation::Instruction(bad_call.id)
            && error.kind
                == VerifyErrorKind::OperationContract {
                    reason: "operand and result types do not match the operation contract",
                }
    }));
}

#[test]
fn every_callee_return_path_must_be_a_field_not_a_forwarded_call() {
    let mut fixture = Fixture::new();
    let t = fixture.types;
    let next = make_next(&mut fixture);
    let branch = fixture.function(
        "branch",
        vec![t.node_opt],
        vec![shared(t.node)],
        |b, entry, p| {
            b.function.borrow_return = Some(0);
            let value = b.read(entry, p[0], VALUE);
            let flag = b.equals(entry, value, 0);
            let (field, f) = b.block(vec![shared(t.node)]);
            let (forward, g) = b.block(vec![shared(t.node)]);
            b.split(entry, flag, (field, p.as_slice()), (forward, p.as_slice()));
            let returned = b.field(field, f[0], NEXT);
            b.borrow_return(field, returned);
            let returned = call(b, forward, next, g[0]);
            b.borrow_return(forward, returned);
        },
    );
    // The callee's ordinary borrowed-return ABI is valid. It is just not
    // an independently proved owned-field projection along every path.
    verify_program(&fixture.program).expect("legal ordinary branch borrowed-return callee");
    fixture.function("walk", vec![], vec![shared(t.list)], |b, entry, p| {
        let first = b.field(entry, p[0], HEAD);
        walk(b, entry, first, |b, block, cursor, node| {
            let returned = call(b, block, branch, node);
            let advanced = b.rebase(block, p[0], returned);
            for ended in [returned, node, cursor] {
                b.end(block, ended);
            }
            advanced
        });
    });
    assert!(errors(&fixture).contains(&underived()));
}

#[test]
fn a_nullable_return_path_cannot_be_silently_ignored() {
    let mut fixture = Fixture::new();
    let t = fixture.types;
    let maybe = fixture.function(
        "maybe",
        vec![t.node_opt],
        vec![shared(t.node_opt)],
        |b, entry, p| {
            b.function.borrow_return = Some(0);
            let (absent, a) = b.block(vec![shared(t.node_opt)]);
            let (present, n) = b.block(vec![shared(t.node_opt), shared(t.node)]);
            b.presence(entry, p[0], (absent, &[p[0]]), (present, &[p[0]]));
            let same = b.reborrow(absent, a[0]);
            b.borrow_return(absent, same);
            let field = b.field(present, n[1], NEXT);
            b.borrow_return(present, field);
        },
    );
    // Null is a real normal borrowed return from the formal, but this return
    // path did not traverse an owned field. The ordinary ABI itself is valid.
    verify_program(&fixture.program).expect("ordinary nullable borrow-return callee");
    fixture.function("probe", vec![], vec![shared(t.list)], |b, entry, p| {
        let head = b.field(entry, p[0], HEAD);
        let result = call(b, entry, maybe, head);
        let rebased = b.rebase(entry, p[0], result);
        for ended in [rebased, result, head] {
            b.end(entry, ended);
        }
        b.ret(entry, &[]);
    });
    assert!(errors(&fixture).contains(&underived()));
}

#[test]
fn rebase_field_call_must_not_end_its_source_before_the_child() {
    let mut fixture = Fixture::new();
    let t = fixture.types;
    let next = make_next(&mut fixture);
    let mut expected = None;
    fixture.function("early", vec![], vec![shared(t.list)], |b, entry, p| {
        let first = b.field(entry, p[0], HEAD);
        walk(b, entry, first, |b, block, cursor, node| {
            let returned = call(b, block, next, node);
            expected = Some(VerifyErrorKind::LoanDependencyActive {
                parent: loan(node),
                dependent: loan(returned),
            });
            b.end(block, node);
            let advanced = b.rebase(block, p[0], returned);
            for ended in [returned, node, cursor] {
                b.end(block, ended);
            }
            advanced
        });
    });
    assert!(errors(&fixture).contains(&expected.unwrap()));
}

// The ordinary cursor uses NullableLoanBranch, whose two edges are not
// represented by the older borrowed_cleanup_carrier::incoming test helper.
// Authenticate all actual entry-reachable predecessors, including backedges.
struct CursorEdge<'a> {
    edge: &'a Edge,
    // Only the actual non-null edge creates this final parameter, which is
    // not explicitly transported and cannot be identical to its source.
    view: Option<(EntityId, EntityId)>,
}

fn cursor_edges(block: &Block) -> Vec<CursorEdge<'_>> {
    let ordinary = |edge| CursorEdge { edge, view: None };
    match &block.terminator.as_ref().expect("verified terminator").kind {
        TerminatorKind::Branch(edge) => vec![ordinary(edge)],
        TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } => vec![ordinary(when_true), ordinary(when_false)],
        TerminatorKind::NullableBranch {
            owner,
            when_null,
            when_non_null,
            view,
        } => vec![
            ordinary(when_null),
            CursorEdge {
                edge: when_non_null,
                view: Some((EntityId::Value(*owner), EntityId::Loan(*view))),
            },
        ],
        TerminatorKind::NullableLoanBranch {
            source,
            when_null,
            when_non_null,
            view,
        } => vec![
            ordinary(when_null),
            CursorEdge {
                edge: when_non_null,
                view: Some((EntityId::Loan(*source), EntityId::Loan(*view))),
            },
        ],
        TerminatorKind::Return { .. }
        | TerminatorKind::BorrowReturn { .. }
        | TerminatorKind::RangeReturn { .. }
        | TerminatorKind::Abort
        | TerminatorKind::Unreachable => Vec::new(),
    }
}

struct CursorTransport<'a> {
    function: &'a Function,
    reachable: std::collections::BTreeSet<BlockId>,
    predecessors: std::collections::BTreeMap<BlockId, Vec<CursorEdge<'a>>>,
}

impl<'a> CursorTransport<'a> {
    fn new(function: &'a Function) -> Self {
        let mut graph = Self {
            function,
            reachable: Default::default(),
            predecessors: Default::default(),
        };
        let mut pending = vec![function.entry_block().unwrap()];
        while let Some(block) = pending.pop() {
            if graph.reachable.insert(block) {
                for incoming in cursor_edges(function.block(block).unwrap()) {
                    let edge = incoming.edge;
                    let parameters = &function.block(edge.target).unwrap().parameters;
                    assert_eq!(
                        parameters.len(),
                        edge.arguments.len() + usize::from(incoming.view.is_some())
                    );
                    if let Some((source, view)) = incoming.view {
                        assert_eq!(parameters.last(), Some(&view));
                        assert_ne!(source, view);
                        let view_type = function.entity(view).unwrap().ty;
                        assert!(matches!(
                            view_type,
                            EntityType::Loan {
                                kind: LoanKind::Shared,
                                ..
                            }
                        ));
                        assert_ne!(
                            function.entity(source).unwrap().ty.semantic_type(),
                            view_type.semantic_type()
                        );
                    }
                    graph
                        .predecessors
                        .entry(edge.target)
                        .or_default()
                        .push(incoming);
                    pending.push(edge.target);
                }
            }
        }
        graph
    }

    fn same_producer(&self, actual: EntityId, expected: EntityId) -> bool {
        use std::collections::BTreeSet;
        let function = self.function;
        let mut pending = vec![actual];
        let mut visited = BTreeSet::new();
        let mut roots = BTreeSet::new();
        while let Some(entity) = pending.pop() {
            if !visited.insert(entity) {
                continue;
            }
            let data = function.entity(entity).expect("actual transported entity");
            match data.definition {
                Definition::BlockParameter { block, index } => {
                    assert!(self.reachable.contains(&block), "reachable transport input");
                    assert_eq!(function.block(block).unwrap().parameters[index], entity);
                    if Some(block) == function.entry_block() {
                        roots.insert(entity);
                    } else {
                        let edges = self
                            .predecessors
                            .get(&block)
                            .expect("reachable column needs incoming edge");
                        assert!(!edges.is_empty());
                        for incoming in edges {
                            let edge = incoming.edge;
                            if let Some(&input) = edge.arguments.get(index) {
                                assert_eq!(function.entity(input).unwrap().ty, data.ty);
                                pending.push(input);
                            } else {
                                // The graph constructor checked this exact
                                // non-null edge's arity and final view ID.
                                assert_eq!(index, edge.arguments.len());
                                assert_eq!(incoming.view.map(|(_, view)| view), Some(entity));
                                roots.insert(entity);
                            }
                        }
                    }
                }
                Definition::InstructionResult { instruction, index } => {
                    let row = function.instruction(instruction).unwrap();
                    assert!(self.reachable.contains(&row.block), "reachable producer");
                    assert_eq!(row.results[index], entity);
                    roots.insert(entity);
                }
            }
        }
        roots == BTreeSet::from([expected])
    }
}

#[test]
fn source_cursor_rebind_reaches_real_ordinary_callee_and_rebase() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource, ssa::refine::observe_routing,
    };
    use lang_frontend::name_resolution::SymbolKind;
    let text = "package p\nclass Node(val value: Int, var next: Node?)\nclass Chain(var head: Node?)\nfun next(node: Node): borrow Node? from node = node.next\nfun walk(list: Chain): Int { var n = 0; borrow var cur = list.head; while (cur != null) { n = n + 1; cur = next(cur) }; return n }";
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/main.ko", text)
        } else {
            UnitSource::analyze("p/main.ko", text)
        }
        .expect("legal original cursor");
        unit.assert_frontend_clean();
        let walk = unit.declaration("walk", SymbolKind::Function);
        let next = unit.declaration("next", SymbolKind::Function);
        let span = unit.declaration_span(walk);
        let callee_span = unit.declaration_span(next);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(walk));
        let (program, entry) = lowered.expect("actual ordinary cursor call lowering");
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert_eq!(function.origin, Origin::Source(span));
        let transport = CursorTransport::new(function);
        let [callee] = module
            .functions
            .iter()
            .filter(|row| row.origin == Origin::Source(callee_span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual next")
        };
        assert!(
            routes.contains(&function.name) && routes.contains(&callee.name),
            "{routes:?}"
        );
        let [call] = function.instructions.iter().filter(|row|
            transport.reachable.contains(&row.block) && unit.sources().slice(row.origin.span()) == Ok("next(cur)") &&
            matches!(row.operation, Operation::BorrowCall { callee: id, .. } if id == callee.id)
        ).collect::<Vec<_>>()[..] else { panic!("one actual source BorrowCall") };
        let Operation::BorrowCall {
            ref arguments,
            source,
            ..
        } = call.operation
        else {
            unreachable!()
        };
        assert_eq!(arguments.as_slice(), [EntityId::Loan(source)]);
        let [child @ EntityId::Loan(_)] = call.results.as_slice() else {
            panic!("actual borrowed result")
        };
        let [rebase] = function
            .instructions
            .iter()
            .filter(|row| {
                transport.reachable.contains(&row.block)
                    && matches!(row.operation, Operation::SharedLoanRebase { source, .. }
                if transport.same_producer(EntityId::Loan(source), *child))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact returned loan is rebased")
        };
        let Operation::SharedLoanRebase { root, .. } = rebase.operation else {
            unreachable!()
        };
        let [formal] = function
            .block(function.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("one actual Chain borrow")
        };
        assert!(transport.same_producer(EntityId::Loan(root), *formal));
        let [end] = function
            .instructions
            .iter()
            .filter(|row| {
                transport.reachable.contains(&row.block)
                    && matches!(row.operation, Operation::BorrowEnd { loan }
                if transport.same_producer(EntityId::Loan(loan), *child))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one physical returned loan end")
        };
        assert_eq!((call.block, rebase.block), (end.block, end.block));
        let ids = &function.block(call.block).unwrap().instructions;
        let index = |id| ids.iter().position(|actual| *actual == id).unwrap();
        assert!(index(call.id) < index(rebase.id) && index(rebase.id) < index(end.id));
    }
}
