//! TM-X01: source-aware original CLI probes for actual ordinary Float and String
//! specialization. First lowering errors retain their original source span.
use super::super::*;
mod r08_caller;
use crate::ssa::{refine::route_gate_trace, unit_lower::lower_owned_unit_with_entry};
use lang_frontend::{
    ownership_checking::{
        OwnershipBindingKind, OwnershipDeferredReason, UnitConditionalOwnerEdge, UnitDropTarget,
        check_compilation_unit_conditional_ownership,
    },
    parser::Expression,
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId},
};
use r08_caller::Variant;

const CLI: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/native_cli/conditional_owner_drop.rs"
));

#[derive(Clone, Copy, Debug)]
enum Case {
    Float,
    String,
}

impl Case {
    fn builtin(self) -> BuiltinType {
        match self {
            Self::Float => BuiltinType::Float,
            Self::String => BuiltinType::String,
        }
    }
}

// Extract actual CLI strings, not a different repro.
fn source(case: Case, explicit: bool) -> String {
    let census = CLI.split_once("mod generic_return_census {").unwrap().1;
    let constant = if explicit { "EXPLICIT" } else { "EXPRESSION" };
    let marker = format!("const {constant}: &str =");
    assert_eq!(census.matches(&marker).count(), 1);
    let definition = census
        .split_once(&marker)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .replace("\\n", "\n");
    let function = match case {
        Case::Float => "fn scalar(definition:",
        Case::String => "fn string(definition:",
    };
    assert_eq!(census.matches(function).count(), 1);
    let caller = census
        .split_once(function)
        .unwrap()
        .1
        .split_once("r#\"")
        .unwrap()
        .1
        .split_once("\"#")
        .unwrap()
        .0;
    let caller = match case {
        Case::Float => {
            assert_eq!(caller.matches("{ty}").count(), 2);
            assert_eq!(caller.matches("{left}").count(), 3);
            assert_eq!(caller.matches("{right}").count(), 3);
            caller
                .replace("{ty}", "Float")
                .replace("{left}", "1.25f")
                .replace("{right}", "-0.5f")
                .replace("{{", "{")
                .replace("}}", "}")
        }
        Case::String => caller.to_owned(),
    };
    format!("{definition}{caller}")
}

fn inside(scope: lang_frontend::source::Span, span: lang_frontend::source::Span) -> bool {
    scope.source_id() == span.source_id()
        && scope.start() <= span.start()
        && span.end() <= scope.end()
}

fn inspect(
    case: Case,
    explicit: bool,
    project: bool,
    caller_ledger: bool,
    strict_r08: bool,
    variant: Variant,
) {
    let original = variant.prepare(&source(case, explicit));
    let project_text = format!("package app\n{original}");
    let (root, path, text) = if project {
        ("src", "app/Main.ko", project_text.as_str())
    } else {
        ("single", "single.ko", original.as_str())
    };
    println!(
        "TM-X01 {case:?} explicit={explicit} project={project} bytes={} fingerprint={:016x} source={text:?}",
        text.len(),
        fingerprint(text)
    );
    let mut sources = SourceMap::new();
    let source = sources.add_source(path, text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
    let (mut names, mut env) = standard_environments();
    // Same ordinary canonical assets; no on-demand Math.big/environment import.
    register_standard_roster(&mut sources, &mut descriptors, &mut names, &mut env, false);
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    let names = snapshot.validated_names().expect("actual clean names");
    let sources = snapshot.sources();
    assert_eq!(sources.source_text(source), Ok(text));
    let inputs = snapshot.inputs();
    let [input] = inputs
        .iter()
        .filter(|input| input.source_id() == source)
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique actual user source input");
    };
    assert_eq!(input.root_identity(), Some(root));
    assert_eq!(input.logical_path(), Some(path));
    let ast = input.parsed().ast();
    let actor = |name| {
        let [actor] = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|row| {
                row.name() == name
                    && row.kind() == SymbolKind::Function
                    && row.name_span().source_id() == source
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique source-qualified actor {name}");
        };
        let span = ast.items().get(actor.root()).unwrap().span();
        assert_eq!(span.source_id(), source);
        (actor, span)
    };
    let (pick, pick_span) = actor(variant.worker_name());
    let (main, main_span) = actor("main");
    let owner = pick.source_unit();
    assert_eq!(main.source_unit(), owner);
    let [control] = ast
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            (inside(pick_span, node.span()) && matches!(node.payload(), Expression::If { .. }))
                .then_some(UnitExpressionId::new(owner, id))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique actual authored conditional");
    };
    let raw = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
    assert!(
        raw.diagnostics().is_empty(),
        "actual type diagnostics: {:?}",
        raw.diagnostics()
    );
    complete_compilation_unit_types(sources, &inputs, names, &env, &raw).unwrap();
    let concrete = raw.types().builtin(case.builtin()).unwrap();
    let signature = raw
        .signatures()
        .declaration(pick.id())
        .unwrap()
        .callable()
        .unwrap();
    let [flag, a, b] = signature.parameters() else {
        panic!("three actual formals");
    };
    assert_eq!(
        flag.ty(),
        raw.types().builtin(BuiltinType::Boolean).unwrap()
    );
    assert_eq!(
        (a.mode(), b.mode()),
        (ParameterMode::Value, ParameterMode::Value)
    );
    assert_eq!(a.ty(), b.ty());
    assert_eq!(a.ty(), signature.return_type());
    let roots = [a.symbol().unwrap(), b.symbol().unwrap()];
    assert_ne!(roots[0], roots[1]);
    assert!(roots.iter().all(|root| root.source_unit() == owner));
    let calls = raw
        .calls()
        .iter()
        .filter(|row| row.target() == UnitCallTarget::Declaration(pick.id()))
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 2);
    for call in calls {
        assert_eq!(call.instance().type_arguments(), &[concrete]);
        assert_eq!(call.return_type(), concrete);
        println!("actual generic demand={call:?}");
    }
    for (id, node) in ast
        .expressions()
        .iter()
        .filter(|(_, node)| inside(pick_span, node.span()))
    {
        let id = UnitExpressionId::new(owner, id);
        println!(
            "actual expression={id:?} span={:?} source={:?} ast={:?} typed={:?} kind={:?} category={:?} falls={:?} refs={:?}",
            node.span(),
            sources.slice(node.span()),
            node.payload(),
            raw.expression_type(id),
            raw.expression_type(id).and_then(|ty| raw.types().get(ty)),
            raw.expression_category(id),
            raw.expression_falls_through(id),
            names.names().references_at(owner, node.span())
        );
    }
    let (typed, ordinary) = analyze_basic_unit_ownership(sources, &inputs, names, &env, raw)
        .unwrap()
        .into_result()
        .expect("original basic ownership analysis");
    println!(
        "actual ordinary diagnostics={:?} deferred={:?}",
        ordinary.diagnostics(),
        ordinary.deferred()
    );
    assert!(ordinary.diagnostics().is_empty());
    let owned = if ordinary.deferred().is_empty() {
        ordinary.validate().expect("ordinary ownership product")
    } else {
        // Only the real ordinary ADR-0053 fallback; no prepared/forced driver.
        assert!(
            ordinary
                .deferred()
                .iter()
                .all(|marker| marker.expression() == control
                    && marker.reason() == OwnershipDeferredReason::ResourceLifetime)
        );
        check_compilation_unit_conditional_ownership(
            sources, &inputs, names, &env, &typed, &ordinary,
        )
        .unwrap()
        .expect("actual ordinary conditional owner fallback")
    };
    let product = owned.ownership();
    assert!(product.diagnostics().is_empty() && product.deferred().is_empty());
    let conditional = product.conditional_owners();
    for root in roots {
        assert_eq!(
            product.binding_kind(root),
            Some(OwnershipBindingKind::Owned)
        );
        println!(
            "actual root={root:?} conditional={}",
            conditional.symbols().contains(&root)
        );
        for drop in product
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(root))
        {
            println!(
                "actual root drop={drop:?} source={:?} conditional={}",
                sources.slice(drop.value_origin()),
                conditional.drops_at(drop.point(), root)
            );
        }
    }
    for branch in [0, 1] {
        let edge = UnitConditionalOwnerEdge::Branch { control, branch };
        println!(
            "actual conditional edge={edge:?} rows={:?}",
            conditional.edge(edge)
        );
    }
    for drop in product
        .drops()
        .iter()
        .filter(|row| inside(pick_span, row.value_origin()))
    {
        println!(
            "actual scoped drop={drop:?} source={:?}",
            sources.slice(drop.value_origin())
        );
    }
    if caller_ledger {
        use lang_frontend::{
            ownership_checking::UnitDropPoint,
            type_checking::{UnitItemId, UnitStatementId},
        };
        let mut points = vec![UnitDropPoint::FunctionEntry(UnitItemId::new(
            owner,
            main.root(),
        ))];
        let mut count = (0, 0);
        for (expr, node) in ast
            .expressions()
            .iter()
            .filter(|(_, n)| inside(main_span, n.span()))
        {
            let id = UnitExpressionId::new(owner, expr);
            points.extend([
                UnitDropPoint::AfterExpression(id),
                UnitDropPoint::AfterBinaryOperands(id),
                UnitDropPoint::CallReturn(id),
                UnitDropPoint::ControlTransfer(id),
                UnitDropPoint::LambdaEntry(id),
                UnitDropPoint::BeforeReplacement(id),
                UnitDropPoint::AfterReplacement(id),
            ]);
            println!(
                "R08 caller expr={id:?} span={:?} text={:?} type={:?} category={:?} falls={:?} completed={} refs={:?}",
                node.span(),
                sources.slice(node.span()),
                typed.types().expression_type(id),
                typed.types().expression_category(id),
                typed.types().expression_falls_through(id),
                product.call_argument_completed(id),
                names.names().references_at(owner, node.span())
            );
            if let Some(call) = typed.types().call(id) {
                assert_eq!(call.expression(), id);
                if call.target() == UnitCallTarget::Declaration(pick.id()) {
                    count.0 += 1;
                } else if call.prints_line() {
                    count.1 += 1;
                } else {
                    panic!("unexpected caller call {call:?}");
                }
                println!(
                    "R08 caller call={call:?} entered={} dispatch={:?}",
                    product.call_site_was_entered(id),
                    product.call_may_dispatch(id)
                );
                assert!(product.call_site_was_entered(id));
                assert_eq!(product.call_may_dispatch(id), Some(true));
                for row in product.call_argument_contracts_for(id) {
                    println!("R08 caller argument contract={row:?}");
                }
                for row in product.value_deliveries().iter().filter(|r| r.call() == id) {
                    println!("R08 caller value delivery={row:?}");
                }
                for row in product.loans_ending_at(id) {
                    println!("R08 caller loan={row:?}");
                }
            }
        }
        assert_eq!(count, (2, 2), "original two producer and two print calls");
        for (stmt, node) in ast
            .statements()
            .iter()
            .filter(|(_, n)| inside(main_span, n.span()))
        {
            let id = UnitStatementId::new(owner, stmt);
            points.extend([
                UnitDropPoint::AfterStatement(id),
                UnitDropPoint::LoopExit(id),
            ]);
            println!("R08 caller stmt={id:?} span={:?}", node.span());
        }
        let name_unit = names.names().source_units().get(owner.index()).unwrap();
        for root in product
            .formed_owned_locals()
            .iter()
            .filter(|r| r.source_unit() == owner)
        {
            let symbol = name_unit
                .resolution()
                .symbols()
                .get(root.symbol().index())
                .unwrap();
            if inside(main_span, symbol.span()) {
                println!(
                    "R08 caller formed local={root:?} span={:?} type={:?} kind={:?}",
                    symbol.span(),
                    typed.types().symbol_type(*root),
                    product.binding_kind(*root)
                );
            }
        }
        for row in product
            .drops()
            .iter()
            .filter(|r| points.contains(&r.point()) || inside(main_span, r.value_origin()))
        {
            println!("R08 caller drop={row:?}");
        }
        for row in product
            .conditional_receiver_drops()
            .iter()
            .filter(|r| points.contains(&r.point()) || inside(main_span, r.value_origin()))
        {
            println!("R08 caller conditional receiver drop={row:?}");
        }
        for row in product
            .direct_call_loan_ends()
            .iter()
            .filter(|r| points.contains(&r.point()) || inside(main_span, r.loan().begin_span()))
        {
            println!("R08 caller direct end={row:?}");
        }
        for row in product
            .borrow_results()
            .ends()
            .iter()
            .filter(|r| points.contains(&r.point()))
        {
            println!("R08 caller borrow binding end={row:?}");
        }
        println!("R08 caller ledger observed only; proposed family admission NOT proven");
    }
    let view = owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned)
        .expect("actual sealed ordinary Unit");
    let lower = || {
        route_gate_trace::observe_partial(&[pick_span, main_span], || {
            let result = observe(|| lower_owned_unit_with_entry(&view, main.id()));
            if variant == Variant::Reversed {
                route_gate_trace::assert_r08_reversed_worker_rejected(pick_span, main_span);
            }
            result
        })
    };
    #[cfg(feature = "loan-observation-test-support")]
    let (((lowered, routes), visited), verifier) =
        crate::ssa::unit_lower::observe_final_verifier(lower);
    #[cfg(not(feature = "loan-observation-test-support"))]
    let ((lowered, routes), visited) = lower();
    println!("actual route visited={visited} routes={routes:?}");
    #[cfg(feature = "loan-observation-test-support")]
    {
        println!("actual final verifier count={}", verifier.len());
        assert!(verifier.len() <= usize::from(variant != Variant::Reversed));
        for row in &verifier {
            println!("{row}");
        }
    }
    if variant == Variant::Reversed {
        let span = ast.expressions().get(control.expression()).unwrap().span();
        return r08_caller::assert_reversed_boundary(lowered, &routes, visited, span, sources);
    }
    match lowered {
        Err(error) => {
            println!(
                "actual first lowering error={error:?} source={:?}",
                error.span.map(|span| sources.slice(span))
            );
            println!("actual SSA/LLVM/native not run: lowering failed");
            panic!("Float/String and explicit-return controls must lower: {error:?}");
        }
        Ok((program, entry)) => {
            assert!(visited);
            verify_program(&program).expect("actual ordinary SSA");
            crate::llvm::render_verified_program_with_entry(&program, entry)
                .expect("actual ordinary LLVM");
            println!("actual SSA/LLVM verified; native not run (observation only)");
            if caller_ledger {
                r08_caller::log_tape(&program, entry, main_span);
            }
            if strict_r08 {
                let checks = (&routes, explicit);
                r08_caller::assert_caller(&program, entry, pick_span, main_span, checks);
            }
            if !explicit {
                match case {
                    Case::Float => assert_float_selection(&program, entry, pick_span, &routes),
                    Case::String => {
                        assert_string_selection(&program, entry, pick_span, main_span, &routes)
                    }
                }
            }
        }
    }
}

macro_rules! observation {
    ($name:ident, $case:expr, $explicit:expr, $project:expr) => {
        #[test]
        #[ignore = "TM-X01 original ordinary strict route and physical cleanup; native acceptance separate"]
        fn $name() {
            inspect($case, $explicit, $project, false, false, Variant::Original);
        }
    };
}
observation!(float_expression_single, Case::Float, false, false);
observation!(float_expression_project, Case::Float, false, true);
observation!(string_expression_single, Case::String, false, false);
observation!(string_expression_project, Case::String, false, true);
observation!(float_explicit_control, Case::Float, true, false);
observation!(string_explicit_control, Case::String, true, false);
#[test]
#[ignore = "D10 R08 caller ledger only; existing Compatibility route may remain"]
fn r08_string_caller_ledger_single() {
    inspect(Case::String, false, false, true, false, Variant::Original);
}

#[test]
#[ignore = "D10 R08 caller ledger only; existing Compatibility route may remain"]
fn r08_string_caller_ledger_project() {
    inspect(Case::String, false, true, true, false, Variant::Original);
}

/// Walk each actual acyclic CFG edge with its own block-parameter transport.
/// A copy/read never invents a new origin; each path must select its exact formal.
fn assert_float_selection(
    program: &Program,
    entry: crate::ssa::model::FunctionId,
    source: lang_frontend::source::Span,
    routes: &Counts,
) {
    use crate::ssa::model::{EntityId, EntityType, LoanKind, Origin, SsaTypeKind};
    let module = program.module(entry.module()).unwrap();
    let [worker] = module
        .functions
        .iter()
        .filter(|f| f.origin == Origin::Source(source))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual source-qualified Float specialization")
    };
    let caller = module.function(entry).unwrap();
    let calls = caller.instructions.iter().filter(|row| matches!(row.operation, Operation::DirectCall { callee, .. } if callee == worker.id())).count();
    assert_eq!(calls, 2, "both actual original demands select this worker");
    let key = (worker.name.clone(), source.start(), source.end());
    assert!(routes.get("refine").is_some_and(|rows| rows.contains(&key)));
    assert!(
        !routes
            .get("compatibility")
            .is_some_and(|rows| rows.contains(&key))
    );
    let [flag, a, b] = worker
        .block(worker.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("actual distinct flag/a/b formals")
    };
    assert_ne!(a, b);
    let ty = |id| worker.entity(id).unwrap().ty;
    assert!(
        matches!(ty(*flag), EntityType::Loan { kind: LoanKind::Shared, target } if module.type_kind(target) == Some(&SsaTypeKind::Boolean))
            || matches!(ty(*flag), EntityType::Value(t) if module.type_kind(t) == Some(&SsaTypeKind::Boolean))
    );
    let [result] = worker.return_types.as_slice() else {
        panic!("one Float result")
    };
    assert_eq!(module.type_kind(*result), Some(&SsaTypeKind::Float32));
    assert_eq!(ty(*a), EntityType::Value(*result));
    assert_eq!(ty(*b), EntityType::Value(*result));
    assert!(matches!(a, EntityId::Value(_)) && matches!(b, EntityId::Value(_)));
    assert!(worker.instructions.iter().all(|row| !matches!(
        row.operation,
        Operation::Drop { .. } | Operation::NullableWrap { .. } | Operation::NullableNull { .. }
    )));
    assert_eq!(selected_source(worker, true), Some(*a));
    assert_eq!(selected_source(worker, false), Some(*b));
    // Reject branch inversion even when both sources have the same type.
    let mut swapped = worker.clone();
    let mut count = 0;
    for block in &mut swapped.blocks {
        if let Some(term) = block.terminator.as_mut()
            && let crate::ssa::model::TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &mut term.kind
        {
            std::mem::swap(when_true, when_false);
            count += 1;
        }
    }
    assert_eq!(count, 1);
    assert_ne!(selected_source(&swapped, true), Some(*a));
    assert_ne!(selected_source(&swapped, false), Some(*b));
}

fn selected_source(function: &Function, flag_value: bool) -> Option<crate::ssa::model::EntityId> {
    use crate::ssa::model::{EntityId, PlaceAccess, TerminatorKind};
    let mut block = function.entry_block()?;
    let [flag, a, b] = function.block(block)?.parameters.as_slice() else {
        return None;
    };
    let mut roots = BTreeMap::from([(*flag, *flag), (*a, *a), (*b, *b)]);
    let mut seen = BTreeSet::new();
    let mut choices = 0;
    loop {
        if !seen.insert(block) {
            return None;
        }
        let row = function.block(block)?;
        for id in &row.instructions {
            let instruction = function.instruction(*id)?;
            let [result] = instruction.results.as_slice() else {
                return None;
            };
            let source = match instruction.operation {
                Operation::Copy { source } => EntityId::Value(source),
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                } => EntityId::Loan(loan),
                _ => return None,
            };
            let root = *roots.get(&source)?;
            roots.insert(*result, root);
        }
        let edge = match &row.terminator.as_ref()?.kind {
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if roots.get(&EntityId::Value(*condition)) != Some(flag) || choices != 0 {
                    return None;
                }
                choices += 1;
                if flag_value { when_true } else { when_false }
            }
            TerminatorKind::Branch(edge) => edge,
            TerminatorKind::Return { values } => {
                let [value] = values.as_slice() else {
                    return None;
                };
                if choices != 1 {
                    return None;
                }
                return roots.get(&EntityId::Value(*value)).copied();
            }
            _ => return None,
        };
        let next = function.block(edge.target)?;
        if next.parameters.len() != edge.arguments.len() {
            return None;
        }
        let transported = edge
            .arguments
            .iter()
            .map(|id| roots.get(id).copied())
            .collect::<Option<Vec<_>>>()?;
        for (&parameter, root) in next.parameters.iter().zip(transported) {
            roots.insert(parameter, root);
        }
        block = edge.target;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StringOrigin {
    Flag,
    Owner(crate::ssa::model::EntityId),
    Slot(Option<crate::ssa::model::EntityId>),
}

/// Actual per-path owner identity, including the two complementary hidden
/// nullable slots; an occupied slot consumes exactly the unselected formal.
fn string_path(
    module: &crate::ssa::model::Module,
    worker: &Function,
    flag_value: bool,
) -> Option<()> {
    use crate::ssa::model::{EntityId, EntityType, PlaceAccess, SsaTypeKind, TerminatorKind};
    use StringOrigin::{Flag, Owner, Slot};
    let mut block = worker.entry_block()?;
    let [flag, a, b] = worker.block(block)?.parameters.as_slice() else {
        return None;
    };
    let (selected, retired) = if flag_value { (*a, *b) } else { (*b, *a) };
    let [string] = worker.return_types.as_slice() else {
        return None;
    };
    if module.type_kind(*string) != Some(&SsaTypeKind::StringOwner) {
        return None;
    }
    let mut origins = BTreeMap::from([(*flag, Flag), (*a, Owner(*a)), (*b, Owner(*b))]);
    let mut seen = BTreeSet::new();
    let (mut choices, mut wrapped, mut nulls, mut drop_occupied, mut drop_empty) = (0, 0, 0, 0, 0);
    let nullable_kind = SsaTypeKind::InlineNullable {
        inner: *string,
        niche: true,
    };
    loop {
        if !seen.insert(block) {
            return None;
        }
        let row = worker.block(block)?;
        for id in &row.instructions {
            let instruction = worker.instruction(*id)?;
            let origin = match instruction.operation {
                Operation::Copy { source }
                    if origins.get(&EntityId::Value(source)) == Some(&Flag) =>
                {
                    Flag
                }
                Operation::Read {
                    source: PlaceAccess::Loan(loan),
                } if origins.get(&EntityId::Loan(loan)) == Some(&Flag) => Flag,
                Operation::NullableWrap { nullable, owner } => {
                    if choices != 1
                        || module.type_kind(nullable) != Some(&nullable_kind)
                        || origins.get(&EntityId::Value(owner)) != Some(&Owner(retired))
                    {
                        return None;
                    }
                    wrapped += 1;
                    Slot(Some(retired))
                }
                Operation::NullableNull { nullable } => {
                    if choices != 1 || module.type_kind(nullable) != Some(&nullable_kind) {
                        return None;
                    }
                    nulls += 1;
                    Slot(None)
                }
                Operation::Drop { owner } => {
                    if !instruction.results.is_empty()
                        || worker.entity(EntityId::Value(owner))?.ty.semantic_type() == *string
                    {
                        return None;
                    }
                    match origins.remove(&EntityId::Value(owner))? {
                        Slot(Some(root))
                            if root == retired && (drop_empty == usize::from(!flag_value)) =>
                        {
                            drop_occupied += 1
                        }
                        Slot(None) if drop_occupied == usize::from(flag_value) => drop_empty += 1,
                        _ => return None,
                    }
                    continue;
                }
                _ => return None,
            };
            let [result] = instruction.results.as_slice() else {
                return None;
            };
            if matches!(origin, Slot(_))
                && !matches!(worker.entity(*result)?.ty, EntityType::Value(t) if module.type_kind(t)==Some(&nullable_kind))
            {
                return None;
            }
            origins.insert(*result, origin);
        }
        let edge = match &row.terminator.as_ref()?.kind {
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } => {
                if origins.get(&EntityId::Value(*condition)) != Some(&Flag) || choices != 0 {
                    return None;
                }
                choices += 1;
                if flag_value { when_true } else { when_false }
            }
            TerminatorKind::Branch(edge) => edge,
            TerminatorKind::Return { values } => {
                let [value] = values.as_slice() else {
                    return None;
                };
                return (choices == 1
                    && wrapped == 1
                    && nulls == 1
                    && drop_occupied == 1
                    && drop_empty == 1
                    && origins.get(&EntityId::Value(*value)) == Some(&Owner(selected)))
                .then_some(());
            }
            _ => return None,
        };
        let next = worker.block(edge.target)?;
        if next.parameters.len() != edge.arguments.len() {
            return None;
        }
        let transported = edge
            .arguments
            .iter()
            .map(|id| origins.get(id).copied())
            .collect::<Option<Vec<_>>>()?;
        for (&parameter, origin) in next.parameters.iter().zip(transported) {
            origins.insert(parameter, origin);
        }
        block = edge.target;
    }
}

fn assert_string_selection(
    program: &Program,
    entry: crate::ssa::model::FunctionId,
    source: lang_frontend::source::Span,
    caller_source: lang_frontend::source::Span,
    routes: &Counts,
) {
    use crate::ssa::model::{EntityId, EntityType, LoanKind, Origin, SsaTypeKind};
    let module = program.module(entry.module()).unwrap();
    let [worker] = module
        .functions
        .iter()
        .filter(|f| f.origin == Origin::Source(source))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual String specialization")
    };
    let caller = module.function(entry).unwrap();
    assert_eq!(caller.origin, Origin::Source(caller_source));
    let key = (worker.name.clone(), source.start(), source.end());
    assert!(routes.get("refine").is_some_and(|r| r.contains(&key)));
    assert!(
        !routes
            .get("compatibility")
            .is_some_and(|r| r.contains(&key))
    );
    let [flag, a @ EntityId::Value(a_value), b @ EntityId::Value(_)] = worker
        .block(worker.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("actual flag and disjoint owned formals")
    };
    assert_ne!(a, b);
    let ty = |e| worker.entity(e).unwrap().ty;
    assert!(
        matches!(ty(*flag), EntityType::Loan { kind: LoanKind::Shared, target } if module.type_kind(target)==Some(&SsaTypeKind::Boolean))
            || matches!(ty(*flag), EntityType::Value(t) if module.type_kind(t)==Some(&SsaTypeKind::Boolean))
    );
    let [string] = worker.return_types.as_slice() else {
        panic!("one actual String return")
    };
    assert_eq!(module.type_kind(*string), Some(&SsaTypeKind::StringOwner));
    assert_eq!(ty(*a), EntityType::Value(*string));
    assert_eq!(ty(*b), EntityType::Value(*string));
    for flag_value in [true, false] {
        assert_eq!(
            string_path(module, worker, flag_value),
            Some(()),
            "one occupied opposite-root slot, one empty selected-root slot, and actual selected return"
        );
    }
    // Independent mutations of the actual physical plan: invert the flag
    // edges, substitute the selected root in the opposite slot, and alias
    // the second drop to the first. The genuine verifier remains untouched.
    let mut inverse = worker.clone();
    let mut branches = 0;
    for block in &mut inverse.blocks {
        if let Some(term) = block.terminator.as_mut()
            && let crate::ssa::model::TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &mut term.kind
        {
            std::mem::swap(when_true, when_false);
            branches += 1;
        }
    }
    assert_eq!(branches, 1);
    assert!(
        string_path(module, &inverse, true).is_none()
            && string_path(module, &inverse, false).is_none()
    );
    let mut wrong = worker.clone();
    let mut wraps = wrong
        .instructions
        .iter_mut()
        .filter(|row| matches!(row.operation, Operation::NullableWrap { .. }))
        .collect::<Vec<_>>();
    let [first, second] = wraps.as_mut_slice() else {
        panic!("two actual retained owner formations")
    };
    let Operation::NullableWrap {
        owner: first_owner, ..
    } = &mut first.operation
    else {
        unreachable!()
    };
    let Operation::NullableWrap {
        owner: second_owner,
        ..
    } = &mut second.operation
    else {
        unreachable!()
    };
    // A root from the other arm, independent of the emitted operand identity.
    *first_owner = *a_value;
    *second_owner = *a_value;
    assert!(
        string_path(module, &wrong, true).is_none() || string_path(module, &wrong, false).is_none()
    );
    // Both caller-owned operands are actual distinct ValueIds, and each call
    // result (not either consumed input) is independently retired after use.
    let calls = caller.instructions.iter().filter(|row| matches!(row.operation, Operation::DirectCall { callee,.. } if callee==worker.id())).collect::<Vec<_>>();
    let [first_call, second_call] = calls.as_slice() else {
        panic!("two actual call demands")
    };
    let mut delivered = BTreeSet::new();
    let mut returned = BTreeSet::new();
    for call in [*first_call, *second_call] {
        let Operation::DirectCall {
            receiver: None,
            arguments,
            ..
        } = &call.operation
        else {
            panic!("ordinary nonreceiver call")
        };
        let [_, left @ EntityId::Value(_), right @ EntityId::Value(_)] = arguments.as_slice()
        else {
            panic!("actual caller flag and two owners")
        };
        assert_ne!(left, right);
        assert!(delivered.insert(*left) && delivered.insert(*right));
        assert_eq!(caller.entity(*left).unwrap().ty, EntityType::Value(*string));
        assert_eq!(
            caller.entity(*right).unwrap().ty,
            EntityType::Value(*string)
        );
        let [result @ EntityId::Value(_)] = call.results.as_slice() else {
            panic!("actual owned returned String")
        };
        assert_eq!(
            caller.entity(*result).unwrap().ty,
            EntityType::Value(*string)
        );
        assert!(!delivered.contains(result) && returned.insert(*result));
        let retirements = caller.instructions.iter().filter(|row| matches!(row.operation, Operation::Drop { owner } if caller_root(caller,EntityId::Value(owner),*result,&mut BTreeSet::new()))).count();
        assert_eq!(retirements, 1, "selected caller result must retire once");
        for root in [*left, *right] {
            assert!(caller.instructions.iter().all(|row| !matches!(row.operation, Operation::Drop{owner} if caller_root(caller,EntityId::Value(owner),root,&mut BTreeSet::new()))));
        }
    }
    // Mutating both exact slot drops to the same owner must lose a retirement
    // on at least one path; a same-type alias cannot satisfy the path proof.
    let mut alias = worker.clone();
    let mut drops = alias
        .instructions
        .iter_mut()
        .filter(|row| matches!(row.operation, Operation::Drop { .. }));
    let Operation::Drop { owner: first_owner } = drops
        .next()
        .expect("first conditional obligation")
        .operation
    else {
        unreachable!()
    };
    let Operation::Drop {
        owner: second_owner,
    } = &mut drops
        .next()
        .expect("second conditional obligation")
        .operation
    else {
        unreachable!()
    };
    *second_owner = first_owner;
    assert!(
        string_path(module, &alias, true).is_none() || string_path(module, &alias, false).is_none()
    );
}

fn caller_root(
    function: &Function,
    current: crate::ssa::model::EntityId,
    expected: crate::ssa::model::EntityId,
    visiting: &mut BTreeSet<crate::ssa::model::EntityId>,
) -> bool {
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::incoming,
        model::{Definition, EntityId},
    };
    if current == expected {
        return true;
    }
    if !visiting.insert(current) {
        return false;
    }
    let result = match function.entity(current).map(|e| e.definition) {
        Some(Definition::BlockParameter { block, index }) => {
            let edges = incoming(function, block);
            !edges.is_empty()
                && edges.iter().all(|(_, edge)| {
                    edge.arguments
                        .get(index)
                        .is_some_and(|arg| caller_root(function, *arg, expected, visiting))
                })
        }
        Some(Definition::InstructionResult { instruction, .. }) => {
            matches!(function.instruction(instruction).map(|row| &row.operation), Some(Operation::RootPlaceTake { owner, .. }) if caller_root(function,EntityId::Value(*owner),expected,visiting))
        }
        _ => false,
    };
    visiting.remove(&current);
    result
}
