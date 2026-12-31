//! Refine admission for direct inout places and authenticated exclusive loans.
use super::*;
use lang_frontend::{
    ownership_checking::{
        LoanKind, UnitLoanFact, UnitLoanTarget, UnitOwnershipPlace, UnitReceiverOwnershipFact,
        UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::CallArgument,
    type_checking::{
        OwnershipPrimitiveKind, UnitAggregateProjectionReceiver, UnitCallReceiverOrigin,
        UnitExpressionId,
    },
};

impl Checker<'_, '_> {
    /// `&x` for an `Inout` parameter: a known local with supported storage, or an `Inout`
    /// parameter passed on, whose exclusive loan the ownership facts publish.
    pub(in crate::ssa::refine::subset) fn inout_argument(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        self.migrated = true;
        if let Some(element) = self
            .inputs
            .inout_element_argument(self.id(call), value, parameter)
        {
            return self.storage_type(parameter)
                && self.parameter_mode(element.owner) != Some(ParameterMode::Borrow)
                && self.named_container_binding(element.receiver, element.container)
                    == Some(element.owner)
                && self.is_int_index(element.index)
                && self.expression(element.index);
        }
        if self.inputs.element_path(value).is_some() {
            return self.element_argument(call, value, parameter);
        }
        if let Some(field) = self
            .inputs
            .owned_inout_field(self.id(call), value, parameter)
        {
            let owner_ready = if field.narrowed.is_some() {
                self.view_symbols.contains(&field.owner)
                    && self.writable_proof(field.owner)
                    && !self.owner_lent_across(self.id(call), field.owner)
            } else {
                matches!(
                    self.parameter_mode(field.owner),
                    None | Some(ParameterMode::Value)
                )
            };
            return self.known.contains(&field.owner)
                && owner_ready
                && self.class_field(field.owner_ty, field.field)
                && self.storage_type(field.target);
        }
        if self.inputs.is_field_projection(value) {
            return self.mutable_field_projection(value, parameter)
                && self.storage_type(parameter)
                && self.inputs.lent_exclusively(self.id(call), self.id(value))
                && self.field_path_unshared(self.id(call), value, value);
        }
        let Some(symbol) = self.direct_place_symbol(value) else {
            return false;
        };
        let (call, value_id) = (self.id(call), self.id(value));
        let typed = self.inputs.typed;
        self.known.contains(&symbol)
            && matches!(
                self.parameter_mode(symbol),
                None | Some(ParameterMode::Inout)
            )
            && typed.non_null_use(value_id).is_none()
            && self.symbol_type(symbol).is_some_and(|ty| {
                self.storage_type(ty) && self.expression_type_of(value_id) == Some(ty)
            })
            && (self.inputs.owned.loans().iter().any(|loan| {
                loan.call() == call
                    && loan.argument() == value_id
                    && loan.kind() == lang_frontend::ownership_checking::LoanKind::Exclusive
                    && matches!(loan.target(), lang_frontend::ownership_checking::UnitLoanTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
            }) || self.inputs.owned.receiver_fact(call).is_some_and(|fact| {
                fact.source()
                    == lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(value_id)
                    && fact.kind()
                        == lang_frontend::ownership_checking::UnitReceiverOwnershipKind::ExclusiveLoan
                    && matches!(fact.target(), lang_frontend::ownership_checking::UnitReceiverOwnershipTarget::Place(place)
                        if place.is_root() && place.root() == symbol)
            }))
    }

    /// SPEC-1575：`replace`、`swap` 的操作数按 `inout` 实参的同一规则独占各自的位置。
    pub(in crate::ssa::refine::subset) fn placed_primitive(
        &mut self,
        call: ExpressionId,
        kind: OwnershipPrimitiveKind,
        arguments: &[CallArgument],
        value_type: UnitTypeId,
    ) -> bool {
        let [first, second] = arguments else {
            return false;
        };
        if !self.storage_type(value_type) || !self.inout_argument(call, first.value, value_type) {
            return false;
        }
        let ok = match kind {
            OwnershipPrimitiveKind::Replace => {
                self.adaptable_element(second.value, value_type) && self.delivered(second.value)
            }
            // 判空后的对象须整体取出，两个操作数不能各取一次。
            OwnershipPrimitiveKind::Swap => {
                let narrowed = |argument: &CallArgument| {
                    self.inputs
                        .owned_inout_field(self.id(call), argument.value, value_type)
                        .and_then(|field| field.narrowed.map(|_| field.owner))
                };
                let shared = narrowed(first).is_some_and(|owner| narrowed(second) == Some(owner));
                !shared && self.inout_argument(call, second.value, value_type)
            }
        };
        self.migrated |= ok;
        ok
    }

    /// SPEC-1571、SPEC-1572、SPEC-1574：`&xs[i]`、`&k.g[i].f` 与 `inout` 方法的接收者 `xs[i]`、
    /// `xs[i].r`：只独占这个元素；容器的其余部分可以同时被借用。
    pub(in crate::ssa::refine::subset) fn element_argument(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let Some(path) = self.inputs.element_path(value) else {
            return false;
        };
        let (call_id, value_id) = (self.id(call), self.id(value));
        let lent = self.inputs.owned.loans().iter().any(|loan| {
            loan.call() == call_id
                && loan.argument() == value_id
                && loan.kind() == LoanKind::Exclusive
                && matches!(loan.target(), UnitLoanTarget::Place(place)
                    if place.element().is_some())
        }) || self
            .inputs
            .owned
            .receiver_fact(call_id)
            .is_some_and(|fact| {
                fact.source() == UnitCallReceiverOrigin::Expression(value_id)
                    && fact.kind() == UnitReceiverOwnershipKind::ExclusiveLoan
                    && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                    if place.element().is_some())
            });
        self.storage_type(parameter)
            && lent
            && (self.owned_element_container(path.container)
                || self.element_path_unshared(self.id(call), value, path.container))
            && self.mutable_element_container(value, parameter)
    }

    /// 与同一字段容器的另一个元素一起借出的共享元素实参：`mix(&k.g[0], k.g[1])`。
    pub(in crate::ssa::refine::subset) fn element_beside_exclusive(
        &mut self,
        call: ExpressionId,
        value: ExpressionId,
        parameter: UnitTypeId,
    ) -> bool {
        let (call_id, value_id) = (self.id(call), self.id(value));
        let Some(path) = self.inputs.element_path(value) else {
            return false;
        };
        let ok = self.copyability_of(parameter) == Copyability::MoveOnly
            && self.inputs.lends_beside(call_id, value)
            && self.inputs.owned.loans().iter().any(|loan| {
                loan.call() == call_id
                    && loan.argument() == value_id
                    && loan.kind() == LoanKind::Shared
                    && matches!(loan.target(), UnitLoanTarget::Place(place)
                        if place.element().is_some())
            })
            && self.element_path_unshared(call_id, value, path.container)
            && self.mutable_element_container(value, parameter);
        self.migrated |= ok;
        ok
    }

    /// 具名容器自身：同一调用的其他元素实参直接从它借出，两个常量下标不相交由所有权事实与
    /// 验证器各自证明。判空后的容器须整体取出，不在此列。
    fn owned_element_container(&self, container: ExpressionId) -> bool {
        !self.inputs.is_field_projection(container)
            && self.inputs.typed.non_null_use(self.id(container)).is_none()
    }

    /// 判空后的 `owner` 在 `call` 期间须整体取出，因此覆盖该调用的其他借用都不得经过它：
    /// 同一调用的其他独占字段实参除外，它们共用取出的载荷。
    fn owner_lent_across(
        &self,
        call: UnitExpressionId,
        owner: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        self.inputs.owned.loans().iter().any(|loan| {
            matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == owner)
                && !(loan.call() == call && loan.kind() == LoanKind::Exclusive)
                && self.covers_call(loan.call(), call)
        }) || self.covering_receivers(call).any(|fact| {
            matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.root() == owner)
        })
    }

    /// `outer` 是 `call` 本身，或在 `call` 执行期间仍未完成的外层表达式。
    pub(in crate::ssa::refine::subset) fn covers_call(
        &self,
        outer: UnitExpressionId,
        call: UnitExpressionId,
    ) -> bool {
        let expressions = self.inputs.parsed.ast().expressions();
        outer.source_unit() == call.source_unit()
            && match (
                expressions.get(outer.expression()),
                expressions.get(call.expression()),
            ) {
                (Ok(outer), Ok(call)) => {
                    outer.span().start() <= call.span().start()
                        && call.span().end() <= outer.span().end()
                }
                _ => true,
            }
    }

    pub(in crate::ssa::refine::subset) fn covering_receivers(
        &self,
        call: UnitExpressionId,
    ) -> impl Iterator<Item = &UnitReceiverOwnershipFact> {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .map(move |(expression, _)| self.id(expression))
            .filter(move |&outer| self.covers_call(outer, call))
            .filter_map(move |outer| self.inputs.owned.receiver_fact(outer))
    }

    /// 容器元素所在的字段容器：自有类局部只借出字段链的首个字段，不借整个对象。
    fn element_path_unshared(
        &self,
        call: UnitExpressionId,
        argument: ExpressionId,
        container: ExpressionId,
    ) -> bool {
        let owned_field = self
            .inputs
            .typed
            .aggregate_projection(self.id(self.ungrouped(container)))
            .is_some_and(|field| {
                matches!(field.receiver(), UnitAggregateProjectionReceiver::Expression(owner)
                    if self.owned_class_local(owner.expression()))
            });
        owned_field || self.field_path_unshared(call, argument, container)
    }

    fn owned_class_local(&self, owner: ExpressionId) -> bool {
        self.inputs.typed.non_null_use(self.id(owner)).is_none()
            && self
                .direct_place_symbol(owner)
                .filter(|&symbol| {
                    matches!(
                        self.parameter_mode(symbol),
                        None | Some(ParameterMode::Value)
                    )
                })
                .and_then(|symbol| self.symbol_type(symbol))
                .is_some_and(|ty| self.class(ty))
    }

    /// `this` 或 `inout` 形参的直接字段只借出该字段，与同一对象的其他字段互不影响。较长的字段链
    /// 从根的首个字段逐层独占，覆盖该调用的借用除它自己外都不得经过同一个首字段。
    /// `path` 是 `argument` 所在的字段链；实参为容器元素时，它是容器自身。
    fn field_path_unshared(
        &self,
        call: UnitExpressionId,
        argument: ExpressionId,
        path: ExpressionId,
    ) -> bool {
        let mut depth = 0;
        let mut first = None;
        let mut owner = path;
        // `None` 表示根是当前接收者；它的字段在所有权事实中直接以字段符号为根。
        let root = loop {
            let step = self
                .inputs
                .typed
                .aggregate_projection(self.id(self.ungrouped(owner)));
            first = step.map(|step| step.field()).or(first);
            match step.map(|step| step.receiver()) {
                Some(UnitAggregateProjectionReceiver::Expression(receiver)) => {
                    depth += 1;
                    owner = receiver.expression();
                }
                Some(UnitAggregateProjectionReceiver::This(_)) => {
                    depth += 1;
                    break None;
                }
                None => break self.reference(self.ungrouped(owner)),
            }
        };
        // 值类的根已由 `exclusive_field` 核对过全部同时有效的借用。
        if root.is_some()
            && self
                .expression_type(owner)
                .is_some_and(|ty| self.value_class(ty) || self.move_value_class(ty))
        {
            return true;
        }
        // 判空后的 `inout` 形参须整体取出载荷，与自有绑定一样独占根。
        let lent_root = root.is_none_or(|root| {
            self.parameter_mode(root) == Some(ParameterMode::Inout)
                && self
                    .inputs
                    .typed
                    .non_null_use(self.id(self.ungrouped(owner)))
                    .is_none()
        });
        if depth == 1 && lent_root {
            return true;
        }
        let by_field = root.is_some() && (lent_root || self.owned_class_local(owner));
        let shares = |place: &UnitOwnershipPlace| match root {
            Some(root) => {
                place.root() == root
                    && !(by_field
                        && place
                            .fields()
                            .first()
                            .is_some_and(|field| Some(*field) != first))
            }
            None => !self.known.contains(&place.root()),
        };
        // 同一调用从同一容器借出的其他元素共用一份容器借用。
        let grouped = |other: UnitExpressionId| {
            other.source_unit() == self.inputs.source_unit
                && self.inputs.lends_beside(call, argument)
                && self
                    .inputs
                    .same_field_container(other.expression(), argument)
        };
        let argument = self.id(argument);
        // 可复制的共享实参先复制再传，独占借用取得时已不再经过原字段。
        let copied = |loan: &UnitLoanFact| {
            loan.kind() == LoanKind::Shared
                && self
                    .expression_type_of(loan.argument())
                    .is_some_and(|ty| self.copyability_of(ty) == Copyability::Copyable)
        };
        !self.inputs.owned.loans().iter().any(|loan| {
            let itself =
                loan.call() == call && (loan.argument() == argument || grouped(loan.argument()));
            !itself
                && !copied(loan)
                && match loan.target() {
                    UnitLoanTarget::Place(place) => shares(place),
                    UnitLoanTarget::This(_) => root.is_none(),
                    UnitLoanTarget::Temporary(_) => false,
                }
                && self.covers_call(loan.call(), call)
        }) && !self.covering_receivers(call).any(|fact| {
            fact.source() != UnitCallReceiverOrigin::Expression(argument)
                && !(self.inputs.owned.receiver_fact(call) == Some(fact)
                    && matches!(fact.source(), UnitCallReceiverOrigin::Expression(source)
                        if grouped(source)))
                && match fact.target() {
                    UnitReceiverOwnershipTarget::Place(place) => shares(place),
                    UnitReceiverOwnershipTarget::This(_) => root.is_none(),
                    _ => false,
                }
        })
    }

    pub(in crate::ssa::refine::subset) fn direct_place_symbol(
        &self,
        mut expression: ExpressionId,
    ) -> Option<lang_frontend::name_resolution::UnitSymbolId> {
        loop {
            let node = self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .ok()?;
            match node.payload() {
                Expression::Name => return self.reference(expression),
                Expression::This if self.inputs.receiver.is_none() => {
                    return self.reference(expression);
                }
                Expression::Group { expression: inner } => expression = *inner,
                _ => return None,
            }
        }
    }
}
