//! ADR-0053：部分路径移走的资源在合流后进入“条件拥有”，作用域出口仍按声明逆序析构。
//!
//! 只在普通规划因此被推迟、宿主改用条件槽重跑时生效；普通规划的观察与推迟标记不受影响。
use super::{
    DropPlanner, ExpressionId, OwnedValue, PlannerDropPoint, UnitSymbolId, UnitTypeKind, ValueState,
};
use crate::{
    ownership_checking::{
        UnitConditionalOwnerEdge as Edge, UnitConditionalOwnerState as Custody,
        UnitConditionalOwners,
    },
    type_checking::{IntrinsicTypeConstructor, NominalKind, UnitTypeId},
};

/// 本函数的条件拥有事实；全部字段只在条件槽重跑中写入。
#[derive(Default)]
pub(super) struct Tracker {
    pub(super) facts: UnitConditionalOwners,
    pub(super) loops: Vec<super::conditional_loop::Loop>,
    /// 最近一次整体移走的位置；循环不能归类时以它登记推迟。
    pub(super) taken: Option<ExpressionId>,
}

impl ValueState {
    pub(super) fn custody(&self, symbol: UnitSymbolId) -> Custody {
        if self.position(symbol).is_none() {
            Custody::Moved
        } else if self.is_conditional(symbol) {
            Custody::Conditional
        } else {
            Custody::Held
        }
    }

    /// 让绑定在本路径上成为条件拥有；已移走时补回一个空的占位值，析构次序仍由声明位置决定。
    pub(super) fn hold_conditionally(&mut self, value: &OwnedValue) {
        if self.position(value.symbol).is_none() {
            self.insert(OwnedValue {
                indexed_generation: None,
                owner: None,
                ..value.clone()
            });
        }
        self.mark_conditional(value.symbol);
    }
}

impl DropPlanner<'_, '_> {
    /// 合流前逐个检查各入边：持有情况不一致的资源改为条件拥有，并登记每条边怎样填写隐藏槽。
    /// 纯内存绑定、`this` 和不支持的类型不在这里处理，后两者由随后的合流照常推迟。
    #[inline(never)]
    pub(super) fn settle_conditional_branches(
        &mut self,
        control: ExpressionId,
        branches: &[usize],
        states: &mut [ValueState],
    ) {
        if !self.checker.conditional_slots || states.len() < 2 {
            return;
        }
        debug_assert_eq!(branches.len(), states.len());
        let control = self.checker.unit_expression(control);
        let edges = branches
            .iter()
            .map(|&branch| Edge::Branch { control, branch })
            .collect::<Vec<_>>();
        let mut partial = Vec::<OwnedValue>::new();
        for state in &*states {
            for value in &state.values {
                let custody = state.custody(value.symbol);
                if partial.iter().all(|seen| seen.symbol != value.symbol)
                    && states
                        .iter()
                        .any(|other| other.custody(value.symbol) != custody)
                    && self.fits_conditional_slot(value.symbol, state)
                {
                    partial.push(value.clone());
                }
            }
        }
        partial.sort_by_key(|value| value.declaration.start());
        for value in &partial {
            for (&edge, state) in edges.iter().zip(&mut *states) {
                self.enter_conditional(edge, value, state);
            }
        }
    }

    /// Elvis 的合流。左侧绑定 `selected` 在回退边上必为空，由后端随该边释放空包装，不留析构义务；
    /// 其余只在一条边上移走的资源与 `if` 相同。
    pub(super) fn merge_elvis_states(
        &mut self,
        elvis: ExpressionId,
        selected: Option<UnitSymbolId>,
        mut states: Vec<ValueState>,
    ) -> ValueState {
        if self.checker.conditional_slots
            && let (Some(symbol), [_, absent]) = (selected, states.as_mut_slice())
        {
            absent.take(symbol);
        }
        if states.len() == 2 {
            self.settle_conditional_branches(elvis, &[0, 1], &mut states);
        }
        let partial = states.iter().any(|state| {
            state.values.iter().any(|value| {
                Some(value.symbol) != selected
                    && !self.is_asap_owner(value.symbol, state)
                    && states
                        .iter()
                        .any(|other| other.position(value.symbol).is_none())
            })
        });
        if partial {
            self.defer_resource(elvis);
        }
        self.merge_observed_values(states)
    }

    pub(super) fn enter_conditional(
        &mut self,
        edge: Edge,
        value: &OwnedValue,
        state: &mut ValueState,
    ) {
        self.conditional_owner
            .facts
            .publish(edge, value.symbol, state.custody(value.symbol));
        state.hold_conditionally(value);
    }

    /// 登记一次对隐藏槽的析构；普通析构事实仍由原路径发布。
    pub(super) fn record_conditional_drop(
        &mut self,
        point: PlannerDropPoint,
        symbol: UnitSymbolId,
    ) {
        self.conditional_owner
            .facts
            .publish_drop(point.into_unit(self.checker.source_unit), symbol);
    }

    /// 该资源绑定能否存入隐藏的 `T?`。函数值的环境析构依赖具体闭包，线程、通道等句柄没有可空表示。
    pub(super) fn fits_conditional_slot(&self, symbol: UnitSymbolId, state: &ValueState) -> bool {
        !self.is_asap_owner(symbol, state)
            && !state.closures.contains_key(&symbol)
            && self
                .checker
                .typed
                .symbol_type(symbol)
                .is_some_and(|ty| self.has_optional_storage(ty))
    }

    fn has_optional_storage(&self, ty: UnitTypeId) -> bool {
        let typed = self.checker.typed;
        match typed.types().get(ty) {
            Some(UnitTypeKind::Nullable(inner)) => self.has_optional_storage(*inner),
            Some(UnitTypeKind::TypeParameter(_) | UnitTypeKind::EnumCase { .. }) => true,
            Some(UnitTypeKind::Nominal { declaration, .. }) => typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| {
                    matches!(
                        nominal.kind(),
                        NominalKind::Class | NominalKind::ValueClass | NominalKind::EnumClass
                    )
                }),
            Some(UnitTypeKind::Intrinsic { constructor, .. }) => matches!(
                constructor,
                IntrinsicTypeConstructor::Array
                    | IntrinsicTypeConstructor::List
                    | IntrinsicTypeConstructor::MutableList
                    | IntrinsicTypeConstructor::Map
                    | IntrinsicTypeConstructor::MutableMap
                    | IntrinsicTypeConstructor::Rc
                    | IntrinsicTypeConstructor::Box
            ),
            _ => false,
        }
    }
}
