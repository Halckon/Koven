//! A checked terminal split has two separate receiver loans, never a joined loan.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    parser::{
        Expression, FunctionBody, FunctionForm, FunctionResultSource, Item, NameMarker, ParsedFile,
        Statement,
    },
    type_checking::{BuiltinType, UnitExpressionId, UnitTypeKind},
};

pub(in crate::ssa) struct Plan {
    pub(in crate::ssa) exit: UnitExpressionId,
    pub(in crate::ssa) control: UnitExpressionId,
    pub(in crate::ssa) root: UnitSymbolId,
    pub(in crate::ssa) guard: ExpressionId,
    pub(in crate::ssa) first_value: bool,
    pub(in crate::ssa) bodies: [StatementId; 2],
    pub(in crate::ssa) arms: [BorrowSourceLoan<UnitExpressionId>; 2],
}

fn direct_leaf(file: &ParsedFile, body: StatementId) -> Option<ExpressionId> {
    let statements = file.ast().statements();
    let mut node = statements.get(body).ok()?.payload();
    if let Statement::ControlBody { elements } = node {
        let [single] = elements.as_slice() else {
            return None;
        };
        node = statements.get(*single).ok()?.payload();
    }
    match node {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    }
}

fn matches_leaves(
    file: &ParsedFile,
    bodies: [StatementId; 2],
    arms: [BorrowSourceLoan<UnitExpressionId>; 2],
) -> bool {
    arms[0].call() != arms[1].call()
        && bodies
            .into_iter()
            .zip(arms)
            .all(|(body, arm)| direct_leaf(file, body) == Some(arm.call().expression()))
}

pub(super) fn admits(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    callable: &UnitCallableSignature,
) -> bool {
    if owned.borrow_results().terminal_map_splits().is_empty() {
        return false;
    }
    let UnitCallableTarget::Declaration(id) = callable.target() else {
        return false;
    };
    let index = names.names().index();
    let Some(decl) = index.declarations().get(id.index()) else {
        return false;
    };
    if decl.id() != id
        || decl.name_span() != callable.name_span()
        || index
            .source_units()
            .get(decl.source_unit().index())
            .is_none_or(|s| s.source_id() != file.source_id())
    {
        return false;
    }
    let Some(plan) = shape(
        file,
        typed,
        owned,
        callable,
        decl.root(),
        decl.source_unit(),
    ) else {
        return false;
    };
    // Exact same qualification as is_symbol, without rescanning all references
    // for every formal, arm and declaration.
    let symbol = |expr| {
        let node = file.ast().expressions().get(expr).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let [reference] = names.names().references_at(decl.source_unit(), node.span()) else {
            return None;
        };
        let UnitReferenceTarget::Symbol(id) = reference.target() else {
            return None;
        };
        (reference.span() == node.span()
            && reference.source_unit() == decl.source_unit()
            && id.source_unit() == decl.source_unit())
        .then_some(*id)
    };
    let parameter = |expr| {
        symbol(expr).is_some_and(|id| callable.parameters().iter().any(|p| p.symbol() == Some(id)))
    };
    if !parameter(plan.guard) {
        return false;
    }
    for arm in plan.arms {
        let call = arm.call();
        let Some(desc) = typed.map_require_value(call) else {
            return false;
        };
        if file
            .ast()
            .expressions()
            .get(desc.key().expression())
            .is_ok_and(|n| matches!(n.payload(), Expression::Name))
            && !parameter(desc.key().expression())
        {
            return false;
        }
        if symbol(arm.argument().expression()) != Some(plan.root) {
            return false;
        }
    }
    true
}

pub(in crate::ssa) fn shape(
    file: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    callable: &UnitCallableSignature,
    item: ItemId,
    unit: lang_frontend::name_resolution::SourceUnitId,
) -> Option<Plan> {
    let ast = file.ast();
    let contract = callable.borrow_return()?;
    let BorrowReturnOrigin::Parameter(index) = contract.origin() else {
        return None;
    };
    let source = callable.parameters().get(index)?;
    let root = source.symbol()?;
    let Item::Function {
        name: NameMarker::Present(name),
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                result_source: Some(FunctionResultSource::Borrow(syntax)),
                ..
            },
        extension_receiver: None,
        type_parameters,
        ..
    } = ast.items().get(item).ok()?.payload()
    else {
        return None;
    };
    if *name != callable.name_span()
        || syntax.borrow_span != contract.marker_span()
        || root.source_unit() != unit
        || !type_parameters.is_empty()
        || callable.receiver().is_some()
        || source.mode() != ParameterMode::Borrow
        || callable
            .parameters()
            .iter()
            .any(|p| matches!(p.mode(), ParameterMode::Value | ParameterMode::Inout))
    {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [only] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression: exit } = *ast.statements().get(*only).ok()?.payload()
    else {
        return None;
    };
    let Expression::Return {
        value: Some(control),
        ..
    } = *ast.expressions().get(exit).ok()?.payload()
    else {
        return None;
    };
    let (guard, bodies, first_value) = match ast.expressions().get(control).ok()?.payload() {
        Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } => (*condition, [*then_branch, *other], true),
        Expression::When {
            subject: Some(subject),
            entries,
            ..
        } => {
            let [first, second] = entries.as_slice() else {
                return None;
            };
            (
                *subject,
                [first.body, second.body],
                file.first_boolean_when_value(entries)?,
            )
        }
        _ => return None,
    };
    let id = |expr| UnitExpressionId::new(unit, expr);
    let split = owned.terminal_map_return(id(exit), root, contract.marker_span())?;
    let arms = split.arms();
    if split.control() != id(control)
        || split.guard() != id(guard)
        || split.first_value() != first_value
        || !matches_leaves(file, bodies, arms)
        || typed.types().get(typed.expression_type(id(guard))?)
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
    {
        return None;
    }
    for (branch, arm) in arms.into_iter().enumerate() {
        let call = arm.call();
        let desc = typed.map_require_value(call)?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(call.expression()).ok()?.payload()
        else {
            return None;
        };
        let [key] = arguments.as_slice() else {
            return None;
        };
        let Expression::Member { receiver, .. } = *ast.expressions().get(*callee).ok()?.payload()
        else {
            return None;
        };
        if !split.matches_key(branch, file, typed, desc.key())
            || call.source_unit() != unit
            || desc.expression() != call
            || !type_arguments.is_empty()
            || key.named_prefix.is_some()
            || key.mode_marker.is_some()
            || id(receiver) != arm.argument()
            || desc.receiver() != arm.argument()
            || id(key.value) != desc.key()
            || typed.expression_type(desc.receiver()) != Some(source.ty())
            || typed.expression_type(desc.key()) != Some(desc.key_type())
            || desc.value_type() != callable.return_type()
            || typed.expression_type(call) != Some(desc.value_type())
        {
            return None;
        }
    }
    Some(Plan {
        exit: id(exit),
        control: id(control),
        root,
        guard,
        first_value,
        bodies,
        arms,
    })
}

#[cfg(test)]
mod tests {
    use super::{matches_leaves, shape};
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{EntityId, Operation, Origin, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    #[test]
    fn terminal_map_if_returns_only_the_loan_produced_on_each_predecessor() {
        assert_terminal_selection("if (first) map.requireValue(key) else map.requireValue(other)");
    }

    #[test]
    fn terminal_map_when_returns_only_the_loan_produced_on_each_predecessor() {
        assert_terminal_selection(
            "when (first) { false -> map.requireValue(other); true -> map.requireValue(key) }",
        );
        assert_terminal_selection(
            "when (first) { true -> map.requireValue(key); else -> map.requireValue(other) }",
        );
    }

    #[test]
    fn terminal_map_short_key_ends_after_the_selected_lookup_not_the_returned_loan() {
        for choice in [
            "if (first) map.requireValue(choose()) else map.requireValue(2)",
            "when (first) { false -> map.requireValue(2); true -> map.requireValue(choose()) }",
        ] {
            assert_terminal_program(choice, true);
        }
    }

    fn assert_terminal_selection(selection: &str) {
        assert_terminal_program(selection, false);
    }

    fn assert_terminal_program(selection: &str, short_keys: bool) {
        let source = r#"
class Item(val n: Int) {}
fun lookup(borrow map: MutableMap<Int, Item>, key: Int, other: Int, first: Boolean): borrow Item from map {
    return SELECTION
}
fun main(): Unit {
    var map = mutableMapOf<Int, Item>()
    map.put(1, Item(7))
    borrow val result = lookup(map, 1, 2, true)
    println("value=${result.n}")
}
"#;
        let source = source.replace("SELECTION", selection);
        let source = if short_keys {
            format!("fun choose(): Int {{ println(\"chosen\"); return 1 }}\n{source}")
        } else {
            source
        };
        assert_terminal_source(&source, short_keys);
    }

    #[test]
    fn terminal_map_wide_key_keeps_selected_loan_in_refine() {
        let source = r#"
class Item(val n: Int) {}
fun lookup(borrow map: MutableMap<ULong, Item>, key: ULong, other: ULong, first: Boolean): borrow Item from map {
    return when (first) { false -> map.requireValue(other); true -> map.requireValue(key) }
}
fun main(): Unit {
    var map = mutableMapOf<ULong, Item>()
    map.put(1uL, Item(7))
    map.put(4294967297uL, Item(9))
    borrow val result = lookup(map, 1uL, 4294967297uL, false)
    println("value=${result.n}")
}
"#;
        assert_terminal_source(source, false);
    }

    fn assert_terminal_source(source: &str, short_keys: bool) {
        let unit = UnitSource::analyze("terminal-map-selection.ko", source).unwrap();
        unit.assert_frontend_clean();
        let main = unit.declaration("main", SymbolKind::Function);
        let lookup = unit.declaration("lookup", SymbolKind::Function);
        let decl = &unit.names().names().index().declarations()[lookup.index()];
        let signature = unit
            .types()
            .signatures()
            .declaration(lookup)
            .unwrap()
            .callable()
            .unwrap();
        let plan = shape(
            unit.parsed(),
            unit.types(),
            unit.ownership(),
            signature,
            decl.root(),
            decl.source_unit(),
        )
        .unwrap();
        let [left, right] = plan.arms;
        assert!(!matches_leaves(unit.parsed(), plan.bodies, [right, left]));
        assert!(!matches_leaves(unit.parsed(), plan.bodies, [left, left]));
        let [proof] = unit.ownership().borrow_results().terminal_map_splits() else {
            panic!("expected exactly one split");
        };
        let right_key = unit.types().map_require_value(right.call()).unwrap().key();
        assert!(!proof.matches_key(0, unit.parsed(), unit.types(), right_key));
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.unwrap();
        let function = program
            .module(entry.module())
            .unwrap()
            .functions
            .iter()
            .find(|function| function.origin == Origin::Source(unit.declaration_span(lookup)))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        assert_eq!(function.borrow_return, Some(0));
        let mut exits = 0;
        let mut calls = 0;
        for block in &function.blocks {
            if short_keys {
                let mut current = None;
                let mut closed = false;
                for id in &block.instructions {
                    match &function.instructions[id.index()].operation {
                        Operation::DirectCall { .. } => {
                            assert!(current.is_none());
                            calls += 1;
                        }
                        Operation::MapRequireValue {
                            key: EntityId::Loan(key),
                            ..
                        } => {
                            assert!(current.replace(*key).is_none());
                        }
                        Operation::BorrowEnd { loan } if current == Some(*loan) => {
                            assert!(!closed);
                            closed = true;
                        }
                        _ => {}
                    }
                }
                assert_eq!(closed, current.is_some());
                if current.is_none() {
                    assert!(block.instructions.iter().all(|id| !matches!(
                        function.instructions[id.index()].operation,
                        Operation::DirectCall { .. }
                    )));
                }
            }
            let lookups = block
                .instructions
                .iter()
                .filter_map(|id| {
                    let instruction = &function.instructions[id.index()];
                    if !matches!(instruction.operation, Operation::MapRequireValue { .. }) {
                        return None;
                    }
                    let [EntityId::Loan(loan)] = instruction.results.as_slice() else {
                        panic!("expected one lookup loan");
                    };
                    Some(*loan)
                })
                .collect::<Vec<_>>();
            if let TerminatorKind::BorrowReturn { loan } = &block.terminator.as_ref().unwrap().kind
            {
                exits += 1;
                assert_eq!(lookups, [*loan]);
            } else {
                assert!(lookups.is_empty());
            }
        }
        assert_eq!(exits, 2);
        if short_keys {
            assert_eq!(calls, 1);
        }
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    }
}
