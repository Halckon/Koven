//! Authenticated source and verified SSA plans for conventional native process entries.

use lang_frontend::{
    ownership_checking::UnitLoweringFacts,
    type_checking::{ProcessResultDisplay, UnitDisplayTarget},
};

use crate::{
    llvm::entry::{ResultEntryPlan, ResultErrorDisplay, ScalarErrorDisplay},
    ssa::{
        model::{
            EntityType, FunctionId, LoanKind, Module, Ownership, Program, SsaTypeId, SsaTypeKind,
        },
        unit_plan::{ResolvedUnitCallInstance, resolve_unit_call_instance},
    },
};

use super::*;

#[derive(Clone, Copy)]
pub(super) enum EntryReturn {
    Unit,
    Result(ProcessResultDisplay),
}

impl NativeUnitEntry {
    /// Classifies an analyzed declaration as one of the Guide's process entry shapes.
    #[must_use]
    pub fn for_process(
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
        declaration: DeclarationId,
    ) -> Option<Self> {
        classify(names, typed, declaration).map(|(shape, _)| shape)
    }

    /// For a zero-argument process entry, reports whether its authenticated return is Result.
    #[must_use]
    pub fn zero_argument_process_returns_result(
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
        declaration: DeclarationId,
    ) -> Option<bool> {
        match classify(names, typed, declaration)? {
            (Self::NoArguments(_), returned) => Some(matches!(returned, EntryReturn::Result(_))),
            (Self::BorrowedArguments(_), _) => None,
        }
    }
}

fn classify(
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    declaration: DeclarationId,
) -> Option<(NativeUnitEntry, EntryReturn)> {
    let callable = typed.signatures().declaration(declaration)?.callable()?;
    if callable.target() != UnitCallableTarget::Declaration(declaration)
        || !callable.type_parameters().is_empty()
    {
        return None;
    }
    let returned = if typed.types().get(callable.return_type())
        == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
    {
        EntryReturn::Unit
    } else {
        EntryReturn::Result(typed.process_result_display(names, callable.return_type())?)
    };
    let shape = match callable.parameters() {
        [] => NativeUnitEntry::NoArguments(declaration),
        [parameter]
            if parameter.mode() == ParameterMode::Borrow
                && matches!(
                    typed.types().get(parameter.ty()),
                    Some(UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::Array,
                        arguments,
                    }) if matches!(arguments.as_slice(), [string]
                        if typed.types().get(*string) == Some(&UnitTypeKind::Builtin(BuiltinType::String)))
                ) =>
        {
            NativeUnitEntry::BorrowedArguments(declaration)
        }
        _ => return None,
    };
    Some((shape, returned))
}

pub(super) fn validate(
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    entry: NativeUnitEntry,
) -> Result<EntryReturn, NativeObjectError> {
    let declaration = names
        .names()
        .index()
        .declarations()
        .get(entry.declaration().index());
    if let Some((shape, returned)) = classify(names, typed, entry.declaration())
        && declaration.is_some()
        && shape == entry
    {
        if let EntryReturn::Result(result) = returned
            && result.target != UnitDisplayTarget::Builtin(BuiltinType::String)
            && !matches!(result.target, UnitDisplayTarget::Builtin(builtin)
                if ScalarErrorDisplay::for_builtin(builtin).is_some())
            && typed.direct_process_display_requirement(result).is_none()
        {
            return Err(NativeObjectError {
                kind: NativeObjectErrorKind::UnsupportedSource,
                span: declaration.map(|declaration| declaration.name_span()),
                detail: "native Result process entry does not support this Display witness yet"
                    .to_owned(),
                diagnostic: None,
            });
        }
        return Ok(returned);
    }
    Err(invalid_entry(
        declaration.map(|declaration| declaration.name_span()),
    ))
}

pub(super) fn resolve_display(
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    entry: NativeUnitEntry,
    returned: EntryReturn,
) -> Result<Option<ResolvedUnitCallInstance>, NativeObjectError> {
    let EntryReturn::Result(result) = returned else {
        return Ok(None);
    };
    let Some(requirement) = typed.direct_process_display_requirement(result) else {
        return Ok(None);
    };
    let span = names
        .names()
        .index()
        .declarations()
        .get(entry.declaration().index())
        .ok_or_else(|| invalid_entry(None))?
        .name_span();
    let route = resolve_unit_call_instance(
        typed,
        owned,
        requirement,
        Vec::new(),
        Some(result.error),
        span,
    )
    .map_err(map_lowering_error)?;
    if !route.delegation().is_empty() {
        return Err(invalid_entry(Some(span)));
    }
    Ok(Some(route))
}

pub(super) fn plan(
    program: &Program,
    entry: NativeUnitEntry,
    function: FunctionId,
    returned: EntryReturn,
    formatter: Option<FunctionId>,
) -> Result<NativeEntryPlan, NativeObjectError> {
    let base = native_unit_entry_plan(program, entry, function)?;
    let EntryReturn::Result(result) = returned else {
        return Ok(base);
    };
    let module = program
        .module(function.module())
        .ok_or_else(|| invalid_entry(None))?;
    let function_data = module
        .function(function)
        .ok_or_else(|| invalid_entry(None))?;
    let [carrier] = function_data.return_types.as_slice() else {
        return Err(invalid_entry(None));
    };
    let Some(SsaTypeKind::TaggedUnion { variants, .. }) = module.type_kind(*carrier) else {
        return Err(invalid_entry(None));
    };
    let payload = variants
        .get(result.err_variant)
        .copied()
        .ok_or_else(|| invalid_entry(None))?;
    let Some([error]) = module.aggregate_fields(payload) else {
        return Err(invalid_entry(None));
    };
    let display = match (formatter, result.target) {
        (None, UnitDisplayTarget::Builtin(BuiltinType::String))
            if module.type_kind(*error) == Some(&SsaTypeKind::StringOwner) =>
        {
            ResultErrorDisplay::String
        }
        (None, UnitDisplayTarget::Builtin(builtin)) => {
            let scalar = ScalarErrorDisplay::for_builtin(builtin)
                .filter(|scalar| module.type_kind(*error) == Some(&scalar.ssa_type()))
                .ok_or_else(|| invalid_entry(None))?;
            ResultErrorDisplay::Scalar(scalar)
        }
        (Some(formatter), UnitDisplayTarget::Requirement(_)) => ResultErrorDisplay::Nominal {
            formatter,
            string: validate_formatter(module, *error, formatter)
                .ok_or_else(|| invalid_entry(None))?,
        },
        _ => return Err(invalid_entry(None)),
    };
    let drop_carrier = match (module.type_ownership(*carrier), display) {
        (
            Some(Ownership::MoveOnly),
            ResultErrorDisplay::String | ResultErrorDisplay::Nominal { .. },
        ) => true,
        (Some(Ownership::Copyable), ResultErrorDisplay::Scalar(_)) => false,
        (Some(Ownership::Copyable), ResultErrorDisplay::Nominal { .. })
            if matches!(
                module.type_kind(*error),
                Some(SsaTypeKind::TaggedUnion { .. })
            ) =>
        {
            false
        }
        _ => return Err(invalid_entry(None)),
    };
    Ok(NativeEntryPlan::Result {
        function,
        arguments: base.arguments(),
        result: ResultEntryPlan {
            carrier: *carrier,
            error: *error,
            err_variant: result.err_variant,
            display,
            drop_carrier,
        },
    })
}

fn validate_formatter(
    module: &Module,
    error: SsaTypeId,
    formatter: FunctionId,
) -> Option<SsaTypeId> {
    let callee = module.function(formatter)?;
    let [string] = callee.return_types.as_slice() else {
        return None;
    };
    if module.type_kind(*string) != Some(&SsaTypeKind::StringOwner)
        || callee.never_returns
        || callee.borrow_return.is_some()
        || callee.carrier_return.is_some()
        || callee.receiver
            != Some(EntityType::Loan {
                kind: LoanKind::Shared,
                target: error,
            })
        || callee.blocks.first()?.parameters.len() != 1
    {
        return None;
    }
    Some(*string)
}
