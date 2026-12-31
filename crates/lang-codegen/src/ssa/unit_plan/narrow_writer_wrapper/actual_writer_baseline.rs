//! Independent supported direct-writer control. Source receipt and actual ordinary
//! physical identities originate from one sealed analysis, but this is NOT the
//! nested wrapper case and cannot authorize it.
use super::*;
use crate::ssa::model::{
    AbortReason, CaptureSlot, CheckedArithmeticOperator, ClosureCaptureMode as SsaCaptureMode,
    ClosureCaptureOperand, EntityId, EntityType, Function, FunctionId, Instruction, LoanId,
    LoanKind as SsaLoanKind, Operation, Origin, PlaceAccess, Program, ScalarConstant, SsaTypeKind,
    TerminatorKind, ValueId,
};

#[derive(Debug)]
struct Control {
    lexical: DeclarationId,
    host: Span,
    root: UnitSymbolId,
    initializer: Span,
    writer: UnitExpressionId,
    formation: Span,
    assignment: Span,
    rhs: Span,
    print: Span,
    interpolation: Span,
    operand: Span,
    calls: Vec<Span>,
}

fn source_control(index: &Index<'_, '_, '_>, lexical: DeclarationId) -> Option<Control> {
    let names = index.view.names();
    let types = index.view.types();
    let owned = index.view.ownership();
    let decl = names.names().index().declarations().get(lexical.index())?;
    let source = decl.source_unit();
    let roster = names.names().index().source_units().get(source.index())?;
    let file = *index.parsed.get(&roster.source_id())?;
    let ast = file.ast();
    let item = ast.items().get(decl.root()).ok()?;
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                result_source: None,
                ..
            },
        ..
    } = item.payload()
    else {
        return None;
    };
    let signature = types.signatures().declaration(lexical)?.callable()?;
    let unit = types.types().builtin(BuiltinType::Unit)?;
    let int = types.types().builtin(BuiltinType::Int)?;
    let string = types.types().builtin(BuiltinType::String)?;
    if signature.target() != UnitCallableTarget::Declaration(lexical)
        || !signature.parameters().is_empty()
        || !signature.type_parameters().is_empty()
        || signature.receiver().is_some()
        || !signature.has_body()
        || signature.return_type() != unit
        || signature.result_source() != CallableResultSource::Owned
    {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [root_stmt, writer_stmt, tail @ ..] = elements.as_slice() else {
        return None;
    };
    if !(1..=2).contains(&tail.len()) {
        return None;
    }
    let variable = |statement| {
        let Statement::LocalVariable { declaration } =
            ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        Some((*kind, *name, *initializer))
    };
    let expression = |statement| {
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        Some(*expression)
    };
    let id = |expr| UnitExpressionId::new(source, expr);
    let span = |expr| Some(ast.expressions().get(expr).ok()?.span());
    let reference = |expr| {
        let node = ast.expressions().get(expr).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let [row] = names.names().references_at(source, node.span()) else {
            return None;
        };
        let UnitReferenceTarget::Symbol(symbol) = *row.target() else {
            return None;
        };
        (symbol.source_unit() == source).then_some(symbol)
    };
    let resolution = names
        .names()
        .source_units()
        .get(source.index())?
        .resolution();
    let declaration_span = |symbol: UnitSymbolId| {
        resolution
            .symbols()
            .get(symbol.symbol().index())
            .map(|s| s.span())
    };
    let literal = |expr, text: &str| {
        matches!(
            ast.expressions().get(expr).ok().map(|node| node.payload()),
            Some(Expression::Literal(LiteralKind::Integer(_)))
        ) && types.expression_type(id(expr)) == Some(int)
            && span(expr).and_then(|at| index.view.sources().slice(at).ok()) == Some(text)
    };
    let (VariableKind::Var, root_span, initializer) = variable(*root_stmt)? else {
        return None;
    };
    let (VariableKind::Val, writer_span, writer) = variable(*writer_stmt)? else {
        return None;
    };
    if !literal(initializer, "0") {
        return None;
    }
    let (root, root_type, first) = index.unique_capture(id(writer), LoanKind::Exclusive)?;
    if declaration_span(root) != Some(root_span)
        || root_type != int
        || types.symbol_type(root) != Some(int)
        || owned.closure(id(writer))?.move_owned()
        || !owned.lambda_was_entered(id(writer))
    {
        return None;
    }
    let writer_type = types.expression_type(id(writer))?;
    if !matches!(types.types().get(writer_type),Some(UnitTypeKind::Function{move_only:false,parameters,return_type}) if parameters.is_empty() && *return_type==unit)
    {
        return None;
    }
    let Expression::Lambda {
        move_span: None,
        parameters,
        body,
        ..
    } = ast.expressions().get(writer).ok()?.payload()
    else {
        return None;
    };
    if !parameters.is_empty() {
        return None;
    }
    let Statement::LambdaBody { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [assignment, print] = elements.as_slice() else {
        return None;
    };
    let assignment = expression(*assignment)?;
    let print = expression(*print)?;
    let Expression::Assignment {
        target,
        operator: AssignmentOperator::AddAssign,
        value,
        ..
    } = ast.expressions().get(assignment).ok()?.payload()
    else {
        return None;
    };
    let typed_assignment = types.assignment(id(assignment))?;
    if typed_assignment.target() != id(*target)
        || typed_assignment.value() != id(*value)
        || typed_assignment.operator() != AssignmentOperator::AddAssign
        || typed_assignment.target_type() != int
        || !typed_assignment.falls_through()
        || reference(*target) != Some(root)
        || first != span(*target)?
        || !literal(*value, "1")
    {
        return None;
    }
    let Expression::Call {
        arguments,
        type_arguments,
        ..
    } = ast.expressions().get(print).ok()?.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    if !type_arguments.is_empty()
        || argument.named_prefix.is_some()
        || argument.mode_marker.is_some()
    {
        return None;
    }
    let descriptor = types.call(id(print))?;
    let [delivery] = descriptor.arguments() else {
        return None;
    };
    if !descriptor.prints_line()
        || !matches!(descriptor.target(), UnitCallTarget::External(_))
        || descriptor.receiver().is_some()
        || descriptor.result_source() != CallableResultSource::Owned
        || descriptor.return_type() != unit
        || descriptor.aborts()
        || delivery.mode() != ParameterMode::Borrow
        || delivery.parameter_type() != string
        || delivery.argument_index() != 0
        || delivery.parameter_index() != 0
        || delivery.crosses_thread()
        || owned.call_may_dispatch(id(print)) != Some(true)
    {
        return None;
    }
    let Expression::String { parts } = ast.expressions().get(argument.value).ok()?.payload() else {
        return None;
    };
    let [
        StringPart::Interpolation {
            expression: operand,
            ..
        },
    ] = parts.as_slice()
    else {
        return None;
    };
    if reference(*operand) != Some(root)
        || types.expression_type(id(*operand)) != Some(int)
        || !index.exact_refs(root, &[span(*target)?, span(*operand)?])
    {
        return None;
    }
    let mut calls = Vec::new();
    let mut refs = Vec::new();
    let mut binding = None;
    for statement in tail {
        let call = expression(*statement)?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(call).ok()?.payload()
        else {
            return None;
        };
        let symbol = reference(*callee)?;
        let descriptor = types.call(id(call))?;
        if declaration_span(symbol) != Some(writer_span)
            || binding.is_some_and(|prior| prior != symbol)
            || types.symbol_type(symbol) != Some(writer_type)
            || !arguments.is_empty()
            || !type_arguments.is_empty()
            || descriptor.target() != UnitCallTarget::FunctionValue
            || !descriptor.arguments().is_empty()
            || descriptor.receiver().is_some()
            || descriptor.result_source() != CallableResultSource::Owned
            || descriptor.return_type() != unit
            || descriptor.aborts()
            || owned.call_may_dispatch(id(call)) != Some(true)
            || owned.callable_origin(id(*callee))?.origin()
                != UnitCallableOrigin::Lambda(id(writer))
        {
            return None;
        }
        binding = Some(symbol);
        refs.push(span(*callee)?);
        calls.push(span(call)?);
    }
    if !index.exact_refs(binding?, &refs) {
        return None;
    }
    Some(Control {
        lexical,
        host: item.span(),
        root,
        initializer: span(initializer)?,
        writer: id(writer),
        formation: span(writer)?,
        assignment: span(assignment)?,
        rhs: span(*value)?,
        print: span(print)?,
        interpolation: span(argument.value)?,
        operand: span(*operand)?,
        calls,
    })
}

fn only<T>(mut rows: impl Iterator<Item = T>, label: &str) -> T {
    let row = rows
        .next()
        .unwrap_or_else(|| panic!("missing actual {label}"));
    assert!(rows.next().is_none(), "duplicate actual {label}");
    row
}
fn row<'f>(
    f: &'f Function,
    predicate: impl Fn(&Instruction) -> bool,
    label: &str,
) -> &'f Instruction {
    only(f.instructions.iter().filter(|r| predicate(r)), label)
}
fn value(row: &Instruction) -> ValueId {
    let [EntityId::Value(value)] = row.results.as_slice() else {
        panic!("expected one actual value: {row:?}");
    };
    *value
}
fn loan(row: &Instruction) -> LoanId {
    let [EntityId::Loan(loan)] = row.results.as_slice() else {
        panic!("expected one actual loan: {row:?}");
    };
    *loan
}
fn order(f: &Function, rows: &[&Instruction]) {
    let block = f.block(rows[0].block).unwrap();
    let positions = rows
        .iter()
        .map(|row| {
            assert_eq!(row.block, block.id);
            block
                .instructions
                .iter()
                .position(|id| *id == row.id)
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        positions,
        (0..block.instructions.len()).collect::<Vec<_>>(),
        "exact physical tape in one block"
    );
}
fn transported(f: &Function, edge: &crate::ssa::model::Edge, source: EntityId) -> EntityId {
    let target = f.block(edge.target).expect("actual target");
    let actual = only(
        edge.arguments
            .iter()
            .zip(&target.parameters)
            .filter_map(|(&arg, &param)| (arg == source).then_some(param)),
        "edge transport",
    );
    assert_eq!(f.entity(actual).unwrap().ty, f.entity(source).unwrap().ty);
    actual
}

/// Copyable Int can remain the original dominating SSA value if the normal
/// emitter does not carry a redundant block parameter. The ordinary verifier
/// already accepted that use; an actual carried value must match its source.
fn transported_int(f: &Function, edge: &crate::ssa::model::Edge, source: ValueId) -> ValueId {
    let target = f.block(edge.target).expect("actual target");
    let mut matches = edge
        .arguments
        .iter()
        .zip(&target.parameters)
        .filter_map(|(&arg, &param)| (arg == EntityId::Value(source)).then_some(param));
    let candidate = match matches.next() {
        Some(EntityId::Value(value)) => value,
        Some(other) => panic!("wrong integer transport kind {other:?}"),
        None => source,
    };
    assert!(matches.next().is_none(), "duplicate integer transport");
    assert_eq!(
        f.entity(EntityId::Value(candidate)).unwrap().ty,
        f.entity(EntityId::Value(source)).unwrap().ty
    );
    candidate
}

/// Actual direct writer control: map source spans independently to host/thunk,
/// then validate the original SSA operands. No manual SSA fabrication and no
/// authority to accept a wrapper formation.
fn physical_control(
    program: &Program,
    entry: FunctionId,
    p: &Control,
    routes: &[String],
) -> (LoanId, LoanId, ValueId) {
    let module = program.module(entry.module()).expect("actual module");
    let host = module.function(entry).expect("actual entry");
    assert_eq!(host.origin, Origin::Source(p.host));
    assert!(
        routes.contains(&host.name),
        "host must use ordinary Refine: {routes:?}"
    );
    let thunk = only(
        module
            .functions
            .iter()
            .filter(|body| body.origin == Origin::Source(p.formation)),
        "source-qualified writer thunk",
    );
    assert_ne!(thunk.id, host.id);
    assert!(
        routes.contains(&thunk.name),
        "writer thunk must use Refine: {routes:?}"
    );
    assert!(host.receiver.is_none() && host.return_types.is_empty() && !host.never_returns);
    let [entry_block] = host.blocks.as_slice() else {
        panic!("direct writer host is straight-line: {:?}", host.blocks);
    };
    assert!(entry_block.parameters.is_empty());
    let initial = row(
        host,
        |r| {
            r.origin == Origin::Source(p.initializer)
                && r.operation == Operation::Constant(ScalarConstant::Integer(0))
        },
        "source initializer",
    );
    let initial_value = value(initial);
    let root_open = row(
        host,
        |r| matches!(r.operation,Operation::CaptureSlot(CaptureSlot::Open{value}) if value==initial_value),
        "same root open",
    );
    let root = loan(root_open);
    let held_row = row(
        host,
        |r| matches!(r.operation,Operation::ExclusiveRootReborrow{source} if source==root),
        "same root whole-slot reborrow",
    );
    let held = loan(held_row);
    let formation = row(
        host,
        |r| {
            r.origin == Origin::Source(p.formation)
                && matches!(r.operation, Operation::ClosureConstruct { .. })
        },
        "written writer formation",
    );
    let Operation::ClosureConstruct {
        closure,
        thunk: formed_thunk,
        ref captures,
    } = formation.operation
    else {
        unreachable!()
    };
    assert_eq!(
        formed_thunk, thunk.id,
        "thunk selected independently from actual formation"
    );
    assert_eq!(
        captures.as_slice(),
        &[ClosureCaptureOperand::Exclusive(held)]
    );
    let writer = value(formation);
    let SsaTypeKind::ConcreteClosure {
        signature,
        environment,
        captures,
        ..
    } = module.type_kind(closure).unwrap()
    else {
        panic!("concrete writer");
    };
    assert!(
        signature.parameters.is_empty() && signature.returns.is_empty() && !signature.never_returns
    );
    let [capture] = captures.as_slice() else {
        panic!("one physical capture");
    };
    assert_eq!(capture.mode, SsaCaptureMode::Exclusive);
    let int = capture.ty;
    assert_eq!(
        module.type_kind(int),
        Some(&SsaTypeKind::Integer {
            bits: 32,
            signed: true
        })
    );
    for id in [root, held] {
        assert_eq!(
            host.entity(EntityId::Loan(id)).unwrap().ty,
            EntityType::Loan {
                kind: SsaLoanKind::Exclusive,
                target: int
            }
        );
    }
    let mut host_tape = vec![initial, root_open, held_row, formation];
    for span in &p.calls {
        let invoke = row(
            host,
            |r| {
                r.origin == Origin::Source(*span)
                    && matches!(r.operation,Operation::CallableInvoke{callable,ref arguments} if callable==writer && arguments.is_empty())
            },
            "exact direct writer invocation",
        );
        host_tape.push(invoke);
    }
    assert_eq!(
        host.instructions
            .iter()
            .filter(|r| matches!(
                r.operation,
                Operation::CallableInvoke { .. } | Operation::CallableInvokeView { .. }
            ))
            .count(),
        p.calls.len()
    );
    let drop = row(
        host,
        |r| matches!(r.operation,Operation::Drop{owner} if owner==writer),
        "writer drop",
    );
    // Int is Copyable, so unlike a MoveOnly root it needs no explicit
    // capture_slot.close/load. The normal-exit verifier's release_copyable_slots
    // retires a locally opened slot only after its last derived loan ends.
    // The exact straight-line tape below proves the owner drop precedes return.
    host_tape.push(drop);
    order(host, &host_tape);
    assert_eq!(
        host.instructions
            .iter()
            .filter(|r| matches!(
                r.operation,
                Operation::CaptureSlot(CaptureSlot::Open { .. } | CaptureSlot::Close { .. })
            ))
            .count(),
        1,
        "exactly one Copyable frame slot; no fictitious close"
    );
    let root_uses = host
        .instructions
        .iter()
        .filter(|row| row.operation.entities().contains(&EntityId::Loan(root)))
        .map(|row| row.id)
        .collect::<Vec<_>>();
    assert_eq!(
        root_uses,
        [held_row.id],
        "the same root has no additional use"
    );
    let held_uses = host
        .instructions
        .iter()
        .filter(|row| row.operation.entities().contains(&EntityId::Loan(held)))
        .map(|row| row.id)
        .collect::<Vec<_>>();
    assert_eq!(
        held_uses,
        [formation.id],
        "the sole capture holds the exact reborrow"
    );
    let host_uses = host
        .instructions
        .iter()
        .filter(|r| r.operation.entities().contains(&EntityId::Value(writer)))
        .collect::<Vec<_>>();
    assert_eq!(
        host_uses.len(),
        p.calls.len() + 1,
        "no extra writer lending/escape"
    );
    assert!(
        matches!(entry_block.terminator.as_ref().unwrap().kind,TerminatorKind::Return{ref values} if values.is_empty())
    );
    let thunk_entry = thunk.blocks.first().expect("actual thunk entry");
    let [EntityId::Loan(env)] = thunk_entry.parameters.as_slice() else {
        panic!("only environment parameter");
    };
    assert_eq!(
        thunk.entity(EntityId::Loan(*env)).unwrap().ty,
        EntityType::Loan {
            kind: SsaLoanKind::Shared,
            target: *environment
        }
    );
    assert!(thunk.receiver.is_none() && thunk.return_types.is_empty() && !thunk.never_returns);
    let projection = row(
        thunk,
        |r| matches!(r.operation,Operation::CaptureSlot(CaptureSlot::Project{environment,field:0}) if environment==*env),
        "real slot projection",
    );
    let projected = loan(projection);
    let read = row(
        thunk,
        |r| {
            r.origin == Origin::Source(p.assignment)
                && matches!(r.operation,Operation::Read{source:PlaceAccess::Loan(id)} if id==projected)
        },
        "assignment current root read",
    );
    let right = row(
        thunk,
        |r| {
            r.origin == Origin::Source(p.rhs)
                && r.operation == Operation::Constant(ScalarConstant::Integer(1))
        },
        "literal RHS",
    );
    let arith = row(
        thunk,
        |r| {
            r.origin == Origin::Source(p.assignment)
                && matches!(r.operation,Operation::CheckedArithmetic{operator:CheckedArithmeticOperator::Add,left,right:rhs} if left==value(read)&&rhs==value(right))
        },
        "checked add",
    );
    order(thunk, &[projection, read, right, arith]);
    let [EntityId::Value(result), EntityId::Value(failed)] = arith.results.as_slice() else {
        panic!("checked add result and failure");
    };
    let term = thunk_entry.terminator.as_ref().unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        panic!("real checked overflow split: {term:?}");
    };
    assert_eq!(condition, failed);
    assert_eq!(term.origin, Origin::Source(p.assignment));
    let abort = thunk.block(when_true.target).unwrap();
    assert!(abort.instructions.is_empty());
    let abort_term = abort.terminator.as_ref().unwrap();
    assert_eq!(abort_term.kind, TerminatorKind::Abort);
    let abort_rhs = transported_int(thunk, when_true, value(right));
    assert_eq!(
        abort_term.abort,
        Some(AbortReason::CheckedArithmetic {
            operator: CheckedArithmeticOperator::Add,
            divisor: abort_rhs
        })
    );
    let success = thunk.block(when_false.target).unwrap();
    let EntityId::Loan(live) = transported(thunk, when_false, EntityId::Loan(projected)) else {
        panic!("normal projection transport");
    };
    let updated = transported_int(thunk, when_false, *result);
    let mutate = row(
        thunk,
        |r| {
            r.origin == Origin::Source(p.assignment)
                && matches!(r.operation,Operation::LoanMutate{loan,value} if loan==live && value==updated)
        },
        "normal root update",
    );
    let output_read = row(
        thunk,
        |r| {
            r.origin == Origin::Source(p.operand)
                && matches!(r.operation,Operation::Read{source:PlaceAccess::Loan(id)} if id==live)
        },
        "read same updated root for interpolation",
    );
    let formatted = row(
        thunk,
        |r| {
            r.origin == Origin::Source(p.operand)
                && matches!(r.operation,Operation::StringFromScalar{scalar} if scalar==value(output_read))
        },
        "actual scalar formatting",
    );
    let empty = row(
        thunk,
        |r| {
            r.origin == Origin::Source(p.interpolation)
                && matches!(&r.operation,Operation::StringLiteral{bytes,..} if bytes.is_empty())
        },
        "empty initial String accumulator",
    );
    let append = row(
        thunk,
        |r| matches!(r.operation,Operation::StringAppend{owner,fragment:EntityId::Value(part)} if owner==value(empty) && part==value(formatted)),
        "actual append",
    );
    let part_drop = row(
        thunk,
        |r| matches!(r.operation,Operation::Drop{owner} if owner==value(formatted)),
        "formatted part drop",
    );
    let place = row(
        thunk,
        |r| matches!(r.operation,Operation::RootPlace{owner} if owner==value(append)),
        "print accumulator place",
    );
    let [EntityId::Place(place_id)] = place.results.as_slice() else {
        panic!("one actual place");
    };
    let printed_loan = row(
        thunk,
        |r| matches!(r.operation,Operation::BorrowBegin{place,kind:SsaLoanKind::Shared} if place==*place_id),
        "print shared loan",
    );
    let print = row(
        thunk,
        |r| {
            r.origin == Origin::Source(p.print)
                && matches!(r.operation,Operation::PrintString{value} if value==loan(printed_loan))
        },
        "actual intrinsic PrintString",
    );
    let print_end = row(
        thunk,
        |r| matches!(r.operation,Operation::BorrowEnd{loan:id} if id==loan(printed_loan)),
        "print loan end",
    );
    let accumulator_drop = row(
        thunk,
        |r| matches!(r.operation,Operation::Drop{owner} if owner==value(append)),
        "accumulator drop",
    );
    let project_end = row(
        thunk,
        |r| matches!(r.operation,Operation::BorrowEnd{loan} if loan==live),
        "writer projection end",
    );
    let normal_tape = [
        mutate,
        output_read,
        formatted,
        empty,
        append,
        part_drop,
        place,
        printed_loan,
        print,
        print_end,
        accumulator_drop,
        project_end,
    ];
    order(thunk, &normal_tape);
    assert!(normal_tape.iter().all(|row| row.block == success.id));
    assert!(
        matches!(success.terminator.as_ref().unwrap().kind,TerminatorKind::Return{ref values} if values.is_empty())
    );
    assert_eq!(
        thunk.blocks.len(),
        3,
        "one checked split, one normal path, one abort"
    );
    assert!(
        !thunk.instructions.iter().any(|r| matches!(
            r.operation,
            Operation::DirectCall { .. }
                | Operation::BorrowCall { .. }
                | Operation::RangeCall { .. }
                | Operation::CallableInvoke { .. }
                | Operation::CallableInvokeView { .. }
                | Operation::ClosureConstruct { .. }
                | Operation::ThreadSpawn { .. }
        )),
        "writer cannot reenter any callable"
    );
    eprintln!(
        "private direct writer source root={:?} lambda={:?} host={:?} thunk={:?} root_slot={root:?} owner={writer:?} project={projected:?} normal={live:?} ingress={:?}; not wrapper authority",
        p.root, p.writer, host.id, thunk.id, p.calls
    );
    (root, held, writer)
}

/// Verify actual LLVM frame allocation, using the same emitted root identity.
fn verify_frame_lifetime(ir: &str, program: &Program, entry: FunctionId, root: LoanId) {
    let host = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let name = format!("@f{}.{}(", entry.index(), host.name);
    let defining = ir
        .lines()
        .find(|line| line.starts_with("define ") && line.contains(&name))
        .expect("actual LLVM host definition");
    let host_ir = ir
        .split_once(defining)
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0;
    let allocation = format!("%l{} = alloca i32", root.index());
    let initialization = format!("store i32 0, ptr %l{}", root.index());
    assert_eq!(
        host_ir.matches(&allocation).count(),
        1,
        "exact one entry frame root: {host_ir}"
    );
    let alloc_pos = host_ir.find(&allocation).unwrap();
    let store_pos = host_ir
        .find(&initialization)
        .expect("actual initialization of the same frame root");
    let ret_pos = host_ir
        .find("ret void")
        .expect("actual normal LLVM host return");
    assert!(alloc_pos < store_pos && store_pos < ret_pos, "{host_ir}");
}

/// Retain a mutation negative against the real emitted model, not a synthetic
/// root. Removing its last Drop leaves the owner and its loan dependencies active
/// at return, and must fail independently of the private tape oracle.
fn without_writer_drop_must_fail(
    program: &mut Program,
    entry: FunctionId,
    root: LoanId,
    held: LoanId,
    writer: ValueId,
) {
    use crate::ssa::verify::{VerifyErrorKind, VerifyLocation, verify_program};
    let host = program
        .module_mut(entry.module())
        .unwrap()
        .function_mut(entry)
        .unwrap();
    let [block] = host.blocks.as_mut_slice() else {
        panic!("one host block");
    };
    let deleted = host
        .instructions
        .pop()
        .expect("exact terminal cleanup drop");
    assert_eq!(deleted.operation, Operation::Drop { owner: writer });
    assert!(deleted.results.is_empty());
    assert_eq!(block.instructions.pop(), Some(deleted.id));
    let terminal = VerifyLocation::Terminator(block.id);
    let errors = verify_program(program).expect_err("missing writer drop fails ordinary verifier");
    assert!(
        errors.errors.iter().any(|error| error.location == terminal
            && error.kind == VerifyErrorKind::MissingOwnedExit { value: writer }),
        "{errors:?}"
    );
    for loan in [root, held] {
        assert!(
            errors.errors.iter().any(|error| error.location == terminal
                && error.kind == VerifyErrorKind::ActiveLoanAtExit { loan }),
            "{errors:?}"
        );
    }
}

#[test]
fn already_supported_direct_writer_has_real_checked_add_and_print_tape() {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::owned_compilation_unit_view,
        source::SourceMap,
        type_checking::{complete_compilation_unit_types, standard_environments},
    };
    for rooted in [false, true] {
        for count in [1, 2] {
            let text = format!(
                "fun main(): Unit {{ var n = 0; val w = {{ n += 1; println(\"${{n}}\") }}; {} }}",
                vec!["w()"; count].join("; ")
            );
            let mut sources = SourceMap::new();
            let (source, file) = parsed(&mut sources, "writer-control.ko", &text);
            let inputs = [if rooted {
                SourceUnitInput::new("root", "writer-control.ko", source, &file)
            } else {
                SourceUnitInput::memory_document(source, &file)
            }];
            let (env, types) = standard_environments();
            let (names, typed, owned) = analyze(&sources, &inputs, &env, &types);
            let final_types =
                complete_compilation_unit_types(&sources, &inputs, &names, &types, typed.types())
                    .unwrap()
                    .to_owned_receipt();
            let view =
                owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned)
                    .unwrap()
                    .with_final_types(&final_types)
                    .unwrap();
            let index = Index::new(&view).unwrap();
            let entry = only(
                names
                    .names()
                    .index()
                    .declarations()
                    .iter()
                    .filter(|decl| decl.name() == "main")
                    .map(|decl| decl.id()),
                "authored entry",
            );
            let plan = source_control(&index, entry)
                .expect("freeze the actual direct writer source control before lowering");
            assert_eq!(plan.lexical, entry);
            let (result, routes) = crate::ssa::refine::observe_routing(|| {
                crate::ssa::unit_lower::lower_owned_unit_with_entry(index.view, entry)
            });
            let (mut program, physical_entry) =
                result.expect("existing ordinary direct writer path must lower");
            // Log the actual verified artifact before diagnostic assertions.
            // This is an observation of the supported direct writer, not a
            // fabricated wrapper lowering or a permission to relax its gate.
            println!(
                "rooted={rooted} count={count} plan={plan:?} routes={routes:?} actual SSA:\n{}",
                crate::ssa::render::render_program(&program)
            );
            let (root, held, writer) = physical_control(&program, physical_entry, &plan, &routes);
            let llvm = crate::llvm::render_verified_program_with_entry(&program, physical_entry)
                .expect("actual LLVM rendering");
            verify_frame_lifetime(&llvm, &program, physical_entry, root);
            without_writer_drop_must_fail(&mut program, physical_entry, root, held, writer);
        }
    }
}
