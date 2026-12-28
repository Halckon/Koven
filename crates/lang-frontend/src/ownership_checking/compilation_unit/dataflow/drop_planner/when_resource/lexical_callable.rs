//! Actual lexical closure payload from a two-entry Result when.
//! Separate from receiver-move and function-tail ResourceLifetime receipts.
use super::*;
use crate::{
    name_resolution::{SymbolKind, UnitDeclaration, UnitReferenceTarget},
    parser::{StringPart, WhenEntry},
    type_checking::{
        CallableResultSource, ParameterMode, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitCallableSignature, UnitCallableTarget, UnitTypeRefId,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LexicalTake {
    pub(super) local: UnitSymbolId,
    pub(super) origin: Span,
    pub(super) exit: UnitDropPoint,
    calls: [UnitExpressionId; 2],
    retained_read: UnitExpressionId,
    retained_receiver: UnitExpressionId,
    retained_root: UnitSymbolId,
    retained_case: UnitTypeId,
    retained_field: UnitSymbolId,
    retained_type: UnitTypeId,
}

// No unknown resource classifier is promoted globally. Only this concrete
// builtin Result root may enter the dedicated observation.
pub(in super::super) fn root_type(
    checker: &Checker<'_>,
    ty: UnitTypeId,
) -> Option<(
    crate::name_resolution::DeclarationId,
    UnitTypeId,
    UnitTypeId,
)> {
    let typed = checker.typed;
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = typed.types().get(ty)?
    else {
        return None;
    };
    let [ok, err] = arguments.as_slice() else {
        return None;
    };
    let int = typed.types().builtin(BuiltinType::Int)?;
    if *declaration != checker.names.builtin_result_declaration()?
        || *err != typed.types().builtin(BuiltinType::String)?
        || typed.copyability(ty) != Copyability::MoveOnly
        || typed.is_resource_type(ty).is_some()
        || !matches!(typed.types().get(*ok), Some(UnitTypeKind::Function {
            move_only: true, parameters, return_type,
        }) if parameters.is_empty() && *return_type == int)
    {
        return None;
    }
    Some((*declaration, *ok, *err))
}

fn expr(checker: &Checker<'_>, stmt: StatementId) -> Option<ExpressionId> {
    let Statement::Expression { expression } =
        checker.parsed.ast().statements().get(stmt).ok()?.payload()
    else {
        return None;
    };
    Some(*expression)
}

fn source_name(checker: &Checker<'_>, expr: ExpressionId, symbol: UnitSymbolId) -> Option<()> {
    let node = checker.parsed.ast().expressions().get(expr).ok()?;
    (matches!(node.payload(), Expression::Name) && checker.reference_symbol(node.span())? == symbol)
        .then_some(())
}

fn only_interpolations<const N: usize>(
    checker: &Checker<'_>,
    output: ExpressionId,
) -> Option<[ExpressionId; N]> {
    let operand = partial_resource::completed_output_operand(checker, output)?;
    let ast = checker.parsed.ast();
    let Expression::String { parts } = ast.expressions().get(operand).ok()?.payload() else {
        return None;
    };
    let mut actual = Vec::with_capacity(N);
    for part in parts {
        match part {
            StringPart::Text(_) => {}
            StringPart::Interpolation { expression, .. } if actual.len() < N => {
                actual.push(*expression)
            }
            _ => return None,
        }
    }
    actual.try_into().ok()
}

fn call(checker: &Checker<'_>, id: ExpressionId, local: UnitSymbolId) -> Option<UnitExpressionId> {
    let ast = checker.parsed.ast();
    let Expression::Call {
        callee, arguments, ..
    } = ast.expressions().get(id).ok()?.payload()
    else {
        return None;
    };
    let id = checker.unit_expression(id);
    let desc = checker.typed.call(id)?;
    source_name(checker, *callee, local)?;
    if !arguments.is_empty()
        || !desc.arguments().is_empty()
        || desc.expression() != id
        || desc.target() != UnitCallTarget::FunctionValue
        || desc.receiver().is_some()
        || desc.aborts()
        || desc.result_source() != CallableResultSource::Owned
        || Some(desc.return_type()) != checker.typed.types().builtin(BuiltinType::Int)
        || checker.call_dispatch.get(&id) != Some(&true)
        || !checker.entered_calls.contains(&id)
    {
        return None;
    }
    Some(id)
}

pub(super) fn observe(
    checker: &Checker<'_>,
    control: ExpressionId,
    (consumed, retained, take): (usize, usize, ExpressionId),
    root: &OwnedValue,
) -> Option<LexicalTake> {
    if (consumed, retained) != (0, 1) || root.scope_depth != 1 {
        return None;
    }
    let ast = checker.parsed.ast();
    let typed = checker.typed;
    let (declaration, ok, err) = root_type(checker, typed.symbol_type(root.symbol)?)?;
    let Expression::When {
        subject: Some(subject),
        entries,
        ..
    } = ast.expressions().get(control).ok()?.payload()
    else {
        return None;
    };
    let [yes, no] = entries.as_slice() else {
        return None;
    };
    let root_ty = typed.symbol_type(root.symbol)?;
    source_name(checker, *subject, root.symbol)?;
    if typed.expression_type(checker.unit_expression(*subject))? != root_ty
        || typed.when_closed_after(checker.unit_expression(control)) != Some(2)
        || yes.else_span.is_some()
        || no.else_span.is_some()
    {
        return None;
    }
    let nominal = typed.signatures().declaration(declaration)?.nominal()?;
    let [ok_param, err_param] = nominal.type_parameters() else {
        return None;
    };
    if nominal.enum_cases().len() != 2 {
        return None;
    }
    let selected_field = |entry: &WhenEntry, parameter| {
        let [
            WhenCondition::TypeTest {
                negated: false,
                type_ref,
                ..
            },
        ] = entry.conditions.as_slice()
        else {
            return None;
        };
        let case_ty = typed.type_ref_type(UnitTypeRefId::new(checker.source_unit, *type_ref))?;
        let UnitTypeKind::EnumCase { root, case } = typed.types().get(case_ty)? else {
            return None;
        };
        if *root != root_ty {
            return None;
        }
        let mut selected = nominal
            .enum_cases()
            .iter()
            .filter(|c| c.type_symbol() == *case);
        let [field] = selected.next()?.payloads() else {
            return None;
        };
        if selected.next().is_some()
            || !matches!(typed.types().get(field.ty()), Some(UnitTypeKind::TypeParameter(p)) if *p == parameter)
        {
            return None;
        }
        Some((case_ty, field.symbol()))
    };
    let (ok_case, ok_field) = selected_field(yes, *ok_param)?;
    let (err_case, err_field) = selected_field(no, *err_param)?;
    if ok_case == err_case || ok_field == err_field {
        return None;
    }
    let actual_field = |id, case_ty, field, expected| {
        let unit = checker.unit_expression(id);
        let row = typed.aggregate_projection(unit)?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = row.receiver() else {
            return None;
        };
        source_name(checker, receiver.expression(), root.symbol)?;
        (receiver.source_unit() == checker.source_unit
            && row.expression() == unit
            && row.field() == field
            && row.ty() == expected
            && typed.expression_type(unit)? == expected
            && typed.expression_type(receiver)? == case_ty)
            .then_some(receiver)
    };
    actual_field(take, ok_case, ok_field, ok)?;
    let (Statement::Block { elements } | Statement::ControlBody { elements }) =
        ast.statements().get(yes.body).ok()?.payload()
    else {
        return None;
    };
    let [binding, output, arm] = elements.as_slice() else {
        return None;
    };
    let Statement::LocalVariable { declaration } = ast.statements().get(*binding).ok()?.payload()
    else {
        return None;
    };
    let Item::Variable {
        kind: VariableKind::Val,
        initializer,
        name: marker,
        ..
    } = ast.items().get(*declaration).ok()?.payload()
    else {
        return None;
    };
    let local = *checker.marker_symbol(*marker)?;
    if local == root.symbol
        || *initializer != take
        || typed.symbol_type(local)? != ok
        || !checker.formed_owned_locals.contains(&local)
    {
        return None;
    }
    let [first, second] = only_interpolations::<2>(checker, expr(checker, *output)?)?;
    let calls = [call(checker, first, local)?, call(checker, second, local)?];
    if calls[0] == calls[1] {
        return None;
    }
    partial_resource::static_output(checker, expr(checker, *arm)?)?;
    let retained_output = match ast.statements().get(no.body).ok()?.payload() {
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            let [only] = elements.as_slice() else {
                return None;
            };
            expr(checker, *only)?
        }
        _ => expr(checker, no.body)?,
    };
    let [read] = only_interpolations::<1>(checker, retained_output)?;
    let retained_receiver = actual_field(read, err_case, err_field, err)?;
    let place = checker.place(read).ok()??;
    if place.root() != root.symbol {
        return None;
    }
    Some(LexicalTake {
        local,
        origin: marker_span(*marker),
        exit: UnitDropPoint::AfterStatement(UnitStatementId::new(checker.source_unit, yes.body)),
        calls,
        retained_read: checker.unit_expression(read),
        retained_receiver,
        retained_root: root.symbol,
        retained_case: err_case,
        retained_field: err_field,
        retained_type: err,
    })
}

// Bind the ordinary concrete signature to its actual top-level authored
// source row. An equally typed generic, imported or qualified declaration
// cannot nominate this prepared resource receiver shape.
fn concrete_source_function<'a>(
    checker: &'a Checker<'_>,
    d: &UnitDeclaration,
    return_type: UnitTypeId,
) -> Option<&'a UnitCallableSignature> {
    let typed = checker.typed;
    if d.source_unit() != checker.source_unit
        || d.kind() != SymbolKind::Function
        || !checker.parsed.roots().contains(&d.root())
    {
        return None;
    }
    let Item::Function {
        name,
        extension_receiver: None,
        type_parameters,
        parameters,
        form,
        ..
    } = checker.parsed.ast().items().get(d.root()).ok()?.payload()
    else {
        return None;
    };
    if !type_parameters.is_empty()
        || marker_span(*name) != d.name_span()
        || !matches!(
            form,
            FunctionForm::ImplicitUnitBlock(_)
                | FunctionForm::Explicit {
                    body: FunctionBody::Block(_),
                    ..
                }
        )
    {
        return None;
    }
    let row = typed.signatures().declaration(d.id())?;
    let signature = row.callable()?;
    if row.declaration() != d.id()
        || signature.target() != UnitCallableTarget::Declaration(d.id())
        || signature.name_span() != d.name_span()
        || !signature.has_body()
        || signature.receiver().is_some()
        || signature.extension_receiver_symbol().is_some()
        || !signature.type_parameters().is_empty()
        || signature.return_type() != return_type
        || signature.result_source() != CallableResultSource::Owned
        || parameters.len() != signature.parameters().len()
    {
        return None;
    }
    for (authored, checked) in parameters.iter().zip(signature.parameters()) {
        let symbol = *checker.marker_symbol(authored.name)?;
        if checked.symbol() != Some(symbol) || typed.symbol_type(symbol) != Some(checked.ty()) {
            return None;
        }
    }
    Some(signature)
}

// Seal only after the actual arm and function scopes have exited. In particular
// no m DropFact is fabricated and no ordinary deferred marker is cleared.
pub(super) fn seal(
    take: &LexicalTake,
    candidate: &Candidate,
    checker: &Checker<'_>,
    marker: UnitOwnershipDeferredFact,
    facts: &[PlannerDropFact],
) -> Option<PreparedWhenResource> {
    let ast = checker.parsed.ast();
    let typed = checker.typed;
    let root = typed.symbol_type(candidate.root)?;
    // One actual, immutable local from a resolved ordinary static call; its
    // exact containing function and complete tail are authenticated once here.
    let mut found = ast.items().iter().filter_map(|(item, node)| {
        let Item::Function {
            parameters,
            form,
            name,
            type_parameters,
            extension_receiver: None,
            ..
        } = node.payload()
        else {
            return None;
        };
        let [first, second] = parameters.as_slice() else {
            return None;
        };
        if !type_parameters.is_empty() || checker.receiver_context(*name).is_some() {
            return None;
        }
        let first = *checker.marker_symbol(first.name)?;
        let second = *checker.marker_symbol(second.name)?;
        if Some(typed.symbol_type(first)?) != typed.types().builtin(BuiltinType::Boolean)
            || Some(typed.symbol_type(second)?) != typed.types().builtin(BuiltinType::Int)
        {
            return None;
        }
        let body = match form {
            FunctionForm::ImplicitUnitBlock(body)
            | FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            } => *body,
            _ => return None,
        };
        let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
            return None;
        };
        let [local, when_stmt, tail] = elements.as_slice() else {
            return None;
        };
        if expr(checker, *when_stmt)? != candidate.control {
            return None;
        }
        let Statement::LocalVariable { declaration } = ast.statements().get(*local).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        if checker.marker_symbol(*name) != Some(&candidate.root)
            || marker_span(*name) != candidate.original
        {
            return None;
        }
        let init = checker.unit_expression(*initializer);
        let desc = typed.call(init)?;
        let UnitCallTarget::Declaration(target) = desc.target() else {
            return None;
        };
        if !desc.instance().type_arguments().is_empty()
            || desc.expression() != init
            || desc.receiver().is_some()
            || desc.aborts()
            || desc.result_source() != CallableResultSource::Owned
            || desc.return_type() != root
            || checker.call_dispatch.get(&init) != Some(&true)
            || !checker.entered_calls.contains(&init)
        {
            return None;
        }
        let source = desc.source_arguments(checker.parsed)?;
        let [selector, owned] = source.as_slice() else {
            return None;
        };
        let [selector_row, owned_row] = desc.arguments() else {
            return None;
        };
        if selector_row.argument_index() != 0
            || selector_row.parameter_index() != 0
            || selector_row.mode() != ParameterMode::Borrow
            || owned_row.argument_index() != 1
            || owned_row.parameter_index() != 1
            || owned_row.mode() != ParameterMode::Value
        {
            return None;
        }
        let maker = checker.names.index().declarations().get(target.index())?;
        if maker.id() != target {
            return None;
        }
        let signature = concrete_source_function(checker, maker, root)?;
        let [bool_param, owner_param] = signature.parameters() else {
            return None;
        };
        if bool_param.mode() != ParameterMode::Borrow
            || bool_param.ty() != typed.types().builtin(BuiltinType::Boolean)?
            || bool_param.ty() != selector_row.parameter_type()
            || owner_param.mode() != ParameterMode::Value
            || owner_param.ty() != owned_row.parameter_type()
        {
            return None;
        }
        let Expression::Call { callee, .. } = ast.expressions().get(*initializer).ok()?.payload()
        else {
            return None;
        };
        let callee_node = ast.expressions().get(*callee).ok()?;
        let [reference] = checker
            .names
            .references_at(checker.source_unit, callee_node.span())
        else {
            return None;
        };
        if !matches!(callee_node.payload(), Expression::Name)
            || reference.target() != &UnitReferenceTarget::Declaration(target)
        {
            return None;
        }
        source_name(checker, selector.value, first)?;
        if [selector, owned].iter().any(|arg| {
            arg.named_prefix.is_some()
                || arg.mode_marker.is_some()
                || !checker
                    .completed_arguments
                    .contains(&checker.unit_expression(arg.value))
        }) {
            return None;
        }
        let construction = typed.construction(checker.unit_expression(owned.value))?;
        if construction.expression() != checker.unit_expression(owned.value)
            || typed.expression_type(construction.expression())? != owned_row.parameter_type()
            || typed.is_resource_type(owned_row.parameter_type()) != Some(true)
        {
            return None;
        }
        let Expression::Call { arguments, .. } = ast.expressions().get(owned.value).ok()?.payload()
        else {
            return None;
        };
        let [value] = arguments.as_slice() else {
            return None;
        };
        source_name(checker, value.value, second)?;
        let tail = expr(checker, *tail)?;
        partial_resource::static_output(checker, tail)?;
        Some((item, body, tail))
    });
    let (item, body, tail) = found.next()?;
    if found.next().is_some() {
        return None;
    }
    let declarations = checker.names.index().declarations();
    let start =
        declarations.partition_point(|d| d.source_unit().index() < checker.source_unit.index());
    let mut callers = declarations[start..]
        .iter()
        .take_while(|d| d.source_unit() == checker.source_unit)
        .filter(|d| d.root() == item);
    let caller = callers.next()?;
    if callers.next().is_some() {
        return None;
    }
    let caller_signature =
        concrete_source_function(checker, caller, typed.types().builtin(BuiltinType::Unit)?)?;
    let [flag, number] = caller_signature.parameters() else {
        return None;
    };
    if flag.mode() != ParameterMode::Borrow
        || number.mode() != ParameterMode::Borrow
        || flag.ty() != typed.types().builtin(BuiltinType::Boolean)?
        || number.ty() != typed.types().builtin(BuiltinType::Int)?
    {
        return None;
    }
    let exit = UnitDropPoint::AfterStatement(UnitStatementId::new(checker.source_unit, body));
    let mut local_rows = facts
        .iter()
        .filter(|fact| matches!(fact.target(),PlannerDropTarget::Named(s) if s==take.local));
    let wanted = UnitDropFact::new(take.exit, UnitDropTarget::Named(take.local), take.origin);
    if local_rows.next()?.into_unit(checker.source_unit) != wanted
        || local_rows.next().is_some()
        || facts.iter().any(|f| {
            matches!(f.target(), PlannerDropTarget::Named(s) if s==candidate.root)
                || f.point().into_unit(checker.source_unit) == exit
        })
    {
        return None;
    }
    Some(PreparedWhenResource {
        marker,
        callable: UnitItemId::new(checker.source_unit, item),
        root: candidate.root,
        original: candidate.original,
        resource: root,
        result_test: None,
        bound_test: None,
        consumed: candidate.consumed,
        retained: candidate.retained,
        payload: checker.unit_expression(candidate.take),
        continuation: checker.unit_expression(tail),
        following_outputs: Box::new([]),
        exit,
        prior: Box::new([]),
        lexical_callable: Some(take.clone()),
    })
}

impl LexicalTake {
    pub(super) fn matches(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
        drops: &[UnitDropFact],
        root: UnitSymbolId,
    ) -> bool {
        let wanted = UnitDropFact::new(self.exit, UnitDropTarget::Named(self.local), self.origin);
        let mut rows = drops.iter().filter(|fact| fact.target() == wanted.target());
        rows.next() == Some(&wanted)
            && rows.next().is_none()
            && self.calls[0] != self.calls[1]
            && self.calls.iter().all(|&id| {
                id.source_unit() == self.local.source_unit()
                    && typed.call(id).is_some_and(|desc| {
                        desc.expression() == id
                            && desc.target() == UnitCallTarget::FunctionValue
                            && desc.arguments().is_empty()
                            && desc.receiver().is_none()
                    })
            })
            && self.retained_read.source_unit() == self.local.source_unit()
            && self.retained_receiver.source_unit() == self.local.source_unit()
            && self.retained_root == root
            && root.source_unit() == self.local.source_unit()
            && matches!(typed.types().get(self.retained_case),
                Some(UnitTypeKind::EnumCase{root:ty,..}) if typed.symbol_type(root)==Some(*ty))
            && typed.expression_type(self.retained_read) == Some(self.retained_type)
            && typed.expression_type(self.retained_receiver) == Some(self.retained_case)
            && typed
                .aggregate_projection(self.retained_read)
                .is_some_and(|row| {
                    row.expression() == self.retained_read
                        && row.receiver()
                            == UnitAggregateProjectionReceiver::Expression(self.retained_receiver)
                        && row.field() == self.retained_field
                        && row.ty() == self.retained_type
                })
    }
}
