//! Strict, opt-in SPEC-1433 acceptance of the exact original source. The
//! independent runtime CLI oracle checks actual hit/miss behavior; this test
//! authenticates both physical arms for every possible Map result.
use super::{SymbolKind, UnitSource, observe, original_source};
use crate::ssa::{
    model::{
        BlockId, ClosureCaptureOperand, EntityId, EntityType, Function, InstructionId, LoanKind,
        Operation, PlaceAccess, ScalarConstant, TerminatorKind,
    },
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{ClosureCaptureEffect, ClosureCaptureMode, UnitClosureCaptureSource},
    parser::{Expression, Item, NameMarker, Statement, VariableKind},
    source::Span,
    type_checking::{BuiltinType, ParameterMode, UnitExpressionId, UnitTypeKind},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Proof {
    MapIncoming,
    MapChild,
    Root(usize),
    Flag,
    Holder(usize),
    Key(usize),
    Result(usize, bool), // true means NOT of the actual result
    Text(usize),
}

#[derive(Clone)]
struct Source {
    lambda: [Span; 2],
    key: [Span; 3],
    call: [Span; 3],
    text: [Span; 3],
    output: [Span; 5],
}

#[derive(Clone, Default)]
struct Path {
    visited: BTreeSet<BlockId>,
    values: BTreeMap<EntityId, Proof>,
    formed: [bool; 2],
    holder_drops: [bool; 2],
    // Actual capture loans (and any transported columns), distinct from
    // independent subsequent RootPlace/Shared loans on the same source.
    captures: [BTreeSet<EntityId>; 2],
    root_drops: [bool; 2],
    arm: Option<usize>,
    sites: usize,
    results: [Option<bool>; 3],
    outputs: [bool; 5],
    map_live: BTreeSet<EntityId>,
    key_live: BTreeSet<EntityId>,
    action_live: BTreeSet<EntityId>,
    used_actions: BTreeSet<EntityId>,
}

struct Acceptance {
    flag: BlockId,
    first_action_end: InstructionId,
    first_capture: crate::ssa::model::LoanId,
    first_key: InstructionId,
    first_map: InstructionId,
    next_action: crate::ssa::model::LoanId,
}

fn shared(function: &Function, entity: EntityId) -> bool {
    function.entity(entity).is_some_and(|data| {
        matches!(
            data.ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        )
    })
}

fn oracle(function: &Function, src: &Source) -> Result<Acceptance, &'static str> {
    let entry = function.entry_block().ok_or("entry")?;
    let [
        table @ EntityId::Loan(_),
        left @ EntityId::Value(_),
        right @ EntityId::Value(_),
        flag @ EntityId::Loan(_),
    ] = function
        .block(entry)
        .ok_or("entry block")?
        .parameters
        .as_slice()
    else {
        return Err("actual four formals");
    };
    if !shared(function, *table) || !shared(function, *flag) {
        return Err("incoming Shared formal");
    }
    let initial = Path {
        values: BTreeMap::from([
            (*table, Proof::MapIncoming),
            (*left, Proof::Root(0)),
            (*right, Proof::Root(1)),
            (*flag, Proof::Flag),
        ]),
        ..Path::default()
    };
    let mut work = vec![(entry, initial)];
    let mut flags = BTreeSet::new();
    let mut maps = [BTreeSet::new(), BTreeSet::new(), BTreeSet::new()];
    let mut placements = BTreeMap::<(usize, usize), BTreeSet<InstructionId>>::new();
    let mut closures = [BTreeSet::new(), BTreeSet::new()];
    let mut key_producers = BTreeSet::new();
    let mut action_ends = BTreeMap::<(usize, usize), BTreeSet<InstructionId>>::new();
    let mut common_tail = BTreeMap::<BlockId, BTreeSet<usize>>::new();
    let mut exits = BTreeSet::new();
    let mut exit_count = 0;
    while let Some((id, mut path)) = work.pop() {
        if !path.visited.insert(id) {
            return Err("unexpected cycle");
        }
        if let Some(arm) = path.arm
            && path.sites == 3
            && path.holder_drops == [true, true]
            && path.root_drops == [false, false]
            && !path.outputs[3]
            && !path.outputs[4]
            && path.map_live.is_empty()
            && path.key_live.is_empty()
            && path.action_live.is_empty()
            && path.results.iter().all(Option::is_some)
        {
            common_tail.entry(id).or_default().insert(arm);
        }
        let block = function.block(id).ok_or("block")?;
        for &instruction in &block.instructions {
            let row = function.instruction(instruction).ok_or("instruction")?;
            let span = row.origin.span();
            match &row.operation {
                Operation::ClosureConstruct {
                    closure,
                    thunk,
                    captures,
                } => {
                    let Some(index) = src.lambda.iter().position(|s| *s == span) else {
                        return Err("unknown formation");
                    };
                    let [ClosureCaptureOperand::Shared(loan)] = captures.as_slice() else {
                        return Err("actual shared capture");
                    };
                    let [owner @ EntityId::Value(_)] = row.results.as_slice() else {
                        return Err("actual concrete holder");
                    };
                    if path.arm.is_some()
                        || path.formed[index]
                        || !shared(function, EntityId::Loan(*loan))
                        || path.values.get(&EntityId::Loan(*loan)) != Some(&Proof::Root(index))
                    {
                        return Err("formation/capture identity");
                    }
                    path.formed[index] = true;
                    path.captures[index].insert(EntityId::Loan(*loan));
                    closures[index].insert((instruction, *closure, *thunk, *loan));
                    path.values.insert(*owner, Proof::Holder(index));
                }
                Operation::Constant(ScalarConstant::Integer(value)) => {
                    if let Some(index) = src.key.iter().position(|s| *s == span) {
                        let [entity @ EntityId::Value(_)] = row.results.as_slice() else {
                            return Err("actual key value");
                        };
                        if *value != index as i128 {
                            return Err("wrong authored key");
                        }
                        path.values.insert(*entity, Proof::Key(index));
                        key_producers.insert(instruction);
                    }
                }
                Operation::StringLiteral { bytes, .. } => {
                    if let Some(index) = src.text.iter().position(|s| *s == span) {
                        let [entity @ EntityId::Value(_)] = row.results.as_slice() else {
                            return Err("actual output owner");
                        };
                        if bytes.as_slice() != [b"hit".as_slice(), b"miss", b"last"][index] {
                            return Err("wrong authored literal output");
                        }
                        path.values.insert(*entity, Proof::Text(index));
                    }
                }
                Operation::MapWithValue {
                    source,
                    key,
                    action,
                } => {
                    let arm = path.arm.ok_or("Map before source split")?;
                    let index = path.sites;
                    let action = EntityId::Loan(*action);
                    let receiver = EntityId::Loan(*source);
                    if index >= 3
                        || src.call[index] != span
                        || path.holder_drops[arm]
                        || !path.holder_drops[1 - arm]
                        || path.root_drops != [false, false]
                        || !path.map_live.is_empty()
                        || !path.key_live.is_empty()
                        || !path.action_live.is_empty()
                        || (index > 0 && path.results[index - 1].is_none())
                        || !matches!(
                            path.values.get(&receiver),
                            Some(Proof::MapIncoming | Proof::MapChild)
                        )
                        || !shared(function, receiver)
                        || !shared(function, *key)
                        || path.values.get(key) != Some(&Proof::Key(index))
                        || !shared(function, action)
                        || path.values.get(&action) != Some(&Proof::Holder(arm))
                        || action == *key
                        || !path.used_actions.insert(action)
                    {
                        return Err("wrong Map source, key, holder or cleanup boundary");
                    }
                    let [result @ EntityId::Value(_)] = row.results.as_slice() else {
                        return Err("actual Boolean result");
                    };
                    maps[index].insert(instruction);
                    placements
                        .entry((arm, index))
                        .or_default()
                        .insert(instruction);
                    if path.values.get(&receiver) == Some(&Proof::MapChild) {
                        path.map_live.insert(receiver);
                    }
                    path.key_live.insert(*key);
                    path.action_live.insert(action);
                    path.values.insert(*result, Proof::Result(index, false));
                    path.sites += 1;
                }
                Operation::BorrowEnd { loan } => {
                    let loan = EntityId::Loan(*loan);
                    if path.captures.iter().enumerate().any(|(index, captures)| {
                        captures.contains(&loan) && !path.holder_drops[index]
                    }) {
                        return Err("capture loan ended while holder live");
                    }
                    match path.values.get(&loan) {
                        Some(Proof::MapIncoming) => return Err("ended imported Map loan"),
                        Some(Proof::MapChild) => {
                            if !path.map_live.contains(&loan) {
                                return Err("unpaired receiver child end");
                            }
                            path.map_live.clear();
                        }
                        Some(Proof::Key(_)) if !path.key_live.is_empty() => {
                            if !path.key_live.contains(&loan) {
                                return Err("wrong key end");
                            }
                            path.key_live.clear();
                        }
                        Some(Proof::Holder(_)) if !path.action_live.is_empty() => {
                            if !path.action_live.contains(&loan) {
                                return Err("wrong action end");
                            }
                            path.action_live.clear();
                            let arm = path.arm.ok_or("action end before split")?;
                            action_ends
                                .entry((arm, path.sites - 1))
                                .or_default()
                                .insert(instruction);
                        }
                        Some(Proof::Key(_) | Proof::Holder(_)) => {
                            return Err("unpaired key/action end");
                        }
                        _ => {}
                    }
                    path.values.remove(&loan);
                }
                Operation::Drop { owner } => match path.values.get(&EntityId::Value(*owner)) {
                    Some(&Proof::Holder(index)) => {
                        let arm = path.arm.ok_or("holder retired before split")?;
                        let sites = if index == arm { 3 } else { 0 };
                        if path.sites != sites
                            || path.holder_drops[index]
                            || path.root_drops != [false, false]
                            || !path.map_live.is_empty()
                            || !path.key_live.is_empty()
                            || !path.action_live.is_empty()
                        {
                            return Err("wrong holder retirement");
                        }
                        path.holder_drops[index] = true;
                    }
                    Some(&Proof::Root(index)) => {
                        if path.holder_drops != [true, true]
                            || !path.outputs[3 + index]
                            || path.root_drops[index]
                        {
                            return Err("early or repeated captured-root retirement");
                        }
                        path.root_drops[index] = true;
                    }
                    _ => {}
                },
                Operation::PrintString { value } => {
                    let Some(index) = src.output.iter().position(|s| *s == span) else {
                        return Err("unknown physical output");
                    };
                    let proof = if index < 3 {
                        Proof::Text(index)
                    } else {
                        Proof::Root(index - 3)
                    };
                    if !shared(function, EntityId::Loan(*value))
                        || path.values.get(&EntityId::Loan(*value)) != Some(&proof)
                    {
                        return Err("wrong output source");
                    }
                    record_print(&mut path, index)?;
                }
                Operation::PrintLiteral { bytes } => {
                    let Some(index) = src.output[..3].iter().position(|s| *s == span) else {
                        return Err("unknown literal output");
                    };
                    if bytes.as_slice() != [b"hit\n".as_slice(), b"miss\n", b"last\n"][index] {
                        return Err("wrong literal output");
                    }
                    record_print(&mut path, index)?;
                }
                Operation::DirectCall { .. }
                | Operation::StdoutWrite { .. }
                | Operation::StderrWrite { .. }
                | Operation::CallableInvoke { .. }
                | Operation::CallableInvokeView { .. } => {
                    return Err("extra output or callback dispatch");
                }
                _ => {}
            }
            // Only actual transport operations propagate a value's identity.
            // In particular, no rule grants a matching type the same origin.
            let operand = match row.operation {
                Operation::RootPlace { owner } => Some((EntityId::Value(owner), false)),
                Operation::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                } => Some((EntityId::Place(place), false)),
                Operation::SharedReborrow { source } => Some((EntityId::Loan(source), false)),
                Operation::Read {
                    source: PlaceAccess::Place(place),
                } => Some((EntityId::Place(place), false)),
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                } => Some((EntityId::Loan(loan), false)),
                Operation::Copy { source } => Some((EntityId::Value(source), false)),
                Operation::BooleanNot { operand } => Some((EntityId::Value(operand), true)),
                _ => None,
            };
            if let Some((operand, negate)) = operand
                && let Some(mut proof) = path.values.get(&operand).copied()
            {
                let [value] = row.results.as_slice() else {
                    return Err("transport output");
                };
                if matches!(row.operation, Operation::SharedReborrow { .. }) {
                    match proof {
                        Proof::MapIncoming => proof = Proof::MapChild,
                        Proof::MapChild => return Err("unresolved nested Map receiver reborrow"),
                        _ => {}
                    }
                }
                if negate {
                    let Proof::Result(index, inverted) = proof else {
                        return Err("unknown logical negation");
                    };
                    proof = Proof::Result(index, !inverted);
                }
                path.values.insert(*value, proof);
            }
        }
        let term = block.terminator.as_ref().ok_or("terminator")?;
        if term.abort.is_some() {
            return Err("unexpected abort");
        }
        let mut push =
            |edge: &crate::ssa::model::Edge, arm: Option<usize>, result: Option<(usize, bool)>| {
                let target = function.block(edge.target).ok_or("target")?;
                if edge.arguments.len() != target.parameters.len() {
                    return Err("edge arity");
                }
                let mut next = path.clone();
                if let Some(arm) = arm {
                    if next.arm.replace(arm).is_some() {
                        return Err("duplicate flag split");
                    }
                }
                if let Some((site, value)) = result {
                    if next.results[site].replace(value).is_some() {
                        return Err("duplicate result split");
                    }
                }
                for (&argument, &formal) in edge.arguments.iter().zip(&target.parameters) {
                    if let Some(proof) = path.values.get(&argument) {
                        next.values.insert(formal, *proof);
                    }
                    for index in 0..2 {
                        if path.captures[index].contains(&argument) {
                            next.captures[index].insert(formal);
                        }
                    }
                    if path.map_live.contains(&argument) {
                        next.map_live.insert(formal);
                    }
                    if path.key_live.contains(&argument) {
                        next.key_live.insert(formal);
                    }
                    if path.action_live.contains(&argument) {
                        next.action_live.insert(formal);
                    }
                }
                work.push((target.id, next));
                Ok(())
            };
        match &term.kind {
            TerminatorKind::Branch(edge) => push(edge, None, None)?,
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => match path.values.get(&EntityId::Value(*condition)) {
                Some(Proof::Flag) if path.formed == [true, true] && path.sites == 0 => {
                    flags.insert(id);
                    push(when_true, Some(0), None)?;
                    push(when_false, Some(1), None)?;
                }
                Some(&Proof::Result(site, inverted))
                    if path.sites == site + 1
                        && path.map_live.is_empty()
                        && path.key_live.is_empty()
                        && path.action_live.is_empty() =>
                {
                    push(when_true, None, Some((site, !inverted)))?;
                    push(when_false, None, Some((site, inverted)))?;
                }
                _ => return Err("unknown predicate or early result split"),
            },
            TerminatorKind::Return { values } => {
                let arm = path.arm.ok_or("missing flag")?;
                let [Some(a), Some(b), Some(c)] = path.results else {
                    return Err("missing result predicates");
                };
                if !values.is_empty()
                    || path.sites != 3
                    || path.holder_drops != [true, true]
                    || path.root_drops != [true, true]
                    || path.outputs != [a, !b, c, true, true]
                    || !path.map_live.is_empty()
                    || !path.key_live.is_empty()
                    || !path.action_live.is_empty()
                {
                    return Err("wrong cleanup/output on actual exit");
                }
                exits.insert((arm, [a, b, c]));
                exit_count += 1;
            }
            _ => return Err("unexpected exit"),
        }
    }
    if exits.len() != 16
        || exit_count != 16
        || !common_tail.values().any(|arms| arms.len() == 2)
        || maps.iter().any(|sites| sites.len() != 2)
        || placements.len() != 6
        || placements.values().any(|sites| sites.len() != 1)
        || closures.iter().any(|forms| forms.len() != 1)
    {
        return Err("missing authenticated physical arm/site/common tail");
    }
    let [left] = closures[0].iter().copied().collect::<Vec<_>>()[..] else {
        return Err("left formation");
    };
    let [right] = closures[1].iter().copied().collect::<Vec<_>>()[..] else {
        return Err("right formation");
    };
    if left.1 == right.1
        || left.2 == right.2
        || function
            .instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::MapWithValue { .. }))
            .count()
            != 6
    {
        return Err("distinct concrete owners and six physical calls");
    }
    let [flag] = flags.into_iter().collect::<Vec<_>>()[..] else {
        return Err("one actual flag split");
    };
    let first_map = *placements
        .get(&(0, 0))
        .and_then(|sites| sites.first())
        .ok_or("first Map")?;
    let next_map = *placements
        .get(&(0, 1))
        .and_then(|sites| sites.first())
        .ok_or("next Map")?;
    let Operation::MapWithValue {
        action: next_action,
        ..
    } = function
        .instruction(next_map)
        .ok_or("next actual Map")?
        .operation
    else {
        return Err("actual next Map operation");
    };
    Ok(Acceptance {
        flag,
        first_map,
        next_action,
        first_action_end: {
            let [end] = action_ends
                .get(&(0, 0))
                .ok_or("actual first selected action end")?
                .iter()
                .copied()
                .collect::<Vec<_>>()[..]
            else {
                return Err("unique first selected action end");
            };
            end
        },
        first_capture: left.3,
        first_key: *key_producers.first().ok_or("actual key")?,
    })
}

fn record_print(path: &mut Path, index: usize) -> Result<(), &'static str> {
    if path.outputs[index] {
        return Err("repeated output");
    }
    if index < 3 {
        if path.sites != index + 1
            || !path.map_live.is_empty()
            || !path.key_live.is_empty()
            || !path.action_live.is_empty()
            || path.results[index] != Some(index != 1)
        {
            return Err("wrong result output polarity");
        }
    } else if path.sites != 3
        || path.holder_drops != [true, true]
        || path.root_drops[index - 3]
        || (index == 4 && !path.outputs[3])
    {
        return Err("wrong common tail output");
    }
    path.outputs[index] = true;
    Ok(())
}

#[test]
#[ignore = "SPEC-1433 strict physical acceptance; pending actual ownership receipt and Refine implementation"]
fn original_prebound_map_choice_authenticates_three_physical_calls_per_arm() {
    let source = original_source();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("cb-prebound-map.ko", source)
        } else {
            UnitSource::analyze("cb-prebound-map.ko", source)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let visit = unit.declaration("visit", SymbolKind::Function);
        let main = unit.declaration("main", SymbolKind::Function);
        let scope = unit.declaration_span(visit);
        let decl = &unit.names().names().index().declarations()[visit.index()];
        let source_unit = decl.source_unit();
        assert_eq!(unit.sources().source_text(scope.source_id()), Ok(source));
        let typed = unit.types();
        let signature = typed
            .signatures()
            .declaration(visit)
            .unwrap()
            .callable()
            .unwrap();
        let [table, left, right, flag] = signature.parameters() else {
            panic!("four authored formals")
        };
        assert_eq!(
            [table.mode(), left.mode(), right.mode(), flag.mode()],
            [
                ParameterMode::Borrow,
                ParameterMode::Value,
                ParameterMode::Value,
                ParameterMode::Borrow
            ]
        );
        let table = table.symbol().unwrap();
        let roots = [left.symbol().unwrap(), right.symbol().unwrap()];
        let flag = flag.symbol().unwrap();
        let boolean = typed.types().builtin(BuiltinType::Boolean).unwrap();
        let string = typed.types().builtin(BuiltinType::String).unwrap();
        let int = typed.types().builtin(BuiltinType::Int).unwrap();
        let unit_ty = typed.types().builtin(BuiltinType::Unit).unwrap();
        assert_eq!(typed.symbol_type(flag), Some(boolean));
        assert!(
            roots
                .iter()
                .all(|&root| typed.symbol_type(root) == Some(string))
        );
        let ast = unit.parsed().ast().expressions();
        let within = |span: Span| {
            span.source_id() == scope.source_id()
                && span.start() >= scope.start()
                && span.end() <= scope.end()
        };
        let reference = |expr: UnitExpressionId| {
            let node = ast.get(expr.expression()).unwrap();
            let [row] = unit.names().names().references_at(source_unit, node.span()) else {
                panic!("actual source symbol");
            };
            let UnitReferenceTarget::Symbol(symbol) = row.target() else {
                panic!("source binding")
            };
            *symbol
        };
        let mut maps = typed
            .map_with_values()
            .iter()
            .filter(|row| {
                row.expression().source_unit() == source_unit
                    && within(ast.get(row.expression().expression()).unwrap().span())
            })
            .collect::<Vec<_>>();
        maps.sort_by_key(|row| {
            ast.get(row.expression().expression())
                .unwrap()
                .span()
                .start()
        });
        let [first, second, third] = maps.as_slice() else {
            panic!("three authored Map sites")
        };
        let maps = [*first, *second, *third];
        let selected = reference(maps[0].action());
        assert_ne!(selected, table);
        let span = |id: UnitExpressionId| {
            assert_eq!(id.source_unit(), source_unit);
            let span = ast.get(id.expression()).unwrap().span();
            assert!(within(span));
            span
        };
        for (index, row) in maps.iter().enumerate() {
            assert_eq!(reference(row.receiver()), table);
            assert_eq!(reference(row.action()), selected);
            assert_eq!(row.key_type(), int);
            assert_eq!(row.value_type(), string);
            assert_eq!(typed.expression_type(row.key()), Some(int));
            assert_eq!(typed.expression_type(row.action()), Some(row.action_type()));
            assert_eq!(typed.expression_type(row.expression()), Some(boolean));
            let Some(UnitTypeKind::Function {
                parameters,
                return_type,
                ..
            }) = typed.types().get(row.action_type())
            else {
                panic!("actual callback signature")
            };
            let [formal] = parameters.as_slice() else {
                panic!("one mapped callback formal")
            };
            assert_eq!(formal.ty(), string);
            assert_eq!(formal.mode(), ParameterMode::Borrow);
            assert_eq!(*return_type, unit_ty);
            assert_eq!(
                unit.sources().slice(span(row.key())).unwrap(),
                index.to_string()
            );
        }
        let key = maps.map(|row| span(row.key()));
        let call = maps.map(|row| span(row.expression()));
        let owned = unit.ownership();
        let lambda = roots.map(|root| {
            let [capture] = owned
                .captures()
                .iter()
                .filter(|row| {
                    row.lambda().source_unit() == source_unit
                        && within(row.reference_span())
                        && row.source() == UnitClosureCaptureSource::Symbol(root)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual sole capture of root")
            };
            assert_eq!(capture.mode(), ClosureCaptureMode::Shared);
            assert_eq!(capture.effect(), ClosureCaptureEffect::Borrow);
            span(capture.lambda())
        });
        assert_ne!(lambda[0], lambda[1]);
        // Identify the original named holders and selected val by their
        // declaration markers and actual initializer/arm identities. The
        // raw FE diagnostic is separate, not a substitute for this check.
        let syntax = unit.parsed().ast();
        let resolution = unit.names().names().source_units()[source_unit.index()].resolution();
        let declared_at = |symbol: lang_frontend::name_resolution::UnitSymbolId| {
            resolution
                .symbols()
                .get(symbol.symbol().index())
                .unwrap()
                .span()
        };
        let [selected_initializer] = syntax
            .items()
            .iter()
            .filter_map(|(_, item)| {
                let Item::Variable {
                    name: NameMarker::Present(name),
                    kind: VariableKind::Val,
                    initializer,
                    ..
                } = item.payload()
                else {
                    return None;
                };
                (*name == declared_at(selected)).then_some(*initializer)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual immutable selected binding")
        };
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = ast.get(selected_initializer).unwrap().payload()
        else {
            panic!("actual selected initializer")
        };
        assert_eq!(
            reference(UnitExpressionId::new(source_unit, *condition)),
            flag
        );
        for (index, branch) in [*then_branch, *other].into_iter().enumerate() {
            let Statement::Expression { expression } =
                syntax.statements().get(branch).unwrap().payload()
            else {
                panic!("actual single named holder arm")
            };
            let symbol = reference(UnitExpressionId::new(source_unit, *expression));
            let [formation] = syntax
                .items()
                .iter()
                .filter_map(|(_, item)| {
                    let Item::Variable {
                        name: NameMarker::Present(name),
                        kind: VariableKind::Val,
                        initializer,
                        ..
                    } = item.payload()
                    else {
                        return None;
                    };
                    (*name == declared_at(symbol)).then_some(*initializer)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual immutable holder")
            };
            assert_eq!(ast.get(formation).unwrap().span(), lambda[index]);
        }

        let after_first = |text: &str, after: usize| {
            let [actual] = ast
                .iter()
                .filter_map(|(_, node)| {
                    let span = node.span();
                    (within(span)
                        && span.start() >= after
                        && unit.sources().slice(span) == Ok(text)
                        && matches!(
                            node.payload(),
                            Expression::Call { .. } | Expression::String { .. }
                        ))
                    .then_some(span)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique authored site {text}")
            };
            actual
        };
        let text = ["\"hit\"", "\"miss\"", "\"last\""].map(|s| after_first(s, call[0].end()));
        let output = [
            "println(\"hit\")",
            "println(\"miss\")",
            "println(\"last\")",
            "println(left)",
            "println(right)",
        ]
        .map(|s| after_first(s, call[0].end()));
        let src = Source {
            lambda,
            key,
            call,
            text,
            output,
        };
        let (lowered, completed) = observe(|| unit.lower_entry(main));
        let (program, entry) = lowered.expect("actual strict CB lowering");
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        let [function] = module
            .functions
            .iter()
            .filter(|f| f.origin.span() == scope)
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual source-qualified visit")
        };
        let key = (function.name.clone(), scope.start(), scope.end());
        let routes = completed
            .iter()
            .filter_map(|(route, rows)| rows.contains(&key).then_some(*route))
            .collect::<Vec<_>>();
        assert_eq!(routes, ["refine"]);
        let accepted = oracle(function, &src).expect("exact retained Map physical proof");
        // Mutations test this oracle only; they need not be legal SSA.
        let mut wrong_flag = function.clone();
        let term = wrong_flag.blocks[accepted.flag.index()]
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
        assert!(oracle(&wrong_flag, &src).is_err());

        let mut no_end = function.clone();
        let end = function.instruction(accepted.first_action_end).unwrap();
        let instructions = &mut no_end.blocks[end.block.index()].instructions;
        let index = instructions.iter().position(|id| *id == end.id).unwrap();
        instructions.remove(index);
        assert!(oracle(&no_end, &src).is_err());

        // The selected capture is carried by its closure-owned environment.
        // Mutate a first-site End to target that actual capture before the
        // selected holder is retired; do not claim that generic SSA accepts
        // this mutation or require an explicit capture end on closure Drop.
        let mut premature_capture_end = function.clone();
        premature_capture_end.instructions[accepted.first_action_end.index()].operation =
            Operation::BorrowEnd {
                loan: accepted.first_capture,
            };
        assert!(matches!(
            oracle(&premature_capture_end, &src),
            Err("capture loan ended while holder live")
        ));

        let mut wrong_action = function.clone();
        let Operation::MapWithValue { action, .. } =
            &mut wrong_action.instructions[accepted.first_map.index()].operation
        else {
            unreachable!()
        };
        assert_ne!(*action, accepted.next_action);
        *action = accepted.next_action;
        assert!(matches!(
            oracle(&wrong_action, &src),
            Err("wrong Map source, key, holder or cleanup boundary")
        ));

        let mut wrong_key = function.clone();
        wrong_key.instructions[accepted.first_key.index()].operation =
            Operation::Constant(ScalarConstant::Integer(99));
        assert!(matches!(
            oracle(&wrong_key, &src),
            Err("wrong authored key")
        ));
    }
}
