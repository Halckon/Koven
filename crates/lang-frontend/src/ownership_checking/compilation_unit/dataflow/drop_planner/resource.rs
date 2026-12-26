//! Fail closed when the unit planner cannot transport a conditional resource obligation.
use crate::type_checking::{IntrinsicTypeConstructor, UnitTypeId, UnitTypeKind};

use super::{
    DropPlanner, ExpressionId, OwnershipDeferredReason, PlannerDropPoint,
    UnitOwnershipDeferredFact, UnitSymbolId, ValueState, merge_value_states,
};

impl DropPlanner<'_, '_> {
    pub(super) fn is_asap_owner(&self, symbol: UnitSymbolId, state: &ValueState) -> bool {
        let Some(ty) = self.checker.typed.symbol_type(symbol) else {
            return false;
        };
        if state.closures.contains_key(&symbol) {
            return state.closure_asap.get(&symbol) == Some(&true);
        }
        match self.checker.typed.is_resource_type(ty) {
            Some(true) => false,
            Some(false) => {
                self.pure_selections.contains(&symbol)
                    || !self.stores_function_value(ty)
                    || !self.lambda_owns_resource()
            }
            None => {
                let mut environment = ty;
                while let Some(
                    UnitTypeKind::Nullable(inner) | UnitTypeKind::EnumCase { root: inner, .. },
                ) = self.checker.typed.types().get(environment)
                {
                    environment = *inner;
                }
                matches!(
                    self.checker.typed.types().get(environment),
                    Some(UnitTypeKind::Function { .. })
                ) && !self.unit_declares_deinit()
                    && !self.lambda_owns_resource()
            }
        }
    }

    /// SPEC-1391：该类型的值自身或其拥有的内容里是否存有函数值。`move` 前缀只约束“没有借用捕获”，
    /// 不带它的 `() -> T` 同样可以交付 `move` 闭包，因此类型本身证明不了环境是纯内存。
    fn stores_function_value(&self, ty: UnitTypeId) -> bool {
        let typed = self.checker.typed;
        let mut pending = vec![ty];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(ty) = pending.pop() {
            if !seen.insert(ty) {
                continue;
            }
            match typed.types().get(ty) {
                Some(UnitTypeKind::Function { .. }) => return true,
                Some(
                    UnitTypeKind::Nullable(inner) | UnitTypeKind::EnumCase { root: inner, .. },
                ) => {
                    pending.push(*inner);
                }
                // View 与通道端点不拥有元素，不构成资源类型。
                Some(UnitTypeKind::Intrinsic {
                    constructor:
                        IntrinsicTypeConstructor::View
                        | IntrinsicTypeConstructor::Sender
                        | IntrinsicTypeConstructor::Receiver,
                    ..
                }) => {}
                Some(UnitTypeKind::Intrinsic { arguments, .. }) => pending.extend(arguments),
                Some(UnitTypeKind::Nominal {
                    declaration,
                    arguments,
                }) => {
                    pending.extend(arguments);
                    if let Some(nominal) = typed
                        .signatures()
                        .declaration(*declaration)
                        .and_then(|declaration| declaration.nominal())
                    {
                        pending.extend(
                            nominal
                                .fields()
                                .iter()
                                .chain(nominal.enum_cases().iter().flat_map(|case| case.payloads()))
                                .map(|field| field.ty()),
                        );
                    }
                }
                _ => {}
            }
        }
        false
    }

    fn unit_declares_deinit(&self) -> bool {
        self.checker
            .typed
            .signatures()
            .declarations()
            .iter()
            .filter_map(|declaration| declaration.nominal())
            .any(|nominal| nominal.has_deinit())
    }

    /// 单元内是否有 lambda 把资源移入自己的环境；没有时，任何函数值都只可能是纯内存。
    /// 不能改问“是否存在资源类型”：标准库签名总会带入 `Thread` 与 `NetHandle`。
    /// 捕获到的函数值不必追查，它的资源同样来自某个直接捕获资源的 lambda。
    fn lambda_owns_resource(&self) -> bool {
        self.checker.capture_index.captures().iter().any(|capture| {
            capture.mode() == crate::ownership_checking::ClosureCaptureMode::Owned
                && !matches!(
                    self.checker.typed.types().get(capture.ty()),
                    Some(UnitTypeKind::Function { .. })
                )
                && self.may_hold_resource(capture.ty())
        })
    }

    /// 接收者模板的资源性。泛型字段与接口默认方法的 `Self` 本身无法分类，
    /// 仅在编译单元内可能的具体类型都是纯内存时才视为纯内存。
    pub(super) fn may_hold_resource(&self, ty: UnitTypeId) -> bool {
        let typed = self.checker.typed;
        if let Some(resource) = typed.is_resource_type(ty) {
            return resource;
        }
        let nominals = || {
            typed
                .signatures()
                .declarations()
                .iter()
                .filter_map(|declaration| declaration.nominal())
        };
        let interface = match typed.types().get(ty) {
            Some(UnitTypeKind::StaticSelf(interface)) => typed.types().get(*interface),
            _ => None,
        };
        if let Some(UnitTypeKind::Nominal { declaration, .. }) = interface {
            return nominals()
                .filter(|nominal| {
                    nominal.interfaces().iter().any(|implemented| {
                        matches!(typed.types().get(*implemented),
                            Some(UnitTypeKind::Nominal { declaration: owner, .. }) if owner == declaration)
                    })
                })
                .any(|nominal| {
                    nominal.has_deinit()
                        || nominal
                            .fields()
                            .iter()
                            .chain(nominal.enum_cases().iter().flat_map(|case| case.payloads()))
                            .any(|field| self.may_hold_resource(field.ty()))
                });
        }
        // 泛型模板：每个实例都会作为类型出现在编译单元中，全部可判定时以实例为准。
        // 实例仍含类型参数时无法逐一列举，退回到“单元内不存在任何资源来源”。
        if let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(ty) {
            let instances = (0..typed.types().len())
                .map(UnitTypeId::new)
                .filter(|&instance| {
                    instance != ty
                        && matches!(typed.types().get(instance),
                            Some(UnitTypeKind::Nominal { declaration: other, .. }) if other == declaration)
                })
                .map(|instance| typed.is_resource_type(instance))
                .collect::<Option<Vec<_>>>();
            if let Some(instances) = instances {
                return instances.contains(&true);
            }
        }
        self.unit_declares_deinit()
            || (0..typed.types().len()).any(|index| {
                matches!(
                    typed.types().get(UnitTypeId::new(index)),
                    Some(UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::Thread
                            | IntrinsicTypeConstructor::NetHandle,
                        ..
                    })
                )
            })
    }

    /// Read the replacement environment before Consume removes its captured owners.
    /// Facts remain per current binding, so repeated lambda sites cannot overwrite aliases.
    pub(super) fn closure_value_asap(
        &self,
        expression: ExpressionId,
        state: &ValueState,
    ) -> Result<Option<bool>, super::OwnershipCheckingError> {
        let node = self.checker.parsed.ast().expressions().get(expression)?;
        if let Some(rhs) = self
            .checker
            .known_null_closure_rhs(expression, node.payload())?
        {
            return self.closure_value_asap(rhs, state);
        }
        match node.payload() {
            crate::parser::Expression::Group { expression } => {
                self.closure_value_asap(*expression, state)
            }
            crate::parser::Expression::Name => Ok(self
                .checker
                .reference_symbol(node.span())
                .filter(|symbol| state.closures.contains_key(symbol))
                .map(|symbol| state.closure_asap.get(&symbol) == Some(&true))),
            crate::parser::Expression::Lambda { .. } => {
                let pure = self.checker.captures_of(expression).all(|capture| {
                    if capture.mode() != crate::ownership_checking::ClosureCaptureMode::Owned {
                        return true;
                    }
                    if let crate::ownership_checking::UnitClosureCaptureSource::Symbol(symbol) =
                        capture.source()
                        && state.closures.contains_key(&symbol)
                    {
                        return state.closure_asap.get(&symbol) == Some(&true);
                    }
                    // An ordinary function type cannot prove its unknown environment pure.
                    !matches!(
                        self.checker.typed.types().get(capture.ty()),
                        Some(crate::type_checking::UnitTypeKind::Function { .. })
                    ) && self.checker.typed.is_resource_type(capture.ty()) == Some(false)
                });
                Ok(Some(pure))
            }
            _ => Ok(None),
        }
    }

    /// `if`/`when` 的每个分支是否都交付已知的纯内存闭包；来源仍是本函数的局部闭包，不是未知环境。
    /// 只认 `val` 局部与 lambda：两者的环境不随后续执行改变。
    pub(super) fn selects_pure_closure(
        &self,
        expression: ExpressionId,
        state: &ValueState,
    ) -> Result<bool, super::OwnershipCheckingError> {
        use crate::parser::Expression;
        let node = self.checker.parsed.ast().expressions().get(expression)?;
        match node.payload() {
            Expression::Group { expression } => self.selects_pure_closure(*expression, state),
            Expression::Lambda { .. } => {
                Ok(self.closure_value_asap(expression, state)? == Some(true))
            }
            Expression::Name => {
                Ok(self
                    .checker
                    .reference_symbol(node.span())
                    .is_some_and(|symbol| {
                        self.checker.variable_kinds.get(&symbol)
                            == Some(&crate::parser::VariableKind::Val)
                            && (self.pure_selections.contains(&symbol)
                                || state.closure_asap.get(&symbol) == Some(&true))
                    }))
            }
            Expression::If {
                then_branch,
                else_branch: Some(else_branch),
                ..
            } => Ok(self.body_selects_pure_closure(*then_branch, state)?
                && self.body_selects_pure_closure(*else_branch, state)?),
            Expression::When { entries, .. } => {
                for entry in entries {
                    if !self.body_selects_pure_closure(entry.body, state)? {
                        return Ok(false);
                    }
                }
                Ok(!entries.is_empty())
            }
            _ => Ok(false),
        }
    }

    fn body_selects_pure_closure(
        &self,
        body: crate::ast::StatementId,
        state: &ValueState,
    ) -> Result<bool, super::OwnershipCheckingError> {
        use crate::parser::Statement;
        match self.checker.parsed.ast().statements().get(body)?.payload() {
            Statement::Expression { expression } => self.selects_pure_closure(*expression, state),
            Statement::ControlBody { elements } => match elements.as_slice() {
                [only] => self.body_selects_pure_closure(*only, state),
                _ => Ok(false),
            },
            _ => Ok(false),
        }
    }

    pub(super) fn drop_named_asap(
        &mut self,
        point: PlannerDropPoint,
        symbol: UnitSymbolId,
        state: &mut ValueState,
    ) {
        let cause = self
            .iteration_actions
            .later_auxiliary_return_drop_cause(point.into_unit(self.checker.source_unit), symbol);
        let cause = cause.or_else(|| {
            self.iteration_actions
                .multi_auxiliary_drop_cause(point.into_unit(self.checker.source_unit), symbol)
        });
        self.drop_named_asap_with_binding_drop(point, symbol, state, cause);
    }

    pub(super) fn drop_named_asap_with_binding_drop(
        &mut self,
        point: PlannerDropPoint,
        symbol: UnitSymbolId,
        state: &mut ValueState,
        cause: Option<super::action_source::BindingDropCause>,
    ) {
        if self.is_asap_owner(symbol, state) {
            self.drop_named_with_binding_drop(point, symbol, state, cause);
        }
    }

    pub(super) fn defer_resource(&mut self, expression: ExpressionId) {
        let fact = UnitOwnershipDeferredFact::new(
            self.checker.unit_expression(expression),
            OwnershipDeferredReason::ResourceLifetime,
        );
        if !self.resource_deferred.contains(&fact) {
            self.resource_deferred.push(fact);
        }
    }

    pub(super) fn take_named(
        &mut self,
        expression: ExpressionId,
        symbol: UnitSymbolId,
        state: &mut ValueState,
    ) -> Option<super::OwnedValue> {
        if !self.is_asap_owner(symbol, state)
            && let Some(&depth) = self.loop_boundaries.last()
            && state
                .values
                .iter()
                .any(|value| value.symbol == symbol && value.scope_depth <= depth)
        {
            self.defer_resource(expression);
        }
        let qualified = self.checker.unit_expression(expression);
        let watches = self.replacement_choice.watches_take(qualified);
        let selected = watches
            .then(|| state.closures.get(&symbol).copied())
            .flatten();
        let closure = self
            .alias_cleanup
            .previous_pick
            .watches(qualified)
            .then(|| state.closures.get(&symbol).copied())
            .flatten();
        let value = state.take(symbol);
        self.observe_nullable_lexical_take(expression, symbol, value.as_ref());
        if let Some(arm) = &mut self.partial_resource.when_arm {
            arm.observe_take(expression, symbol, value.as_ref());
        }
        if let Some(active) = &mut self.mixed_break_active {
            active.taken(expression, value.as_ref());
        }
        self.alias_cleanup
            .previous_pick
            .take(qualified, closure, value.as_ref());
        if watches {
            self.replacement_choice
                .take(qualified, selected, value.as_ref());
        }
        self.observe_alias_take(expression, value.as_ref());
        if let Some(value) = &value {
            self.lexical_replacement
                .taken(qualified, value, &self.iteration_actions);
            self.observe_selected_nested_local_take(qualified, value);
            super::nested_range_binding::moved(self, qualified, value, state);
        }
        value
    }

    pub(super) fn merge_resource_states(
        &mut self,
        expression: ExpressionId,
        states: Vec<ValueState>,
    ) -> ValueState {
        // `this` 与具名 owner 同规则：只有部分路径消费资源时，合流后没有可静态放置的唯一析构点。
        let holds_this =
            |state: &ValueState| state.this.is_some_and(|receiver| !receiver.delivered);
        let partial_this = states.iter().any(|state| !holds_this(state))
            && states
                .iter()
                .any(|state| holds_this(state) && state.this.is_some_and(|this| this.resource));
        if partial_this
            || states.iter().any(|state| {
                state.values.iter().any(|value| {
                    !self.is_asap_owner(value.symbol, state)
                        && states
                            .iter()
                            .any(|state| state.position(value.symbol).is_none())
                })
            })
        {
            self.defer_resource(expression);
        }
        self.merge_observed_values(states)
    }

    // Also observe Elvis and short-circuit joins before the owner intersection.
    // This changes neither their resource admission nor the merged state.
    pub(super) fn merge_observed_values(&mut self, states: Vec<ValueState>) -> ValueState {
        if let Some(arm) = &mut self.partial_resource.when_arm {
            arm.observe_join(&states);
        }
        merge_value_states(states)
    }
}
