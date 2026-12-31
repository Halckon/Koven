//! Source nomination for the narrow immutable direct-field family. The final
//! ordinary view, actual worklist, layout and body consume this receipt.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    parser::{ClassifierKind, NameMarker},
    type_checking::{
        BuiltinType, Copyability, ParameterMode, StringOperationKind, UnitAggregateProjectionKind,
    },
};

#[derive(Debug)]
pub(in crate::ssa) struct OrdinaryAuthority {
    pub(super) source: Request,
    pub(super) auth: AuthenticatedSource,
    /// Exact source-qualified (projection, invocation) pairs in source order.
    pub(super) invocations: Vec<(UnitExpressionId, UnitExpressionId)>,
}

struct Context<'a> {
    file: &'a ParsedFile,
    names: &'a ValidatedCompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    owned: &'a lang_frontend::ownership_checking::CompilationUnitOwnership,
    source: SourceUnitId,
}
impl Context<'_> {
    fn id(&self, id: ExpressionId) -> UnitExpressionId {
        UnitExpressionId::new(self.source, id)
    }
    fn expr(&self, id: ExpressionId) -> Option<&Expression> {
        Some(self.file.ast().expressions().get(id).ok()?.payload())
    }
    fn symbol(&self, id: UnitSymbolId) -> Option<&lang_frontend::name_resolution::Symbol> {
        if id.source_unit() != self.source {
            return None;
        }
        let resolution = self
            .names
            .names()
            .source_units()
            .get(self.source.index())?
            .resolution();
        let row = resolution.symbols().get(id.symbol().index())?;
        (row.id() == id.symbol() && !row.is_synthetic()).then_some(row)
    }
    fn reference(&self, id: ExpressionId) -> Option<UnitSymbolId> {
        if !matches!(self.expr(id)?, Expression::Name) {
            return None;
        }
        let span = self.file.ast().expressions().get(id).ok()?.span();
        let [row] = self.names.names().references_at(self.source, span) else {
            return None;
        };
        match row.target() {
            UnitReferenceTarget::Symbol(symbol)
                if self.symbol(*symbol)?.kind() == SymbolKind::Variable =>
            {
                Some(*symbol)
            }
            _ => None,
        }
    }
    fn local(&self, stmt: StatementId) -> Option<(UnitSymbolId, UnitExpressionId)> {
        let ast = self.file.ast();
        let Statement::LocalVariable { declaration } = ast.statements().get(stmt).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(marker),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let resolution = self
            .names
            .names()
            .source_units()
            .get(self.source.index())?
            .resolution();
        let [row] = resolution
            .symbols()
            .iter()
            .filter(|r| {
                !r.is_synthetic() && r.kind() == SymbolKind::Variable && r.span() == *marker
            })
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        Some((
            UnitSymbolId::new(self.source, row.id()),
            self.id(*initializer),
        ))
    }
    fn immutable_class(&self, declaration: DeclarationId) -> Option<(UnitSymbolId, UnitTypeId)> {
        let row = self
            .names
            .names()
            .index()
            .declarations()
            .get(declaration.index())?;
        if row.id() != declaration
            || row.source_unit() != self.source
            || row.kind() != SymbolKind::Classifier
        {
            return None;
        }
        let classifier_symbol = self.symbol(self.names.names().declaration_symbol(declaration)?)?;
        let resolution = self
            .names
            .names()
            .source_units()
            .get(self.source.index())?
            .resolution();
        let scope = resolution.scopes().get(classifier_symbol.scope().index())?;
        if classifier_symbol.kind() != SymbolKind::Classifier
            || classifier_symbol.span() != row.name_span()
            || scope.kind() != ScopeKind::File
            || scope.parent().is_some()
        {
            return None;
        }
        let Item::Classifier(classifier) = self.file.ast().items().get(row.root()).ok()?.payload()
        else {
            return None;
        };
        if !matches!(classifier.kind, ClassifierKind::Class { .. })
            || !classifier.type_parameters.is_empty()
            || !classifier.supertypes.is_empty()
        {
            return None;
        }
        let [syntax_field] = classifier.primary_constructor.as_ref()?.fields.as_slice() else {
            return None;
        };
        let NameMarker::Present(marker) = syntax_field.name else {
            return None;
        };
        let nominal = self
            .typed
            .signatures()
            .declaration(declaration)?
            .nominal()?;
        let [field] = nominal.fields() else {
            return None;
        };
        let field_record = self.symbol(field.symbol())?;
        (syntax_field.kind == VariableKind::Val
            && nominal.kind() == NominalKind::Class
            && nominal.type_parameters().is_empty()
            && nominal.members().is_empty()
            && nominal.companion_members().is_empty()
            && field_record.kind() == SymbolKind::Field
            && field_record.span() == marker)
            .then_some((field.symbol(), field.ty()))
    }
    fn nominal(&self, ty: UnitTypeId) -> Option<DeclarationId> {
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.typed.types().get(ty)?
        else {
            return None;
        };
        arguments.is_empty().then_some(*declaration)
    }
    fn observable_resource(&self, declaration: DeclarationId, ty: UnitTypeId) -> Option<()> {
        let deinit = self
            .typed
            .signatures()
            .declaration(declaration)?
            .nominal()?
            .deinit()?;
        (self.nominal(ty) == Some(declaration)
            && self.typed.copyability(ty) == Copyability::MoveOnly
            && self.typed.is_resource_type(ty) == Some(true)
            && deinit.owner() == declaration
            && deinit.receiver_type() == ty)
            .then_some(())
    }
    fn constructor(
        &self,
        id: UnitExpressionId,
        kind: ConstructionDeliveryKind,
    ) -> Option<(DeclarationId, UnitTypeId, UnitSymbolId, UnitExpressionId)> {
        if id.source_unit() != self.source {
            return None;
        }
        let [ctor] = self
            .typed
            .constructions()
            .iter()
            .filter(|row| row.expression() == id)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let UnitConstructionTarget::Nominal(decl) = ctor.target() else {
            return None;
        };
        let (field, field_ty) = self.immutable_class(decl)?;
        let Expression::Call { arguments, .. } = self.expr(id.expression())? else {
            return None;
        };
        let [syntax] = arguments.as_slice() else {
            return None;
        };
        let [arg] = ctor.arguments() else {
            return None;
        };
        let result = ctor.result_type();
        if syntax.named_prefix.is_some()
            || syntax.mode_marker.is_some()
            || self.nominal(result) != Some(decl)
            || !ctor.instance().type_arguments().is_empty()
            || self.typed.expression_type(id) != Some(result)
            || arg.argument() != self.id(syntax.value)
            || self.typed.expression_type(arg.argument()) != Some(field_ty)
            || (
                arg.parameter_index(),
                arg.evaluation_index(),
                arg.parameter_symbol(),
                arg.parameter_type(),
            ) != (0, 0, Some(field), field_ty)
        {
            return None;
        }
        let [plan] = self
            .owned
            .construction_plans()
            .iter()
            .filter(|plan| plan.construction() == id)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let [delivery] = plan.deliveries() else {
            return None;
        };
        let obligation = plan.root_obligation()?;
        (plan.target() == ctor.target()
            && plan.terminating_operand().is_none()
            && (
                delivery.construction(),
                delivery.argument(),
                delivery.parameter_index(),
                delivery.parameter_symbol(),
                delivery.evaluation_index(),
                delivery.kind(),
            ) == (id, arg.argument(), 0, Some(field), 0, kind)
            && obligation.construction() == id
            && obligation.result_type() == result
            && obligation.kind() == ConstructionRootKind::HeapOwner)
            .then_some((decl, result, field, arg.argument()))
    }
    fn member_read(&self, id: UnitExpressionId, owner: UnitSymbolId) -> Option<UnitTypeId> {
        if id.source_unit() != self.source {
            return None;
        }
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = self.expr(id.expression())?
        else {
            return None;
        };
        let owner_ty = self.typed.symbol_type(owner)?;
        let (field, ty) = self.immutable_class(self.nominal(owner_ty)?)?;
        let [projected] = self
            .typed
            .aggregate_projections()
            .iter()
            .filter(|row| row.expression() == id)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        if self.reference(*receiver) != Some(owner)
            || self.typed.expression_type(self.id(*receiver)) != Some(owner_ty)
            || projected.kind() != UnitAggregateProjectionKind::Field
            || projected.receiver()
                != UnitAggregateProjectionReceiver::Expression(self.id(*receiver))
            || projected.field() != field
            || projected.ty() != ty
            || self.typed.expression_type(id) != Some(ty)
        {
            return None;
        }
        Some(ty)
    }
    fn copyable_scalar(&self, ty: UnitTypeId) -> bool {
        self.typed.copyability(ty) == Copyability::Copyable
            && matches!(
                self.typed.types().get(ty),
                Some(UnitTypeKind::Builtin(
                    BuiltinType::Byte
                        | BuiltinType::Short
                        | BuiltinType::Int
                        | BuiltinType::Long
                        | BuiltinType::UByte
                        | BuiltinType::UShort
                        | BuiltinType::UInt
                        | BuiltinType::ULong
                        | BuiltinType::Float
                        | BuiltinType::Double
                        | BuiltinType::Boolean
                        | BuiltinType::Char
                ))
            )
    }
    fn copy_read(&self, id: UnitExpressionId, owner: UnitSymbolId) -> Option<()> {
        (self.copyable_scalar(self.member_read(id, owner)?)).then_some(())
    }
    fn capture_read(
        &self,
        formation: UnitExpressionId,
        id: UnitExpressionId,
        owner: UnitSymbolId,
    ) -> Option<UnitTypeId> {
        let ty = self.member_read(id, owner)?;
        let Expression::Member { receiver, .. } = self.expr(id.expression())? else {
            return None;
        };
        let span = self.file.ast().expressions().get(*receiver).ok()?.span();
        let [capture] = self.owned.captures_of(formation).collect::<Vec<_>>()[..] else {
            return None;
        };
        (capture.source() == UnitClosureCaptureSource::Symbol(owner)
            && capture.mode() == ClosureCaptureMode::Owned
            && capture.effect() == ClosureCaptureEffect::Move
            && capture.borrow_kind().is_none()
            && self.typed.symbol_type(owner) == Some(capture.ty())
            && capture.reference_span() == span)
            .then_some(ty)
    }
    fn capture_copy_read(
        &self,
        formation: UnitExpressionId,
        id: UnitExpressionId,
        owner: UnitSymbolId,
    ) -> Option<()> {
        (self.copyable_scalar(self.capture_read(formation, id, owner)?)).then_some(())
    }
    fn result_body(
        &self,
        formation: UnitExpressionId,
        owner: UnitSymbolId,
        result: UnitTypeId,
    ) -> Option<()> {
        let Expression::Lambda {
            move_span: Some(_),
            parameters,
            body,
            ..
        } = self.expr(formation.expression())?
        else {
            return None;
        };
        if !parameters.is_empty() {
            return None;
        }
        let Statement::LambdaBody { elements } =
            self.file.ast().statements().get(*body).ok()?.payload()
        else {
            return None;
        };
        let [stmt] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } =
            self.file.ast().statements().get(*stmt).ok()?.payload()
        else {
            return None;
        };
        let id = self.id(*expression);
        if self.typed.expression_type(id) != Some(result) {
            return None;
        }
        match self.typed.copyability(result) {
            Copyability::Copyable => self.capture_copy_read(formation, id, owner),
            Copyability::MoveOnly => {
                if let Some(effect) = self.owned.string_effect(id) {
                    return (effect.expression() == id
                        && effect.kind() == StringOperationKind::Clone
                        && effect.result_type() == result
                        && self.typed.types().builtin(BuiltinType::String) == Some(result)
                        && effect.receiver_type() == result
                        && self.capture_read(formation, effect.receiver(), owner) == Some(result)
                        && self
                            .owned
                            .string_clone_loan_ends()
                            .iter()
                            .filter(|end| {
                                end.loan().call() == id
                                    && end.loan().argument() == effect.receiver()
                                    && matches!(end.loan().target(), lang_frontend::ownership_checking::UnitLoanTarget::Place(place)
                                        if place.root() == owner
                                            && place.as_field_path().is_some_and(|fields| fields.len() == 1 && Some(fields[0]) == self.typed.aggregate_projection(effect.receiver()).map(|p| p.field())))
                                    && end.loan().kind()
                                        == lang_frontend::ownership_checking::LoanKind::Shared
                                    && end.point() == UnitDropPoint::CallReturn(id)
                            })
                            .count()
                            == 1)
                        .then_some(());
                }
                if let Expression::String { parts } = self.expr(*expression)? {
                    let mut reads = 0;
                    for part in parts {
                        match part {
                            StringPart::Text(_) => {}
                            StringPart::Interpolation { expression, .. } => {
                                self.capture_copy_read(formation, self.id(*expression), owner)?;
                                reads += 1;
                            }
                            StringPart::Error(_) => return None,
                        }
                    }
                    return (reads == 1
                        && self.typed.types().builtin(BuiltinType::String) == Some(result))
                    .then_some(());
                }
                // A newly formed owner is distinct even if its nominal type
                // equals the captured owner. The actual operand is a copy of
                // a field, never a move from the immutable environment.
                let (decl, ty, _, operand) =
                    self.constructor(id, ConstructionDeliveryKind::Copy)?;
                if ty != result {
                    return None;
                }
                self.observable_resource(decl, ty)?;
                self.capture_copy_read(formation, operand, owner)
            }
            _ => None,
        }
    }
    fn print_arg(&self, stmt: StatementId) -> Option<(UnitExpressionId, ExpressionId)> {
        let Statement::Expression { expression } =
            self.file.ast().statements().get(stmt).ok()?.payload()
        else {
            return None;
        };
        let id = self.id(*expression);
        let descriptor = self.typed.call(id)?;
        if !descriptor.prints_line()
            || descriptor.aborts()
            || self.owned.call_may_dispatch(id) != Some(true)
        {
            return None;
        }
        let Expression::Call { arguments, .. } = self.expr(*expression)? else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let [typed_arg] = descriptor.arguments() else {
            return None;
        };
        let string = self.typed.types().builtin(BuiltinType::String)?;
        if arg.named_prefix.is_some()
            || arg.mode_marker.is_some()
            || descriptor.expression() != id
            || descriptor.receiver().is_some()
            || descriptor.return_type() != self.typed.types().builtin(BuiltinType::Unit)?
            || !matches!(
                descriptor.target(),
                UnitCallTarget::External(_) | UnitCallTarget::Declaration(_)
            )
            || (
                typed_arg.argument_index(),
                typed_arg.parameter_index(),
                typed_arg.mode(),
                typed_arg.parameter_type(),
            ) != (0, 0, ParameterMode::Borrow, string)
            || self.typed.expression_type(self.id(arg.value)) != Some(string)
        {
            return None;
        }
        Some((id, arg.value))
    }
    fn invocation(
        &self,
        id: UnitExpressionId,
        holder: UnitSymbolId,
        field: UnitSymbolId,
        field_ty: UnitTypeId,
        return_type: UnitTypeId,
    ) -> Option<(UnitExpressionId, UnitExpressionId)> {
        let Expression::Call {
            callee, arguments, ..
        } = self.expr(id.expression())?
        else {
            return None;
        };
        let projection = self.id(*callee);
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = self.expr(*callee)?
        else {
            return None;
        };
        let [read] = self
            .typed
            .aggregate_projections()
            .iter()
            .filter(|row| row.expression() == projection)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let [call] = self
            .typed
            .calls()
            .iter()
            .filter(|row| row.expression() == id)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        if !arguments.is_empty()
            || self.reference(*receiver) != Some(holder)
            || read.receiver() != UnitAggregateProjectionReceiver::Expression(self.id(*receiver))
            || read.kind() != UnitAggregateProjectionKind::Field
            || self.member_read(projection, holder) != Some(field_ty)
            || read.field() != field
            || read.ty() != field_ty
            || call.target() != UnitCallTarget::FunctionValue
            || call.receiver().is_some()
            || !call.instance().type_arguments().is_empty()
            || call.aborts()
            || !call.arguments().is_empty()
            || call.return_type() != return_type
            || self.typed.expression_type(id) != Some(return_type)
            || call.result_source() != lang_frontend::type_checking::CallableResultSource::Owned
            || self.owned.call_may_dispatch(id) != Some(true)
        {
            return None;
        }
        let mut loans = self.owned.loans().iter().filter(|loan| loan.call() == id);
        if let Some(loan) = loans.next() {
            if loans.next().is_some()
                || loan.kind() != lang_frontend::ownership_checking::LoanKind::Shared
                || loan.argument() != projection
                || !matches!(loan.target(), lang_frontend::ownership_checking::UnitLoanTarget::Place(place)
                    if place.root() == holder && place.as_field_path() == Some(&[field][..]))
            {
                return None;
            }
        }
        Some((projection, id))
    }
}

pub(in crate::ssa) fn nominate(
    view: &OwnedCompilationUnitView<'_, '_>,
    caller: DeclarationId,
) -> Option<OrdinaryAuthority> {
    let names = view.names();
    let typed = view.types();
    let owned = view.ownership();
    let row = names.names().index().declarations().get(caller.index())?;
    if row.id() != caller || row.kind() != SymbolKind::Function {
        return None;
    }
    let source = row.source_unit();
    let files = parsed_by_source_unit(view.inputs(), names).ok()?;
    let file = *files.get(source.index())?;
    let source_row = names.names().index().source_units().get(source.index())?;
    if source_row.id() != source || file.source_id() != source_row.source_id() {
        return None;
    }
    let symbol = names.names().declaration_symbol(caller)?;
    let resolution = names
        .names()
        .source_units()
        .get(source.index())?
        .resolution();
    let record = resolution.symbols().get(symbol.symbol().index())?;
    let scope = resolution.scopes().get(record.scope().index())?;
    if symbol.source_unit() != source
        || record.id() != symbol.symbol()
        || record.is_synthetic()
        || record.kind() != SymbolKind::Function
        || record.span() != row.name_span()
        || scope.kind() != ScopeKind::File
        || scope.parent().is_some()
    {
        return None;
    }
    let ctx = Context {
        file,
        names,
        typed,
        owned,
        source,
    };
    let ast = file.ast();
    let Item::Function {
        extension_receiver: None,
        type_parameters,
        parameters,
        form,
        ..
    } = ast.items().get(row.root()).ok()?.payload()
    else {
        return None;
    };
    if !type_parameters.is_empty()
        || !parameters.is_empty()
        || typed
            .signatures()
            .declaration(caller)?
            .callable()?
            .return_type()
            != typed.types().builtin(BuiltinType::Unit)?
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
    let [capture_stmt, holder_stmt, middle @ .., tail] = elements.as_slice() else {
        return None;
    };
    if !(1..=4).contains(&middle.len()) {
        return None;
    }
    let (captured, resource_ctor) = ctx.local(*capture_stmt)?;
    let (holder, constructor) = ctx.local(*holder_stmt)?;
    if captured == holder
        || ![captured, holder]
            .iter()
            .all(|id| owned.formed_owned_locals().contains(id))
    {
        return None;
    }
    let resource = typed.construction(resource_ctor)?;
    let [seed] = resource.arguments() else {
        return None;
    };
    let seed_ty = typed.expression_type(seed.argument())?;
    let scalar_literal = ctx.copyable_scalar(seed_ty)
        && matches!(
            ctx.expr(seed.argument().expression())?,
            Expression::Literal(_)
        );
    let string_literal = typed.types().builtin(BuiltinType::String) == Some(seed_ty)
        && matches!(ctx.expr(seed.argument().expression())?, Expression::String { parts }
            if matches!(parts.as_slice(), [StringPart::Text(_)]));
    if !scalar_literal && !string_literal {
        return None;
    }
    // A literal is a delivered temporary even when its type is Copyable.
    // Copy describes a copy from a place, as in Fresh(d.n), not this seed.
    let (resource_decl, resource_ty, _, _) =
        ctx.constructor(resource_ctor, ConstructionDeliveryKind::DeliverTemporary)?;
    ctx.observable_resource(resource_decl, resource_ty)?;
    if typed.symbol_type(captured) != Some(resource_ty) {
        return None;
    }
    let (holder_declaration, holder_type, field, formation) =
        ctx.constructor(constructor, ConstructionDeliveryKind::DeliverTemporary)?;
    let ctor = typed.construction(constructor)?;
    let [arg] = ctor.arguments() else {
        return None;
    };
    let field_ty = arg.parameter_type();
    if resource_decl == holder_declaration
        || typed.symbol_type(holder) != Some(holder_type)
        || typed
            .signatures()
            .declaration(holder_declaration)?
            .nominal()?
            .has_deinit()
    {
        return None;
    }
    let Some(UnitTypeKind::Function {
        move_only: true,
        parameters,
        return_type,
    }) = typed.types().get(field_ty)
    else {
        return None;
    };
    if !parameters.is_empty() {
        return None;
    }
    let result = *return_type;
    ctx.result_body(formation, captured, result)?;
    let (_, tail_arg) = ctx.print_arg(*tail)?;
    if !matches!(ctx.expr(tail_arg)?,Expression::String{parts} if matches!(parts.as_slice(),[StringPart::Text(_)]))
    {
        return None;
    }
    let lexical_exit = UnitStatementId::new(source, body);
    let [(holder_drop_ordinal, _)] = owned
        .drops()
        .iter()
        .enumerate()
        .filter(|(_, drop)| drop.target() == UnitDropTarget::Named(holder))
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let mut result_bindings = Vec::new();
    let mut resource_drops = Vec::new();
    let mut invocations = Vec::new();
    let mut pending = middle;
    while let [stmt, rest @ ..] = pending {
        if let Some((binding, call)) = ctx.local(*stmt) {
            let print = rest.first()?;
            let (print_call, arg) = ctx.print_arg(*print)?;
            if typed.symbol_type(binding) != Some(result)
                || binding == holder
                || binding == captured
                || result_bindings.contains(&binding)
            {
                return None;
            }
            result_bindings.push(binding);
            let string_result = typed.types().builtin(BuiltinType::String) == Some(result);
            if typed.copyability(result) == Copyability::MoveOnly {
                if !owned.formed_owned_locals().contains(&binding)
                    || owned
                        .drops()
                        .iter()
                        .any(|drop| drop.target() == UnitDropTarget::Temporary(call))
                {
                    return None;
                }
                let [(ordinal, drop)] = owned
                    .drops()
                    .iter()
                    .enumerate()
                    .filter(|(_, drop)| drop.target() == UnitDropTarget::Named(binding))
                    .collect::<Vec<_>>()[..]
                else {
                    return None;
                };
                if drop.is_conditional_temporary()
                    || drop.value_origin() != ctx.symbol(binding)?.span()
                    || ordinal >= holder_drop_ordinal
                {
                    return None;
                }
                if string_result {
                    if ctx.reference(arg) != Some(binding)
                        || drop.point() != UnitDropPoint::CallReturn(print_call)
                    {
                        return None;
                    }
                    let [loan] = owned
                        .loans()
                        .iter()
                        .filter(|loan| loan.call() == print_call && loan.argument() == ctx.id(arg))
                        .collect::<Vec<_>>()[..]
                    else {
                        return None;
                    };
                    if loan.kind() != lang_frontend::ownership_checking::LoanKind::Shared
                        || !matches!(loan.target(), lang_frontend::ownership_checking::UnitLoanTarget::Place(place)
                            if place.root() == binding && place.is_root())
                    {
                        return None;
                    }
                } else {
                    ctx.observable_resource(ctx.nominal(result)?, result)?;
                    if drop.point() != UnitDropPoint::AfterStatement(lexical_exit) {
                        return None;
                    }
                    resource_drops.push(ordinal);
                }
            }
            if !string_result {
                let Expression::String { parts } = ctx.expr(arg)? else {
                    return None;
                };
                let [StringPart::Interpolation { expression, .. }] = parts.as_slice() else {
                    return None;
                };
                if if typed.copyability(result) == Copyability::Copyable {
                    ctx.reference(*expression) != Some(binding)
                } else {
                    ctx.copy_read(ctx.id(*expression), binding).is_none()
                } {
                    return None;
                }
            }
            invocations.push(ctx.invocation(call, holder, field, field_ty, result)?);
            pending = &pending[2..];
        } else {
            let (_, arg) = ctx.print_arg(*stmt)?;
            let Expression::String { parts } = ctx.expr(arg)? else {
                return None;
            };
            let [StringPart::Interpolation { expression, .. }] = parts.as_slice() else {
                return None;
            };
            if typed.copyability(result) != Copyability::Copyable {
                return None;
            }
            invocations.push(ctx.invocation(
                ctx.id(*expression),
                holder,
                field,
                field_ty,
                result,
            )?);
            pending = rest;
        }
        if invocations.len() > 2 {
            return None;
        }
    }
    if !resource_drops.windows(2).all(|rows| rows[0] > rows[1])
        || invocations.iter().enumerate().any(|(i, (p, call))| {
            invocations[..i]
                .iter()
                .any(|(earlier_p, earlier_call)| earlier_p == p || earlier_call == call)
        })
    {
        return None;
    }
    let &(projection, invoke) = invocations.first()?;
    let request = Request {
        caller,
        captured,
        resource_ctor,
        holder,
        holder_type,
        holder_declaration,
        field,
        formation,
        constructor,
        projection,
        invoke,
        lexical_exit,
    };
    let auth = authenticate_request(view, request, true).ok()?;
    Some(OrdinaryAuthority {
        source: request,
        auth,
        invocations,
    })
}
