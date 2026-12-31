//! Source-qualified identities shared by borrowed enum admission and emission.
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::DeclarationId,
    name_resolution::UnitSymbolId,
    parser::{Expression, WhenCondition},
    type_checking::{
        Copyability, IntrinsicTypeConstructor, NominalKind, ParameterMode,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitExpressionId, UnitTypeId, UnitTypeKind, UnitTypeRefId,
    },
};

use super::RefineInputs;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Case {
    pub(super) symbol: UnitSymbolId,
    pub(super) root: UnitTypeId,
    pub(super) case: UnitSymbolId,
}

#[derive(Clone, Copy)]
pub(super) struct CaseField {
    pub(super) case: Case,
    pub(super) index: usize,
}

impl RefineInputs<'_> {
    fn box_canonical(&self, ty: UnitTypeId) -> UnitTypeId {
        self.concrete(ty).unwrap_or(ty)
    }

    fn borrowed_enum_name(&self, id: UnitExpressionId) -> Option<UnitSymbolId> {
        if id.source_unit() != self.source_unit {
            return None;
        }
        let mut expression = id.expression();
        let nodes = self.parsed.ast().expressions();
        loop {
            let node = nodes.get(expression).ok()?;
            match node.payload() {
                Expression::Group { expression: inner } => expression = *inner,
                Expression::This => {
                    let receiver = self.receiver?;
                    return self
                        .lent_enum_this(self.box_canonical(receiver.ty))
                        .map(|(_, symbol)| symbol);
                }
                Expression::Name => {
                    let span = node.span();
                    return self.references.get(&(span.start(), span.end())).copied();
                }
                _ => return None,
            }
        }
    }

    /// A nominal identity for an implicit or explicit shared receiver, never a local binding.
    pub(super) fn lent_enum_this(&self, root: UnitTypeId) -> Option<(DeclarationId, UnitSymbolId)> {
        let receiver = self.receiver?;
        if receiver.mode == ParameterMode::Value || self.box_canonical(receiver.ty) != root {
            return None;
        }
        let signature = self.typed.signatures().declaration(receiver.owner)?;
        (signature.nominal()?.kind() == NominalKind::EnumClass)
            .then_some((receiver.owner, signature.symbol()))
    }

    /// 闭包体经环境只读捕获的绑定；独占捕获不在此列。
    fn captured_shared(&self, symbol: UnitSymbolId) -> bool {
        use lang_frontend::ownership_checking::{ClosureCaptureMode, LoanKind};
        matches!(&self.body, super::RefineBody::Lambda(thunk)
        if thunk.captures.iter().any(|capture| capture.symbol == symbol
            && matches!(
                (capture.mode, capture.borrow_kind),
                (ClosureCaptureMode::Shared, Some(LoanKind::Shared))
                    | (ClosureCaptureMode::Owned, None)
            )))
    }

    /// 独占借用访问的存储与 `inout fun` 的接收者：读取时须先再借出共享借用并立即归还，不跨语句持有。
    pub(super) fn exclusive_formal(&self, symbol: UnitSymbolId) -> bool {
        self.lends_exclusive_storage(symbol)
            || self
                .receiver
                .is_some_and(|receiver| receiver.mode == ParameterMode::Inout)
                && self.is_receiver_capture(symbol)
    }

    /// 可就地判型的 MoveOnly 枚举：共享接收者、形参、捕获，经再借用读取的 `inout` 形参，
    /// 或非空收窄后的可空 MoveOnly 枚举绑定（`E?` 在 `e != null` 之后）。
    pub(super) fn borrowed_enum_subject(
        &self,
        subject: ExpressionId,
        root: UnitTypeId,
    ) -> Option<UnitSymbolId> {
        (self.typed.copyability(root) == Copyability::MoveOnly)
            .then(|| self.lent_enum_subject(subject, root))
            .flatten()
    }

    /// 同上，但不论枚举是否可复制：值读取会复制可复制的枚举，`borrow val` 仍须就地借用。
    fn lent_enum_subject(&self, subject: ExpressionId, root: UnitTypeId) -> Option<UnitSymbolId> {
        let symbol = self.borrowed_enum_name(UnitExpressionId::new(self.source_unit, subject))?;
        if self
            .lent_enum_this(root)
            .is_some_and(|(_, receiver)| symbol == receiver)
        {
            return Some(symbol);
        }
        let direct = (self.lends_shared_storage(symbol)
            || self.captured_shared(symbol)
            || self.exclusive_formal(symbol)
            || self
                .parameters
                .iter()
                .zip(&self.modes)
                .any(|(formal, mode)| *formal == symbol && *mode == ParameterMode::Borrow))
            && self
                .typed
                .symbol_type(symbol)
                .is_some_and(|ty| self.box_canonical(ty) == root);
        if direct {
            return Some(symbol);
        }
        (self.typed.copyability(root) == Copyability::MoveOnly)
            .then(|| self.narrowed_nullable_enum_subject(subject, symbol, root))
            .flatten()
    }

    fn narrowed_nullable_enum_subject(
        &self,
        subject: ExpressionId,
        symbol: UnitSymbolId,
        root: UnitTypeId,
    ) -> Option<UnitSymbolId> {
        let declared = self.typed.symbol_type(symbol)?;
        let UnitTypeKind::Nullable(inner) = self.typed.types().get(self.box_canonical(declared))?
        else {
            return None;
        };
        if self.box_canonical(*inner) != root {
            return None;
        }
        let leaf =
            crate::ssa::borrow_result_support::ungroup(self.parsed, subject, self.span).ok()?;
        let id = UnitExpressionId::new(self.source_unit, subject);
        let leaf_id = UnitExpressionId::new(self.source_unit, leaf);
        let narrowed_non_null = self
            .typed
            .non_null_use(id)
            .or_else(|| self.typed.non_null_use(leaf_id))
            .is_some_and(|fact| {
                fact.symbol() == symbol && self.box_canonical(fact.narrowed_type()) == root
            });
        let narrowed_case = self
            .typed
            .expression_type(leaf_id)
            .and_then(|ty| self.typed.types().get(ty))
            .is_some_and(|kind| {
                matches!(
                    kind,
                    UnitTypeKind::EnumCase { root: case_root, .. }
                        if self.box_canonical(*case_root) == root
                )
            });
        (narrowed_non_null || narrowed_case).then_some(symbol)
    }

    /// A stable owned local already narrowed to a concrete MoveOnly enum case
    /// still has its declared root's storage, e.g. after a previous match whose
    /// other arm diverged. Limit this to the authenticated direct named root.
    pub(super) fn owned_active_enum_when_subject(
        &self,
        expression: ExpressionId,
    ) -> Option<(UnitTypeId, UnitSymbolId)> {
        let id = UnitExpressionId::new(self.source_unit, expression);
        let node = self.parsed.ast().expressions().get(expression).ok()?;
        if !matches!(node.payload(), Expression::Name) || self.typed.non_null_use(id).is_some() {
            return None;
        }
        let span = node.span();
        let symbol = *self.references.get(&(span.start(), span.end()))?;
        if symbol.source_unit() != self.source_unit
            || !self.holds_owned_local(symbol)
            || self.parameters.contains(&symbol)
        {
            return None;
        }
        let case_ty = self.typed.expression_type(id)?;
        let UnitTypeKind::EnumCase { root, case } = self.typed.types().get(case_ty)? else {
            return None;
        };
        let root = self.concrete(*root)?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.typed.types().get(root)?
        else {
            return None;
        };
        if !arguments.is_empty()
            || self.typed.copyability(root) != Copyability::MoveOnly
            || self.concrete(self.typed.symbol_type(symbol)?) != Some(root)
        {
            return None;
        }
        let nominal = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        (nominal.kind() == NominalKind::EnumClass
            && nominal
                .enum_cases()
                .iter()
                .any(|candidate| candidate.type_symbol() == *case))
        .then_some((root, symbol))
    }

    /// Borrow a retained, case-refined named owner as its exact public root on a
    /// checked ordinary Unit call. The owner is not a new case value: the
    /// existing shared call loan must end before its authenticated named drop.
    pub(super) fn owned_active_enum_root_argument(
        &self,
        call: UnitExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> Option<UnitSymbolId> {
        use lang_frontend::{
            name_resolution::SymbolKind,
            ownership_checking::{UnitDropPoint, UnitDropTarget},
            type_checking::{BuiltinType, CallableResultSource, UnitCallableTarget},
        };
        let operand = UnitExpressionId::new(self.source_unit, argument);
        let (root, symbol) = self.owned_active_enum_when_subject(argument)?;
        if call.source_unit() != self.source_unit || self.concrete(parameter)? != root {
            return None;
        }
        let descriptor = self.typed.call(call)?;
        let UnitCallTarget::Declaration(target) = descriptor.target() else {
            return None;
        };
        let [formal] = descriptor.arguments() else {
            return None;
        };
        let Expression::Call { arguments, .. } = self
            .parsed
            .ast()
            .expressions()
            .get(call.expression())
            .ok()?
            .payload()
        else {
            return None;
        };
        let [actual] = arguments.as_slice() else {
            return None;
        };
        let site = self.source_plan.call_site(self.source_token, call)?;
        let dispatch = site.dispatch_key()?;
        if actual.value != argument
            || formal.argument_index() != 0
            || formal.parameter_index() != 0
            || formal.mode() != ParameterMode::Borrow
            || self.concrete(formal.parameter_type()) != Some(root)
            || descriptor.receiver().is_some()
            || descriptor.result_source() != CallableResultSource::Owned
            || self
                .typed
                .types()
                .get(self.concrete(descriptor.return_type())?)
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            || !site.delegation().is_empty()
            || dispatch.target() != UnitCallableTarget::Declaration(target)
            || dispatch.is_specialized()
            || !self.function_ids.contains_key(dispatch)
            || !self.owned.call_site_was_entered(call)
            || self.owned.call_may_dispatch(call) != Some(true)
            || !self.owned.call_argument_completed(operand)
            || self.typed.expression_falls_through(call) != Some(true)
            || !self.has_shared_call_place(call, operand, symbol, &[])
        {
            return None;
        }
        let declared = self
            .names
            .names()
            .source_units()
            .get(symbol.source_unit().index())?
            .resolution()
            .symbols()
            .get(symbol.symbol().index())?;
        if declared.kind() != SymbolKind::Variable {
            return None;
        }
        let index = self.drop_index?;
        let loans = self.owned.loans();
        let loan = index.exact_call_loan(call, operand, loans)?;
        let point = UnitDropPoint::CallReturn(call);
        let ends = self.owned.direct_call_loan_ends();
        let drops = self.owned.drops();
        let [end] = index.direct_call_end_rows(point, ends) else {
            return None;
        };
        let [drop] = index.emission_rows(point, drops) else {
            return None;
        };
        let (end, drop) = (ends.get(*end)?, drops.get(*drop)?);
        (index.call_loan_count(call, loans) == 1
            && index.direct_call_end_count(call, ends) == 1
            && end.point() == point
            && end.loan() == loan
            && end.preceding_drops() == 0
            && end.preceding_call_loan_ends() == 0
            && drop.point() == point
            && drop.target() == UnitDropTarget::Named(symbol)
            && drop.value_origin() == declared.span()
            && !drop.is_conditional_temporary())
        .then_some(symbol)
    }

    pub(super) fn positive_enum_case(
        &self,
        condition: &WhenCondition,
        root: UnitTypeId,
        symbol: UnitSymbolId,
    ) -> Option<Case> {
        let WhenCondition::TypeTest {
            negated: false,
            type_ref,
            ..
        } = condition
        else {
            return None;
        };
        self.enum_case(*type_ref, root, symbol)
    }

    /// Every positive conjunct must have succeeded on entry to the then arm.
    /// Do not infer a case through negation, disjunction or another control.
    pub(super) fn borrowed_if_cases(
        &self,
        condition: ExpressionId,
    ) -> Vec<(UnitExpressionId, Case)> {
        let mut cases = Vec::new();
        let mut work = vec![condition];
        while let Some(id) = work.pop() {
            let Ok(node) = self.parsed.ast().expressions().get(id) else {
                continue;
            };
            match *node.payload() {
                Expression::Group { expression } => work.push(expression),
                Expression::Binary {
                    left,
                    operator: lang_frontend::parser::BinaryOperator::LogicalAnd,
                    right,
                    ..
                } => {
                    work.extend([right, left]);
                }
                Expression::TypeTest {
                    expression,
                    negated: false,
                    type_ref,
                    ..
                } => {
                    if let Some(root) = self
                        .typed
                        .expression_type(UnitExpressionId::new(self.source_unit, expression))
                        .map(|ty| self.box_canonical(ty))
                        && let Some(symbol) = self.borrowed_enum_subject(expression, root)
                        && !self.exclusive_formal(symbol)
                        && let Some(case) = self.enum_case(type_ref, root, symbol)
                    {
                        cases.push((UnitExpressionId::new(self.source_unit, id), case));
                    }
                }
                _ => {}
            }
        }
        cases
    }

    fn enum_case(
        &self,
        type_ref: lang_frontend::ast::TypeRefId,
        root: UnitTypeId,
        symbol: UnitSymbolId,
    ) -> Option<Case> {
        let ty = self
            .typed
            .type_ref_type(UnitTypeRefId::new(self.source_unit, type_ref))?;
        let UnitTypeKind::EnumCase { case, root: owner } = self.typed.types().get(ty)? else {
            return None;
        };
        (self.box_canonical(*owner) == root).then_some(Case {
            symbol,
            root,
            case: *case,
        })
    }

    pub(super) fn borrowed_case_field(&self, id: UnitExpressionId) -> Option<CaseField> {
        self.lent_case_field(id)
            .filter(|field| self.typed.copyability(field.case.root) == Copyability::MoveOnly)
    }

    /// 借来的枚举中能就地借出的 case 载荷，不论枚举是否可复制。
    pub(super) fn lent_case_field(&self, id: UnitExpressionId) -> Option<CaseField> {
        if id.source_unit() != self.source_unit {
            return None;
        }
        let projection = self.typed.aggregate_projection(id)?;
        if projection.kind() != UnitAggregateProjectionKind::Field {
            return None;
        }
        let (root, symbol, known_case) = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.source_unit {
                    return None;
                }
                let UnitTypeKind::EnumCase { root, case } = self
                    .typed
                    .types()
                    .get(self.typed.expression_type(receiver)?)?
                else {
                    return None;
                };
                let root = self.box_canonical(*root);
                let symbol = self.lent_enum_subject(receiver.expression(), root)?;
                (root, symbol, Some(*case))
            }
            UnitAggregateProjectionReceiver::This(owner) => {
                let root = self.box_canonical(self.receiver?.ty);
                let (actual, symbol) = self.lent_enum_this(root)?;
                if actual != owner {
                    return None;
                }
                (root, symbol, None)
            }
        };
        let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(root)? else {
            return None;
        };
        let nominal = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        if nominal.kind() != NominalKind::EnumClass {
            return None;
        }
        let mut variants = nominal.enum_cases().iter().filter_map(|variant| {
            let case = variant.type_symbol();
            if known_case.is_some_and(|selected| selected != case) {
                return None;
            }
            let index = variant
                .payloads()
                .iter()
                .position(|field| field.symbol() == projection.field())?;
            Some((case, index))
        });
        let (case, index) = variants.next()?;
        if variants.next().is_some() {
            return None;
        }
        Some(CaseField {
            case: Case { symbol, root, case },
            index,
        })
    }

    /// Only a published call-owned Box loan may select this backend route.
    pub(super) fn borrowed_box_operand(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> Option<(CaseField, UnitTypeId, UnitExpressionId)> {
        let fact = self.owned.box_shared_argument(call)?;
        let receiver = fact.receiver();
        if call.source_unit() != self.source_unit
            || argument.source_unit() != self.source_unit
            || fact.call() != call
            || fact.argument() != argument
            || self.box_canonical(fact.payload()) != parameter
        {
            return None;
        }
        let field = self.borrowed_case_field(receiver)?;
        let projection = self.typed.aggregate_projection(receiver)?;
        if fact.backing().root() != field.case.symbol
            || fact.backing().as_field_path() != Some(&[projection.field()])
        {
            return None;
        }
        let descriptor = self.typed.call(call)?;
        if descriptor.target() != UnitCallTarget::Declaration(fact.declaration())
            || descriptor.receiver().is_some()
            || descriptor.aborts()
        {
            return None;
        }
        let [slot] = descriptor.arguments() else {
            return None;
        };
        if slot.argument_index() != 0
            || slot.parameter_index() != 0
            || slot.mode() != ParameterMode::Borrow
            || self.box_canonical(slot.parameter_type()) != parameter
        {
            return None;
        }
        let box_type = self.box_canonical(projection.ty());
        let UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Box,
            arguments,
        } = self.typed.types().get(box_type)?
        else {
            return None;
        };
        let [payload] = arguments.as_slice() else {
            return None;
        };
        (self.box_canonical(*payload) == parameter).then_some((field, box_type, receiver))
    }
}
