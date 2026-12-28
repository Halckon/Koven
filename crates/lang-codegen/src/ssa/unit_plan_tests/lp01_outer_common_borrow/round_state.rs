//! Shared actual scalar/branch witnesses for the bounded loop cases.
use super::*;
use crate::ssa::{
    model::{CheckedArithmeticOperator, ComparisonOperator, ScalarConstant},
    refine_subset_tests::from_same_producer,
};
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    parser::{Expression, Item, NameMarker, VariableKind},
};

#[derive(Clone, Copy)]
struct RoundHeader {
    header: BlockId,
    body: BlockId,
    explicit: BlockId,
    natural: BlockId,
    transfer: MixedLoopTransfer,
}

// Identify the actual carried scalar column from all real header edges; a
// dominating initializer is not evidence of the current generation.
fn header_column(
    work: &Function,
    round: RoundHeader,
    initial: EntityId,
    next: EntityId,
) -> EntityId {
    let RoundHeader {
        header,
        body,
        explicit,
        natural,
        transfer,
    } = round;
    let mut incoming = Vec::new();
    let mut normal = BTreeSet::new();
    let mut preheader = None;
    for predecessor in &work.blocks {
        for edge in edges(predecessor)
            .into_iter()
            .filter(|edge| edge.target == header)
        {
            assert!(
                matches!(predecessor.terminator.as_ref().map(|term| &term.kind),
                Some(TerminatorKind::Branch(real)) if real.target == header)
            );
            if predecessor.id == natural
                || (transfer == MixedLoopTransfer::Continue && predecessor.id == explicit)
            {
                assert!(normal.insert(predecessor.id));
                assert!(reached(work, header, body, predecessor.id, None));
                incoming.push((edge, next));
            } else {
                assert!(preheader.replace(predecessor.id).is_none());
                assert!(reached(
                    work,
                    header,
                    work.entry_block().unwrap(),
                    predecessor.id,
                    None
                ));
                assert!(!reached(work, header, body, predecessor.id, None));
                incoming.push((edge, initial));
            }
        }
    }
    assert!(preheader.is_some());
    let expected = if transfer == MixedLoopTransfer::Continue {
        BTreeSet::from([explicit, natural])
    } else {
        BTreeSet::from([natural])
    };
    assert_eq!(normal, expected);
    let block = work.block(header).unwrap();
    let ty = work.entity(initial).unwrap().ty;
    assert_eq!(work.entity(next).unwrap().ty, ty);
    let [(_, column)] = block
        .parameters
        .iter()
        .enumerate()
        .filter(|(index, entity)| {
            work.entity(**entity).unwrap().ty == ty
                && incoming.iter().all(|(edge, expected)| {
                    from_same_producer(work, edge.arguments[*index], *expected)
                })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one physical scalar header column with exact incoming values")
    };
    *column
}

// Unlike producer traversal across a full loop, a current-round read stops at
// the authenticated parameter itself. It must have no other concrete source,
// and a different header column or the initializer outside the loop is false.
fn same_round_from_header(work: &Function, actual: EntityId, expected: EntityId) -> bool {
    let Some(data) = work.entity(expected) else {
        return false;
    };
    let Definition::BlockParameter { block: header, .. } = data.definition else {
        return false;
    };
    let mut todo = vec![actual];
    let mut seen = BTreeSet::new();
    let mut roots = BTreeSet::new();
    while let Some(entity) = todo.pop() {
        if !seen.insert(entity) {
            continue;
        }
        if entity == expected {
            roots.insert(entity);
        } else if let Some(data) = work.entity(entity)
            && let Definition::BlockParameter { block, index } = data.definition
            && block != header
            && Some(block) != work.entry_block()
        {
            let mut incoming = work
                .blocks
                .iter()
                .flat_map(edges)
                .filter(|edge| edge.target == block)
                .peekable();
            if incoming.peek().is_none() {
                return false;
            }
            for edge in incoming {
                let Some(&argument) = edge.arguments.get(index) else {
                    return false;
                };
                if work
                    .entity(argument)
                    .is_none_or(|argument| argument.ty != data.ty)
                {
                    return false;
                }
                todo.push(argument);
            }
        } else {
            roots.insert(entity);
        }
    }
    roots == BTreeSet::from([expected])
}

pub(super) struct SplitEdges {
    pub header: BlockId,
    pub body: BlockId,
    pub explicit: BlockId,
    pub natural: BlockId,
    pub transfer: MixedLoopTransfer,
    pub join: BlockId,
    pub guard: BlockId,
    pub moved: BlockId,
    pub wrapped: BlockId,
    pub exit: Option<BlockId>,
}

pub(super) fn assert_take_split(
    work: &Function,
    parsed: &ParsedFile,
    sources: &SourceMap,
    names: &ValidatedCompilationUnitNames,
    split: UnitExpressionId,
    SplitEdges {
        header,
        body,
        explicit,
        natural,
        transfer,
        join,
        guard,
        moved,
        wrapped,
        exit,
    }: SplitEdges,
) {
    let ast = parsed.ast();
    let split_origin = Origin::Source(ast.expressions().get(split.expression()).unwrap().span());
    // The split's authored `take` is the actual transported Boolean: its
    // initial false and per-round logical negation feed the same state.
    // Match source-specific operations (never a same-typed unrelated Boolean).
    let lang_frontend::parser::Expression::If { condition, .. } =
        ast.expressions().get(split.expression()).unwrap().payload()
    else {
        panic!("actual authored split")
    };
    assert_eq!(
        sources.slice(ast.expressions().get(*condition).unwrap().span()),
        Ok("take")
    );
    let exact_span = |text: &str| {
        let [site] = ast
            .expressions()
            .iter()
            .filter_map(|(_, node)| (sources.slice(node.span()) == Ok(text)).then_some(node.span()))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authored scalar site for {text}")
        };
        site
    };
    let initial_span = exact_span("false");
    let toggle_span = exact_span("!take");
    let [toggle_site] = ast
        .expressions()
        .iter()
        .filter(|(_, row)| row.span() == toggle_span)
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual toggle source")
    };
    let Expression::Prefix {
        operand: toggle_operand,
        ..
    } = toggle_site.1.payload()
    else {
        panic!("actual authored !take")
    };
    let source = split.source_unit();
    let actual_symbol = |node: lang_frontend::ast::ExpressionId| {
        let node = ast.expressions().get(node).unwrap();
        assert!(matches!(node.payload(), Expression::Name));
        let [reference] = names.names().references_at(source, node.span()) else {
            panic!("one actual name reference")
        };
        let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
            panic!("actual scope-qualified symbol")
        };
        *symbol
    };
    let take = actual_symbol(*condition);
    assert_eq!(take, actual_symbol(*toggle_operand));
    let [initial_marker] = ast
        .items()
        .iter()
        .filter_map(|(_, row)| {
            let Item::Variable {
                kind: VariableKind::Var,
                name: NameMarker::Present(marker),
                initializer,
                ..
            } = row.payload()
            else {
                return None;
            };
            (sources.slice(*marker) == Ok("take")
                && ast.expressions().get(*initializer).ok()?.span() == initial_span)
                .then_some(*marker)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one source-authenticated var take = false")
    };
    let symbol = &names.names().source_units()[source.index()]
        .resolution()
        .symbols()[take.symbol().index()];
    assert_eq!(take.source_unit(), source);
    assert_eq!(symbol.id(), take.symbol());
    assert_eq!(symbol.span(), initial_marker);
    let [assigned] = ast
        .expressions()
        .iter()
        .filter_map(|(_, row)| {
            let Expression::Assignment { target, value, .. } = row.payload() else {
                return None;
            };
            (*value == toggle_site.0 && sources.slice(row.span()) == Ok("take = !take"))
                .then_some(*target)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one assignment of actual !take result")
    };
    assert_eq!(actual_symbol(assigned), take);
    let [initial] = work
        .instructions
        .iter()
        .filter(|i| {
            i.origin == Origin::Source(initial_span)
                && matches!(i.operation, Operation::Constant(_))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored initial Boolean")
    };
    assert_eq!(
        initial.operation,
        Operation::Constant(ScalarConstant::Boolean(false))
    );
    let [initial_value] = initial.results.as_slice() else {
        panic!("one initial value")
    };
    let [toggle] = work
        .instructions
        .iter()
        .filter(|i| {
            i.origin == Origin::Source(toggle_span)
                && matches!(i.operation, Operation::BooleanNot { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored logical negation")
    };
    let [next_value] = toggle.results.as_slice() else {
        panic!("one next Boolean")
    };
    let column = header_column(
        work,
        RoundHeader {
            header,
            body,
            explicit,
            natural,
            transfer,
        },
        *initial_value,
        *next_value,
    );
    let toggle_reads_current = |row: &Instruction| {
        matches!(row.operation, Operation::BooleanNot{operand}
        if same_round_from_header(work, EntityId::Value(operand), column))
    };
    assert!(
        toggle_reads_current(toggle),
        "toggle reads the current Boolean header column"
    );
    let EntityId::Value(initial_false) = *initial_value else {
        panic!("actual initial false")
    };
    let mut constant_toggle = (*toggle).clone();
    constant_toggle.operation = Operation::BooleanNot {
        operand: initial_false,
    };
    assert!(!toggle_reads_current(&constant_toggle));
    let [split_branch] = work
        .blocks
        .iter()
        .filter_map(|b| {
            let term = b.terminator.as_ref()?;
            let TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } = &term.kind
            else {
                return None;
            };
            (term.origin == split_origin).then_some((
                b.id,
                *condition,
                when_true.target,
                when_false.target,
            ))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source-qualified split branch consuming take")
    };
    let (split_block, actual_take, consumed, retained) = split_branch;
    let term = &work
        .block(split_block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap()
        .kind;
    let split_reads_current = |term: &TerminatorKind| {
        matches!(term, TerminatorKind::Conditional { condition, .. }
        if same_round_from_header(work, EntityId::Value(*condition), column))
    };
    assert!(
        split_reads_current(term),
        "actual split reads current Boolean header column"
    );
    assert!(same_round_from_header(
        work,
        EntityId::Value(actual_take),
        column
    ));
    let mut constant_split = term.clone();
    let TerminatorKind::Conditional { condition, .. } = &mut constant_split else {
        unreachable!()
    };
    *condition = initial_false;
    assert!(!split_reads_current(&constant_split));
    assert!(reached(work, header, body, split_block, Some(join)));
    assert!(reached(work, header, join, toggle.block, exit));
    assert!(!reached(work, header, body, toggle.block, Some(join)));
    assert!(reached(work, header, toggle.block, guard, exit));
    let valid_polarity = |consumed, retained| {
        reached(work, header, consumed, moved, Some(join))
            && !reached(work, header, consumed, wrapped, Some(join))
            && reached(work, header, retained, wrapped, Some(join))
            && !reached(work, header, retained, moved, Some(join))
    };
    assert!(valid_polarity(consumed, retained));
    // Oracle mutation: swap the observed actual split edges, not source labels.
    assert!(!valid_polarity(retained, consumed));
}

fn unique_constant(work: &Function, span: lang_frontend::source::Span, expected: i128) -> EntityId {
    let [row] = work
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(span)
                && row.operation == Operation::Constant(ScalarConstant::Integer(expected))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique source-authenticated literal {expected}")
    };
    let [value @ EntityId::Value(_)] = row.results.as_slice() else {
        panic!("one literal")
    };
    *value
}

pub(super) fn assert_round_i(
    work: &Function,
    parsed: &ParsedFile,
    sources: &SourceMap,
    names: &ValidatedCompilationUnitNames,
    [condition, guard]: [UnitExpressionId; 2],
    [header, explicit, natural]: [BlockId; 3],
    transfer: MixedLoopTransfer,
) {
    let ast = parsed.ast();
    assert_eq!(condition.source_unit(), guard.source_unit());
    let source = condition.source_unit();
    let span = |expr: lang_frontend::ast::ExpressionId| ast.expressions().get(expr).unwrap().span();
    let symbol_at = |expr| {
        let row = ast.expressions().get(expr).unwrap();
        assert!(matches!(row.payload(), Expression::Name));
        assert_eq!(sources.slice(row.span()), Ok("i"));
        let [reference] = names.names().references_at(source, row.span()) else {
            panic!("actual i reference")
        };
        let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
            panic!("actual i symbol")
        };
        *symbol
    };
    let binary = |id| {
        let Expression::Binary { left, right, .. } = ast.expressions().get(id).unwrap().payload()
        else {
            panic!("actual scalar binary")
        };
        (*left, *right)
    };
    let (header_left, header_right) = binary(condition.expression());
    let (guard_left, guard_right) = binary(guard.expression());
    let i = symbol_at(header_left);
    assert_eq!(symbol_at(guard_left), i);
    let [initial_site] = ast
        .items()
        .iter()
        .filter_map(|(_, row)| {
            let Item::Variable {
                kind: VariableKind::Var,
                name: NameMarker::Present(marker),
                initializer,
                ..
            } = row.payload()
            else {
                return None;
            };
            (sources.slice(*marker) == Ok("i") && sources.slice(span(*initializer)) == Ok("0"))
                .then_some((*marker, *initializer))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored var i = 0")
    };
    let row = &names.names().source_units()[source.index()]
        .resolution()
        .symbols()[i.symbol().index()];
    assert_eq!(i.source_unit(), source);
    assert_eq!(row.span(), initial_site.0);
    assert_eq!(row.id(), i.symbol());
    let initial = unique_constant(work, span(initial_site.1), 0);
    let [assignment] = ast
        .expressions()
        .iter()
        .filter_map(|(_, row)| {
            let Expression::Assignment { target, value, .. } = row.payload() else {
                return None;
            };
            (sources.slice(row.span()) == Ok("i = i + 1")).then_some((*target, *value))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored increment assignment")
    };
    assert_eq!(symbol_at(assignment.0), i);
    let (add_left, add_right) = binary(assignment.1);
    assert_eq!(symbol_at(add_left), i);
    let one = unique_constant(work, span(add_right), 1);
    let [add] = work
        .instructions
        .iter()
        .filter(|row| {
            row.origin == Origin::Source(span(assignment.1))
                && matches!(row.operation, Operation::CheckedArithmetic { .. })
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual checked increment")
    };
    let Operation::CheckedArithmetic {
        operator: CheckedArithmeticOperator::Add,
        left,
        right,
    } = add.operation
    else {
        panic!("actual checked Add")
    };
    assert!(from_same_producer(work, EntityId::Value(right), one));
    let [updated @ EntityId::Value(_), EntityId::Value(_)] = add.results.as_slice() else {
        panic!("actual increment value and failure")
    };
    let compare = |site| {
        let [row] = work
            .instructions
            .iter()
            .filter(|row| {
                row.origin == Origin::Source(span(site))
                    && matches!(row.operation, Operation::Compare { .. })
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique authored comparison")
        };
        row
    };
    let header_compare = compare(condition.expression());
    let Operation::Compare {
        operator: ComparisonOperator::LessThan,
        left: counter,
        right: bound,
    } = header_compare.operation
    else {
        panic!("actual i < 4")
    };
    assert!(from_same_producer(
        work,
        EntityId::Value(bound),
        unique_constant(work, span(header_right), 4)
    ));
    let counter = EntityId::Value(counter);
    assert_eq!(header_compare.block, header);
    let [EntityId::Value(header_result)] = header_compare.results.as_slice() else {
        panic!("one header condition")
    };
    let TerminatorKind::Conditional {
        condition,
        when_true,
        ..
    } = &work
        .block(header)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap()
        .kind
    else {
        panic!("actual header branch")
    };
    assert_eq!(condition, header_result);
    let body = when_true.target;
    let current = header_column(
        work,
        RoundHeader {
            header,
            body,
            explicit,
            natural,
            transfer,
        },
        initial,
        *updated,
    );
    assert!(same_round_from_header(work, counter, current));
    let increment_reads_current = |row: &Instruction| {
        matches!(row.operation,
        Operation::CheckedArithmetic { operator: CheckedArithmeticOperator::Add, left, .. }
        if same_round_from_header(work, EntityId::Value(left), current))
    };
    assert!(
        increment_reads_current(add),
        "increment reads actual current Int header value"
    );
    assert!(same_round_from_header(work, EntityId::Value(left), current));
    let mut constant_add = (*add).clone();
    let EntityId::Value(initial_zero) = initial else {
        unreachable!()
    };
    let Operation::CheckedArithmetic { left, .. } = &mut constant_add.operation else {
        unreachable!()
    };
    *left = initial_zero;
    assert!(!increment_reads_current(&constant_add));
    let actual_guard = compare(guard.expression());
    let three = unique_constant(work, span(guard_right), 3);
    let guard_reads_update = |row: &Instruction| {
        matches!(row.operation, Operation::Compare { operator: ComparisonOperator::Equal, left, right }
            if from_same_producer(work, EntityId::Value(left), *updated)
                && from_same_producer(work, EntityId::Value(right), three))
    };
    assert!(
        guard_reads_update(actual_guard),
        "guard reads this iteration's actual increment, not previous header/scalar"
    );
    let mut wrong_left = (*actual_guard).clone();
    let Operation::Compare { left, right, .. } = &mut wrong_left.operation else {
        unreachable!()
    };
    assert_eq!(
        work.entity(EntityId::Value(*left)).unwrap().ty,
        work.entity(EntityId::Value(*right)).unwrap().ty
    );
    *left = *right; // same Int literal producer, wrong actual round
    assert!(!guard_reads_update(&wrong_left));
    let Operation::Compare { left, .. } = &mut wrong_left.operation else {
        unreachable!()
    };
    let EntityId::Value(previous) = counter else {
        unreachable!()
    };
    assert_eq!(
        work.entity(EntityId::Value(*left)).unwrap().ty,
        work.entity(counter).unwrap().ty
    );
    *left = previous; // stale same-typed actual pre-increment round
    assert!(!guard_reads_update(&wrong_left));
}
