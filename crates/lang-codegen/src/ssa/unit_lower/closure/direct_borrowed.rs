//! Call-local physical declarations, never ordinary callable views.
mod emit;
mod fold_iteration;

pub(in crate::ssa::unit_lower) use fold_iteration::FoldCompanion;

use super::*;
use crate::ssa::{
    lowering_support::callable_instances::SourceToken,
    model::SsaTypeKind,
    refine::{RefineThunk, RefineThunkCapture},
    unit_plan::{BorrowedCallbackCustody, UnitFunctionInstanceKey},
};
use lang_frontend::ownership_checking::{
    LoanKind as CheckedLoanKind, UnitClosureCaptureDescriptor,
};
use std::collections::BTreeSet;

type Site = (SourceToken, UnitExpressionId);
pub(in crate::ssa) type Layouts = BTreeMap<Site, Layout>;
pub(in crate::ssa::unit_lower) type Declarations = BTreeMap<Site, Declaration>;

pub(in crate::ssa) struct Layout {
    name: String,
    worker: UnitFunctionInstanceKey,
    parameter_index: usize,
    capture_entry: Vec<EntityType>,
    lambda_entry: Vec<EntityType>,
    param_symbols: Vec<UnitSymbolId>,
    param_modes: Vec<ParameterMode>,
    thunk: RefineThunk,
    return_type: UnitTypeId,
    span: Span,
}

pub(in crate::ssa::unit_lower) struct Declaration {
    worker: FunctionId,
    thunk: FunctionId,
    initializer: Option<FunctionId>,
    /// Private helper variants, one per forwarding call, parents first.
    hops: Vec<Hop>,
    layout: Layout,
}

struct Hop {
    call: UnitExpressionId,
    key: UnitFunctionInstanceKey,
    function: FunctionId,
}

impl Declaration {
    pub(in crate::ssa::unit_lower) fn verify_emitted(
        &self,
        module: &Module,
        site: Site,
        caller: FunctionId,
    ) -> Result<(), LoweringError> {
        let complete = |id| {
            module.function(id).is_some_and(|f| {
                !f.blocks.is_empty() && f.blocks.iter().all(|block| block.terminator.is_some())
            })
        };
        let calls_exact = |from, to| {
            module.function(from).is_some_and(|f| f.instructions.iter().any(|row| {
                matches!(row.operation, Operation::DirectCall { callee, receiver: None, .. } if callee == to)
            }))
        };
        // Every private variant is reached from the worker or an earlier hop, and the
        // thunk from at least one of them.
        let variants = std::iter::once(self.worker)
            .chain(self.hops.iter().map(|hop| hop.function))
            .collect::<Vec<_>>();
        let reached = |to| {
            variants
                .iter()
                .any(|&from| from != to && calls_exact(from, to))
        };
        let calls_thunk = match self.initializer {
            None => reached(self.thunk),
            Some(init) => self.hops.is_empty() && complete(init)
                && module.function(init).and_then(crate::ssa::verify_operation::list_initializer_thunk) == Some(self.thunk)
                && module.function(self.worker).is_some_and(|f| {
                    f.instructions.iter().filter(|row| {
                        matches!(&row.operation, Operation::ContainerGenerate { initializer, arguments, .. }
                            if *initializer == init && arguments.len() == self.layout.capture_entry.len() + 1)
                    }).count() == 1
                }),
        };
        if self.worker_route(site).is_none()
            || caller == self.worker
            || self.worker == self.thunk
            || !variants
                .iter()
                .all(|&id| complete(id) && id != caller && id != self.thunk)
            || !complete(self.thunk)
            || !calls_exact(caller, self.worker)
            || !calls_thunk
            || !self.hops.iter().all(|hop| reached(hop.function))
        {
            return Err(lowering_error(
                LoweringErrorKind::InvalidModel,
                self.layout.span,
            ));
        }
        Ok(())
    }

    #[cfg(test)]
    /// Block program publication until both variant bodies and the outer
    /// dispatch are wired. Check the pair really is separately declared.
    pub(in crate::ssa::unit_lower) fn unpublished(
        &self,
        module: &Module,
        site: Site,
    ) -> LoweringError {
        let route = self.worker_route(site);
        let valid = self.worker != self.thunk
            && module.function(self.worker).is_some()
            && module.function(self.thunk).is_some_and(|thunk| {
                thunk.blocks.first().is_some_and(|entry| {
                    entry.parameters.len()
                        == self.layout.thunk.captures.len() + self.layout.param_symbols.len()
                })
            })
            && self.layout.param_symbols.len() == self.layout.param_modes.len()
            && route.is_some();
        lowering_error(
            if valid {
                LoweringErrorKind::UnsupportedNode
            } else {
                LoweringErrorKind::InvalidModel
            },
            self.layout.span,
        )
    }
    /// The route of the private helper variant serving the forwarding call `hop`.
    pub(in crate::ssa::unit_lower) fn hop_route(
        &self,
        site: Site,
        hop: UnitExpressionId,
    ) -> Option<crate::ssa::refine::DirectCaptureWorker> {
        let function = self.hops.iter().find(|row| row.call == hop)?.function;
        let mut route = self.worker_route(site)?;
        route.worker = function;
        route.hop = Some(hop);
        Some(route)
    }

    pub(in crate::ssa::unit_lower) fn worker_route(
        &self,
        (caller, outer_call): Site,
    ) -> Option<crate::ssa::refine::DirectCaptureWorker> {
        (self.layout.thunk.direct_capture_call == Some(outer_call)).then_some(
            crate::ssa::refine::DirectCaptureWorker {
                caller,
                outer_call,
                formation: self.layout.thunk.expression,
                worker: self.worker,
                thunk: self.thunk,
                initializer: self.initializer,
                hop: None,
                hops: self
                    .hops
                    .iter()
                    .map(|hop| (hop.call, hop.function))
                    .collect(),
            },
        )
    }
}

/// 直接传入 worker 的捕获借用覆盖任意完整存储的值；函数值另有自己的表示，不在此列。
pub(in crate::ssa) fn lendable_capture<'m>(
    kind: impl Fn(SsaTypeId) -> Option<&'m SsaTypeKind>,
    target: SsaTypeId,
) -> bool {
    let target = match kind(target) {
        Some(SsaTypeKind::InlineNullable { inner, .. } | SsaTypeKind::NullableHandle { inner }) => {
            *inner
        }
        _ => target,
    };
    !matches!(
        kind(target),
        None | Some(
            SsaTypeKind::Unit
                | SsaTypeKind::Uninhabited
                | SsaTypeKind::SharedReference { .. }
                | SsaTypeKind::RangeView { .. }
                | SsaTypeKind::FunctionPointer { .. }
                | SsaTypeKind::CallableView { .. }
                | SsaTypeKind::ScopedOwningCallable
                | SsaTypeKind::ConcreteClosure { .. }
        )
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare(
    module: &mut Module,
    types: &mut UnitTypeLowering,
    typed: &lang_frontend::type_checking::CompilationUnitTypes,
    receipt: &BorrowedCallbackCustody,
    call: UnitExpressionId,
    captures: &[&UnitClosureCaptureDescriptor],
    caller_ordinal: usize,
    lambda_body: StatementId,
    result_expression: Option<ExpressionId>,
    return_type: UnitTypeId,
    lambda_entry: Vec<EntityType>,
    param_symbols: Vec<UnitSymbolId>,
    param_modes: Vec<ParameterMode>,
    span: Span,
) -> Result<Layout, LoweringError> {
    let missing = || lowering_error(LoweringErrorKind::MissingFact, span);
    let return_ok =
        matches!(
            builtin_type(typed, return_type),
            Some(
                BuiltinType::Unit
                    | BuiltinType::Boolean
                    | BuiltinType::Char
                    | BuiltinType::Byte
                    | BuiltinType::Short
                    | BuiltinType::Int
                    | BuiltinType::Long
                    | BuiltinType::UByte
                    | BuiltinType::UShort
                    | BuiltinType::UInt
                    | BuiltinType::ULong
                    | BuiltinType::Float
                    | BuiltinType::Double
            )
        ) || crate::ssa::unit_plan::is_scalar_value_class(typed, return_type, &mut BTreeSet::new());
    if captures.len() != receipt.capture_order.len()
        || !return_ok
        || lambda_entry.len() != param_symbols.len()
        || lambda_entry.len() != param_modes.len()
        || call.source_unit() != receipt.formation.source_unit()
    {
        return Err(missing());
    }
    let mut capture_entry = Vec::with_capacity(captures.len());
    let mut thunk_captures = Vec::with_capacity(captures.len());
    for (&capture, &symbol) in captures.iter().zip(&receipt.capture_order) {
        let at = capture.reference_span();
        let permission = receipt.captures.get(&symbol).copied().ok_or_else(missing)?;
        if capture.lambda() != receipt.formation
            || capture.source() != UnitClosureCaptureSource::Symbol(symbol)
            || capture.mode() != ClosureCaptureMode::Shared
            || capture.effect() != ClosureCaptureEffect::Borrow
            || capture.borrow_kind() != Some(permission)
        {
            return Err(missing());
        }
        let target = types.intern(module, typed, capture.ty(), at)?;
        if !lendable_capture(|ty| module.type_kind(ty), target) {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, at));
        }
        let kind = match permission {
            CheckedLoanKind::Shared => LoanKind::Shared,
            CheckedLoanKind::Exclusive => LoanKind::Exclusive,
        };
        capture_entry.push(EntityType::Loan { kind, target });
        thunk_captures.push(RefineThunkCapture {
            symbol,
            ty: capture.ty(),
            target,
            storage: target,
            captured_view: false,
            callable_view: None,
            mode: capture.mode(),
            borrow_kind: Some(permission),
            span: at,
        });
    }
    Ok(Layout {
        name: format!(
            "unit.scoped.borrowed.f{caller_ordinal}.s{}.e{}",
            call.source_unit().index(),
            call.expression().index()
        ),
        worker: receipt.worker.clone(),
        parameter_index: receipt.parameter_index,
        capture_entry,
        lambda_entry,
        param_symbols,
        param_modes,
        thunk: RefineThunk {
            expression: receipt.formation,
            enclosing: None,
            result: result_expression,
            body: lambda_body,
            environment: None,
            direct_capture_call: Some(call),
            captures: thunk_captures,
        },
        return_type,
        span,
    })
}

/// Entry parameters, the variant's own results and the callback view's results.
type VariantSignature = (Vec<EntityType>, Vec<SsaTypeId>, Vec<SsaTypeId>);

/// The physical entry and results of one private variant of `ordinary`: its callback
/// view formal at `index` is replaced by the capture loans, everything else kept.
fn variant_signature(
    module: &Module,
    ordinary_id: FunctionId,
    index: usize,
    layout: &Layout,
) -> Result<VariantSignature, LoweringError> {
    let missing = || lowering_error(LoweringErrorKind::MissingFact, layout.span);
    let ordinary = module.function(ordinary_id).ok_or_else(missing)?;
    let mut parameters = ordinary
        .blocks
        .first()
        .ok_or_else(missing)?
        .parameters
        .iter()
        .map(|&entity| {
            ordinary
                .entity(entity)
                .map(|row| row.ty)
                .ok_or_else(missing)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let Some(&EntityType::Loan {
        kind: LoanKind::Shared,
        target: view,
    }) = parameters.get(index)
    else {
        return Err(missing());
    };
    let Some(SsaTypeKind::CallableView { signature }) = module.type_kind(view) else {
        return Err(missing());
    };
    // Preserve the ordinary function and callback view results. The callback
    // itself stays scalar even when the worker builds a fresh scalar List.
    fn is_scalar_ssa(module: &Module, ty: SsaTypeId) -> bool {
        matches!(
            module.type_kind(ty),
            Some(
                SsaTypeKind::Boolean
                    | SsaTypeKind::Char
                    | SsaTypeKind::Integer { .. }
                    | SsaTypeKind::Float32
                    | SsaTypeKind::Float64
            )
        )
    }
    fn is_scalar_or_value_class(
        module: &Module,
        ty: SsaTypeId,
        visited: &mut BTreeSet<SsaTypeId>,
    ) -> bool {
        if is_scalar_ssa(module, ty) {
            return true;
        }
        match module.type_kind(ty) {
            Some(SsaTypeKind::Aggregate {
                fields,
                ownership: crate::ssa::model::Ownership::Copyable,
                ..
            }) if !fields.is_empty() && visited.insert(ty) => {
                let ok = fields
                    .iter()
                    .all(|&field| is_scalar_or_value_class(module, field, visited));
                visited.remove(&ty);
                ok
            }
            _ => false,
        }
    }
    let scalar_or_vc = |types: &[SsaTypeId]| {
        types.len() <= 1
            && types
                .iter()
                .all(|&ty| is_scalar_or_value_class(module, ty, &mut BTreeSet::new()))
    };
    let returns = ordinary.return_types.clone();
    let thunk_returns = signature.returns.clone();
    let is_unit = |ty: SsaTypeId| matches!(module.type_kind(ty), Some(SsaTypeKind::Unit));
    let list = matches!(returns.as_slice(), [result]
    if matches!(module.sequential_container(*result),
        Some((crate::ssa::model::SequentialContainerKind::List, element))
        if (scalar_or_vc(&[element]) && thunk_returns == [element]
            || is_unit(element) && thunk_returns.is_empty())
            && matches!(
                signature.parameters.as_slice(),
                [EntityType::Loan { kind: LoanKind::Shared, .. }]
            )));
    let string = matches!(returns.as_slice(), [result]
        if matches!(module.type_kind(*result), Some(SsaTypeKind::StringOwner)))
        && thunk_returns.is_empty()
        && matches!(
            signature.parameters.as_slice(),
            [EntityType::Loan {
                kind: LoanKind::Exclusive,
                ..
            }]
        );
    if ordinary.receiver.is_some()
        || ordinary.never_returns
        || !(scalar_or_vc(&returns) || list || string)
        || ordinary.borrow_return.is_some()
        || ordinary.carrier_return.is_some()
        || signature.parameters != layout.lambda_entry
        || !scalar_or_vc(&thunk_returns)
        || signature.never_returns
    {
        return Err(missing());
    }
    // Replace only the private variant's callback formal; the ordinary
    // signature and the relative order of other formals are unchanged.
    parameters.splice(index..=index, layout.capture_entry.iter().copied());
    Ok((parameters, returns, thunk_returns))
}

pub(in crate::ssa::unit_lower) fn declare(
    module: &mut Module,
    ordinary_functions: &BTreeMap<UnitFunctionInstanceKey, FunctionId>,
    source_plan: &crate::ssa::unit_plan::UnitCallablePlan,
    layouts: Layouts,
) -> Result<Declarations, LoweringError> {
    let mut declarations = Declarations::new();
    for (site, layout) in layouts {
        let missing = || lowering_error(LoweringErrorKind::MissingFact, layout.span);
        let ordinary_id = *ordinary_functions.get(&layout.worker).ok_or_else(missing)?;
        let (parameters, worker_returns, thunk_returns) =
            variant_signature(module, ordinary_id, layout.parameter_index, &layout)?;
        let receipt = source_plan
            .direct_capture_custody(site.0, site.1, layout.thunk.expression)
            .ok_or_else(missing)?;
        let mut thunk_parameters = layout.capture_entry.clone();
        thunk_parameters.extend_from_slice(&layout.lambda_entry);
        let register =
            |module: &mut Module, suffix: &str, parameter_types, return_types: Vec<_>| {
                let result_builtin = return_types.is_empty().then_some(BuiltinType::Unit);
                super::super::planned_declarations::register_checked_function_signature(
                    module,
                    super::super::planned_declarations::CheckedFunctionSignature {
                        name: format!("{}.{suffix}", layout.name),
                        receiver: None,
                        has_extension_receiver: false,
                        return_types,
                        parameter_types,
                        result_builtin,
                        borrow_return: None,
                        span: layout.span,
                    },
                )
            };
        let initializer = if receipt.initializer.is_some() {
            // The initializer borrows the same source and captures as the worker,
            // followed by its Koven Int index, without constructing a closure environment.
            let index = module.intern_type(SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            });
            let mut inputs = parameters.clone();
            inputs.push(EntityType::Loan {
                kind: LoanKind::Shared,
                target: index,
            });
            Some(register(
                module,
                "initializer",
                inputs,
                thunk_returns.clone(),
            )?)
        } else {
            None
        };
        let worker = register(module, "worker", parameters, worker_returns)?;
        let thunk = register(module, "thunk", thunk_parameters, thunk_returns.clone())?;
        let mut hops = Vec::new();
        for (ordinal, (key, hop)) in source_plan
            .direct_capture_hops(receipt)
            .ok_or_else(missing)?
            .into_iter()
            .enumerate()
        {
            let helper = *ordinary_functions.get(&key).ok_or_else(missing)?;
            let (parameters, returns, view_returns) =
                variant_signature(module, helper, hop.parameter_index, &layout)?;
            if view_returns != thunk_returns || helper == ordinary_id {
                return Err(missing());
            }
            let function = register(module, &format!("hop{ordinal}"), parameters, returns)?;
            hops.push(Hop {
                call: hop.call,
                key,
                function,
            });
        }
        declarations.insert(
            site,
            Declaration {
                worker,
                thunk,
                initializer,
                hops,
                layout,
            },
        );
    }
    Ok(declarations)
}

#[test]
fn direct_borrowed_variants_are_per_site_and_leave_the_ordinary_worker_view() {
    use crate::ssa::{model::Program, unit_plan::plan_unit_instances};
    use lang_frontend::{
        lexer::lex,
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
        },
        ownership_checking::check_compilation_unit_ownership,
        parser::parse_file,
        source::SourceMap,
        type_checking::{check_compilation_unit_types, standard_environments},
    };

    let mut sources = SourceMap::new();
    let source = sources
        .add_source(
            "one.ko",
            r#"
        fun worker(xs: MutableList<Int>, visit: (Int) -> Unit): Unit {
            for (n in xs) { visit(n) }
        }
        fun entry(): Unit {
            val bias = 3
            var a = 1
            var b = 2
            worker(mutableListOf(1, 2)) { n -> a = a + n + bias }
            worker(mutableListOf(4, 8)) { n -> b = bias + b + n }
            println("${a + b}")
        }
    "#,
        )
        .expect("source");
    let lexed = lex(&sources, source).expect("lex");
    let parsed = parse_file(&sources, &lexed).expect("parse");
    let inputs = [SourceUnitInput::new("root", "one.ko", source, &parsed)];
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let (name_environment, type_environment) = standard_environments();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
        .expect("names")
        .validate()
        .expect("valid names");
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .expect("types")
        .validate()
        .expect("valid types");
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_environment, &typed)
            .expect("ownership")
            .validate()
            .expect("valid ownership");
    let declaration = |name| {
        names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == name)
            .expect("named fixture declaration")
            .id()
    };
    let plan = plan_unit_instances(
        &sources,
        &inputs,
        &names,
        &type_environment,
        &typed,
        &owned,
        declaration("entry"),
    )
    .expect("ordinary named instance and exact call-local proofs");
    let mut program = Program::default();
    let id = program.add_module("test");
    let module = program.module_mut(id).unwrap();
    let declared = super::super::planned_declarations::declare(
        module,
        &[&parsed],
        &names,
        typed.types(),
        owned.ownership(),
        plan,
    )
    .expect("signature-only declaration has both pairs");
    let ordinary =
        declared.function_ids[&UnitFunctionInstanceKey::for_entry(declaration("worker"))];
    let entry_types = |id| {
        let f = module.function(id).expect("declared function");
        f.blocks[0]
            .parameters
            .iter()
            .map(|&e| f.entity(e).unwrap().ty)
            .collect::<Vec<_>>()
    };
    let ordinary_types = entry_types(ordinary);
    let [
        xs,
        EntityType::Loan {
            kind: LoanKind::Shared,
            target: view,
        },
    ] = ordinary_types.as_slice()
    else {
        panic!("ordinary list plus shared callable view");
    };
    assert!(matches!(
        module.type_kind(*view),
        Some(SsaTypeKind::CallableView { .. })
    ));
    let sites = declared.direct_borrowed.iter().collect::<Vec<_>>();
    let [(_, left), (_, right)] = sites.as_slice() else {
        panic!("two call sites");
    };
    assert_ne!(left.worker, right.worker);
    assert_ne!(left.thunk, right.thunk);
    for (&key, site) in sites {
        assert_ne!(ordinary, site.worker);
        let worker_parameters = entry_types(site.worker);
        let thunk_parameters = entry_types(site.thunk);
        assert_eq!(worker_parameters[0], *xs);
        assert_eq!(&worker_parameters[1..], &thunk_parameters[..2]);
        // Int parameters in this source signature use the ordinary shared-loan ABI.
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target: item,
        } = thunk_parameters[2]
        else {
            panic!("the original callback parameter retains its shared mode")
        };
        assert!(matches!(
            module.type_kind(item),
            Some(SsaTypeKind::Integer {
                bits: 32,
                signed: true
            })
        ));
        for kind in [LoanKind::Exclusive, LoanKind::Shared] {
            assert!(thunk_parameters[..2].iter().any(
                |slot| matches!(slot, EntityType::Loan { kind: actual, .. } if *actual == kind)
            ));
        }
        assert_eq!(
            site.unpublished(module, key).kind,
            LoweringErrorKind::UnsupportedNode
        );
    }
}
