//! 借用返回函数体（跨语句借用 P1）：`: borrow T from p` 的返回值只是对 Borrow 形参 `p` 的共享读取。
//!
//! 对以形参或已证实的自有局部为根的字段链及一层借用调用，向内核提交声明来源与实际来源，另投影读取。
//! 来源不可证明时仍报告范围外，不能仅凭读取合法而接受。
use super::source::bytes;
use super::{Builder, ReturnError, Val};
use crate::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    parser::{
        BorrowReturnSource, CallArgument, Expression, FunctionResultSource, Item, LiteralKind,
        NameMarker, ParameterModeMarker, PrefixOperator, Statement, StringPart, ValueParameter,
        VariableKind,
    },
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, Copyability, ExpressionCategory,
        ParameterMode, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitCallArgumentDescriptor, UnitCallDescriptor, UnitCallReceiverOrigin, UnitCallTarget,
        UnitExpressionId, UnitTypeId, UnitTypeKind, UnitTypeRefId,
    },
};
use lang_frontend_kernel::input::{LocalId, Root, Span};
use lang_frontend_kernel::return_origin;
use std::collections::BTreeSet;

pub(super) const UNPROVEN_RETURN: &str = "general: borrowed result without a proven source";

/// 作 Borrow 实参的借用调用（见 `borrow_argument`）。
pub(super) struct BorrowArgument {
    pub(super) call: ExpressionId,
    /// 来源字段链的根名称与字段链本身。
    pub(super) root: ExpressionId,
    pub(super) chain: ExpressionId,
    /// Copyable 结果交给其可空类型的形参：转换时复制，借用随即结束，不保留来源。
    pub(super) copies: bool,
}

/// 已解析的借用返回合同：来源、声明的结果类型，以及是否为新 carrier 结果（`View<T> from source`）。
#[derive(Clone, Copy)]
pub(super) struct BorrowReturn {
    source: ReturnSource,
    ty: UnitTypeId,
    carrier: bool,
    /// 扩展到直调和字面量前，要求函数内各次调用都保留实参交付及读取位置。
    pub(super) exact_call_arguments: bool,
}

/// 借用返回的来源：具名 Borrow 形参，或（只对 carrier 结果）Borrow receiver `this`。
#[derive(Clone, Copy)]
pub(super) enum ReturnSource {
    Parameter(UnitSymbolId, Span),
    Receiver,
}

impl Builder<'_> {
    /// 解析 `borrow T from p` 与 carrier 结果 `T from p`。只接受 Borrow 模式的具名形参，carrier
    /// 结果另接受 Borrow receiver（`from this`）；其余 receiver 与 Inout/Own 来源报告范围外。
    pub(super) fn borrow_return_contract(
        &self,
        result: FunctionResultSource,
        type_ref: crate::ast::TypeRefId,
        parameters: &[ValueParameter],
        text: &str,
    ) -> Result<BorrowReturn, String> {
        let (declared, carrier) = match result {
            FunctionResultSource::Borrow(syntax) => (syntax.source, false),
            FunctionResultSource::Carrier(syntax) => (syntax.source, true),
        };
        let ty = self
            .src
            .typed
            .type_ref_type(UnitTypeRefId::new(self.src.unit, type_ref))
            .ok_or("general: unresolved borrowed result type")?;
        let name = match declared {
            BorrowReturnSource::Parameter(NameMarker::Present(name)) => name,
            // 扩展函数的 receiver 已核对为 `borrow`（见 `project_declaration`）。
            BorrowReturnSource::Receiver(_) if carrier && self.borrowed_receiver => {
                return Ok(BorrowReturn {
                    source: ReturnSource::Receiver,
                    ty,
                    carrier,
                    exact_call_arguments: false,
                });
            }
            _ => return Err("general: borrowed result from the receiver".into()),
        };
        // 与前端一致，按源码拼写把 `from` 名称对应到形参。
        let text = |span| {
            let at = bytes(span);
            &text[at.start..at.end]
        };
        let parameter = parameters
            .iter()
            .find(|p| matches!(p.name, NameMarker::Present(at) if text(at) == text(name)))
            .ok_or("general: borrowed result from an unknown parameter")?;
        if !matches!(
            parameter.mode_marker,
            None | Some(ParameterModeMarker::Borrow(_))
        ) {
            return Err("general: borrowed result from an own or inout parameter".into());
        }
        let NameMarker::Present(at) = parameter.name else {
            return Err("general: borrowed result from an unnamed parameter".into());
        };
        let source = self.src.symbol_at(at, SymbolKind::ValueParameter)?;
        Ok(BorrowReturn {
            source: ReturnSource::Parameter(source, bytes(at)),
            ty,
            carrier,
            exact_call_arguments: !carrier && self.exact_call_arguments()?,
        })
    }

    /// 内层或相邻调用的临时值若被折算为整根借用，伪冲突会掩盖真正的来源错误。
    /// 普通调用中带括号的名称也可能丢失已移动值的精确读取位置。
    fn exact_call_arguments(&self) -> Result<bool, String> {
        // 需要父节点证明的表达式按同轮身份核对，不依赖 AST 插入次序。
        let mut required = BTreeSet::new();
        let mut proven = BTreeSet::new();
        let mut field_calls = BTreeSet::new();
        let mut indexed = false;
        let mut direct_operands = true;
        for (expr, node) in self.src.ast.expressions().iter() {
            if node.span().start() < self.span.start || node.span().end() > self.span.end {
                continue;
            }
            let id = self.src.id(expr);
            let (callee, arguments) = match node.payload() {
                Expression::Name
                | Expression::Literal(_)
                | Expression::Group { .. }
                | Expression::If { .. } => continue,
                Expression::String { parts }
                    if parts.iter().all(|p| matches!(p, StringPart::Text(_))) =>
                {
                    continue;
                }
                Expression::Return {
                    value: Some(result),
                    ..
                } => {
                    let result = self.ungroup(*result)?;
                    if matches!(
                        self.src.expression(result)?.payload(),
                        Expression::Call { .. }
                    ) {
                        proven.insert(self.src.id(result));
                    }
                    continue;
                }
                Expression::Member {
                    receiver,
                    safe: false,
                    ..
                } if matches!(self.src.expression(*receiver)?.payload(), Expression::Name) => {
                    if !self.exact_member_read(id, self.src.id(*receiver)) {
                        // 其余成员只接受下方有显式接收者的已选方法。
                        required.insert(id);
                    }
                    continue;
                }
                Expression::Member {
                    receiver,
                    safe: false,
                    ..
                } if self.exact_member_read(id, self.src.id(*receiver)) => {
                    // 分组接收者只在下方能核对字段权限的局部初值中放行。
                    required.insert(id);
                    continue;
                }
                Expression::Index { .. } => {
                    required.insert(id);
                    continue;
                }
                Expression::Call {
                    callee, arguments, ..
                } => (*callee, arguments),
                _ => {
                    direct_operands = false;
                    continue;
                }
            };
            let call = self.src.typed.call(id);
            match self.src.expression(callee)?.payload() {
                Expression::Name
                    if self.src.typed.construction(id).is_some()
                        || call.is_some_and(|c| {
                            matches!(c.target(), UnitCallTarget::Declaration(_))
                                && c.receiver().is_none()
                        }) => {}
                Expression::Member {
                    receiver,
                    safe: false,
                    ..
                } if call.is_some_and(|c| {
                    matches!(
                        c.target(),
                        UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                    ) && c.receiver().is_some_and(|r| {
                        r.mode() == ParameterMode::Borrow
                            && r.origin()
                                == UnitCallReceiverOrigin::Expression(self.src.id(*receiver))
                    })
                }) =>
                {
                    proven.insert(self.src.id(callee));
                }
                _ => direct_operands = false,
            }
            if call.is_some_and(|call| {
                call.arguments()
                    .iter()
                    .any(|binding| self.unconverted_argument(arguments, binding).is_none())
            }) {
                return Ok(false);
            }
            for (position, argument) in arguments.iter().enumerate() {
                let value = self.ungroup(argument.value)?;
                match self.src.expression(value)?.payload() {
                    Expression::Member { .. } if self.chain_root(value)?.is_none() => {
                        return Ok(false);
                    }
                    Expression::Index { .. } => {
                        if !self.indexed_auxiliaries(call, arguments, &mut proven)? {
                            return Ok(false);
                        }
                        indexed = true;
                        required.insert(id);
                        break;
                    }
                    Expression::Name
                        if value != argument.value
                            && call.is_none_or(|c| {
                                c.result_source() == CallableResultSource::Owned
                            }) =>
                    {
                        return Ok(false);
                    }
                    Expression::Member { .. } => {
                        let binding = call.and_then(|c| {
                            c.arguments()
                                .iter()
                                .find(|b| b.argument_index() == position)
                        });
                        match binding.map(|b| b.mode()) {
                            Some(ParameterMode::Borrow) => {}
                            Some(ParameterMode::Value) => {
                                field_calls.insert(id);
                            }
                            _ => direct_operands = false,
                        }
                    }
                    Expression::Name | Expression::Literal(_) => {}
                    Expression::String { parts }
                        if parts.iter().all(|p| matches!(p, StringPart::Text(_))) => {}
                    _ => direct_operands = false,
                }
            }
        }
        if !indexed {
            return Ok(true);
        }
        // 同一函数其他出口的来源也依赖此证明。嵌套实参与捕获的隐式持有可能抢先报冲突，
        // 借用局部可能只读已有 loan，均不能借另一个出口的形参转发放行。
        if !direct_operands {
            return Ok(false);
        }
        for (_, node) in self.src.ast.items().iter() {
            if node.span().start() < self.span.start || node.span().end() > self.span.end {
                continue;
            }
            let Item::Variable {
                kind, initializer, ..
            } = node.payload()
            else {
                continue;
            };
            if matches!(kind, VariableKind::BorrowVal(_)) {
                return Ok(false);
            }
            let call = self.ungroup(*initializer)?;
            if field_calls.remove(&self.src.id(call))
                && !self.exact_field_initializer(call, &mut proven)?
            {
                return Ok(false);
            }
        }
        Ok(field_calls.is_empty() && required.is_subset(&proven))
    }

    /// 只证明直调初值的一级字段与直接借用的根能按源码顺序交给现有调用投影。
    /// 是否有权移出、前序借用是否重叠仍由内核判定。
    fn exact_field_initializer(
        &self,
        expr: ExpressionId,
        proven: &mut BTreeSet<UnitExpressionId>,
    ) -> Result<bool, String> {
        let typed = self.src.typed;
        let Some(call) = typed.call(self.src.id(expr)) else {
            return Ok(false);
        };
        let Expression::Call { arguments, .. } = self.src.expression(expr)?.payload() else {
            return Ok(false);
        };
        if call.receiver().is_some()
            || !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.result_source() != CallableResultSource::Owned
            || typed.copyability(call.return_type()) != Copyability::MoveOnly
            || call.arguments().len() != arguments.len()
        {
            return Ok(false);
        }
        let mut borrowed = false;
        for binding in call.arguments() {
            let Some(argument) = self.unconverted_argument(arguments, binding) else {
                return Ok(false);
            };
            if binding.category() != ExpressionCategory::Place
                || binding.crosses_thread()
                || typed.copyability(binding.parameter_type()) != Copyability::MoveOnly
            {
                return Ok(false);
            }
            if binding.mode() == ParameterMode::Borrow {
                borrowed = true;
                if self.local_name(argument)? {
                    continue;
                }
            }
            let member = self.ungroup(argument)?;
            let Expression::Member {
                receiver,
                safe: false,
                ..
            } = self.src.expression(member)?.payload()
            else {
                return Ok(false);
            };
            if !self.local_name(self.ungroup(*receiver)?)?
                || !self.exact_member_read(self.src.id(member), self.src.id(*receiver))
                || self.member_field_access(member, *receiver)?.is_none()
            {
                return Ok(false);
            }
            proven.insert(self.src.id(member));
        }
        Ok(borrowed)
    }

    /// 已确认的字段在字段名处读取，容器与 Map 长度则在根名处读取。
    fn exact_member_read(&self, id: UnitExpressionId, receiver: UnitExpressionId) -> bool {
        let typed = self.src.typed;
        typed.aggregate_projection(id).is_some_and(|p| {
            p.kind() == UnitAggregateProjectionKind::Field
                && p.receiver() == UnitAggregateProjectionReceiver::Expression(receiver)
        }) || typed
            .container_size(id)
            .is_some_and(|p| p.receiver() == receiver)
            || typed.map_size(id).is_some_and(|p| p.receiver() == receiver)
    }

    /// 实参已按选中的绑定逐一排除转换。只允许整次调用为直接共享读取，
    /// 防止后续实参的交付或嵌套冲突掩盖先前已移动的根。元素不能提供返回来源。
    fn indexed_auxiliaries(
        &self,
        call: Option<&UnitCallDescriptor>,
        arguments: &[CallArgument],
        proven: &mut BTreeSet<UnitExpressionId>,
    ) -> Result<bool, String> {
        let Some(call) = call else {
            return Ok(false);
        };
        let Some(BorrowReturnOrigin::Parameter(source)) = call.borrow_return().map(|c| c.origin())
        else {
            return Ok(false);
        };
        if call.receiver().is_some()
            || !matches!(call.target(), UnitCallTarget::Declaration(_))
            || call.arguments().len() != arguments.len()
        {
            return Ok(false);
        }
        for binding in call.arguments() {
            let Some(argument) = self.unconverted_argument(arguments, binding) else {
                return Ok(false);
            };
            if binding.mode() != ParameterMode::Borrow {
                return Ok(false);
            }
            if self.chain_root(argument)?.is_some() {
                continue;
            }
            let element = self.src.id(self.ungroup(argument)?);
            let Some(place) = self.src.typed.element_place(element) else {
                return Ok(false);
            };
            let index = self.ungroup(place.index().expression())?;
            if binding.parameter_index() == source
                || place.element_type() != binding.parameter_type()
                || !self.local_name(self.ungroup(place.receiver().expression())?)?
                || !matches!(
                    self.src.expression(index)?.payload(),
                    Expression::Name | Expression::Literal(LiteralKind::Integer(_))
                )
            {
                return Ok(false);
            }
            proven.insert(element);
        }
        Ok(true)
    }

    /// 只登记独立持有初值的 MoveOnly 局部。直调即使借入了声明来源，也只按选中调用的结果模式判定。
    pub(super) fn record_owned_local(
        &mut self,
        local: LocalId,
        ty: UnitTypeId,
        initializer: ExpressionId,
    ) -> Result<(), String> {
        let typed = self.src.typed;
        let Some(contract) = self.borrow_return else {
            return Ok(());
        };
        if contract.carrier || typed.copyability(ty) != Copyability::MoveOnly {
            return Ok(());
        }
        let inner = self.ungroup(initializer)?;
        let id = self.src.id(inner);
        let owned = if let Some(construction) = typed.construction(id) {
            construction.result_type() == ty
        } else if !contract.exact_call_arguments || typed.expression_type(id) != Some(ty) {
            false
        } else {
            match self.src.expression(inner)?.payload() {
                Expression::String { parts } => {
                    parts.iter().all(|p| matches!(p, StringPart::Text(_)))
                }
                Expression::Call { .. } => typed.call(id).is_some_and(|call| {
                    matches!(call.target(), UnitCallTarget::Declaration(_))
                        && call.receiver().is_none()
                        && call.result_source() == CallableResultSource::Owned
                        && call.return_type() == ty
                }),
                _ => false,
            }
        };
        if owned {
            self.proven_owned_locals.push(local);
        }
        Ok(())
    }

    /// 投影一个返回值：普通函数整值交付，借用返回函数只读取已证明的来源。
    pub(super) fn returned(&mut self, expr: ExpressionId) -> Result<(), String> {
        let Some(contract) = self.borrow_return else {
            if self.escape(expr, false)? {
                return Ok(());
            }
            return self.consume(expr);
        };
        // 类型不同即需要可空转换，前端以 L0162 拒绝（不存在已有的可空存储可借）。
        if self.src.typed.expression_type(self.src.id(expr)) != Some(contract.ty) {
            return Err("general: borrowed result needs a conversion".into());
        }
        let inner = self.ungroup(expr)?;
        let is_call = matches!(
            self.src.expression(inner)?.payload(),
            Expression::Call { .. }
        );
        let local = match contract.source {
            _ if contract.carrier => {
                if !is_call
                    || !self.produces_from(inner, contract.source)?
                    || !self.proven_producer(inner, &mut Vec::new())?
                {
                    return Err(UNPROVEN_RETURN.into());
                }
                None
            }
            ReturnSource::Parameter(source, declared) => {
                self.parameter_return(expr, is_call.then_some(inner), source, declared)?
            }
            ReturnSource::Receiver => return Err(UNPROVEN_RETURN.into()),
        };
        if !is_call && let Some(local) = local {
            self.read(local, self.return_read_span(inner)?);
            return Ok(());
        }
        // 只放行这一个调用；它的其余实参里若再有借用调用，仍按范围外处理（前端 L0163/L0164）。
        self.allowed_borrow_call = is_call.then_some(inner);
        let previous = std::mem::replace(&mut self.return_call_root, local);
        let read = self.read_expr(expr);
        self.return_call_root = previous;
        self.allowed_borrow_call = None;
        read
    }

    /// 读取已解析的字段链时，L0131 指向末级字段名或括号内的根名。
    /// L0162 使用的完整返回区间不能替代这里的读取位置。
    pub(super) fn return_read_span(&self, expr: ExpressionId) -> Result<Span, String> {
        let node = self.src.expression(self.ungroup(expr)?)?;
        Ok(bytes(match node.payload() {
            Expression::Member { name_span, .. } => *name_span,
            _ => node.span(),
        }))
    }

    pub(super) fn ungroup(&self, mut expr: ExpressionId) -> Result<ExpressionId, String> {
        while let Expression::Group { expression } = self.src.expression(expr)?.payload() {
            expr = *expression;
        }
        Ok(expr)
    }

    /// 在同一函数的槽表中比较声明形参与实际根，返回可跟踪的实际槽。
    /// 自有局部只能证明来源不符。
    /// 未跟踪值及 receiver 调用仅沿用原有的同源证明。
    fn parameter_return(
        &mut self,
        expr: ExpressionId,
        call: Option<ExpressionId>,
        source: UnitSymbolId,
        declared: Span,
    ) -> Result<Option<LocalId>, String> {
        let argument = match call {
            Some(call) => self.borrow_call_source(call)?.ok_or(UNPROVEN_RETURN)?,
            None => expr,
        };
        let root = self.chain_root(argument)?.ok_or(UNPROVEN_RETURN)?;
        let actual = self.symbol_of(root)?.ok_or(UNPROVEN_RETURN)?;
        let same_source = || {
            if actual == source {
                Ok(None)
            } else {
                Err(UNPROVEN_RETURN.into())
            }
        };
        let slot = |symbol| {
            self.symbols.iter().find_map(|&(s, id)| {
                (s == symbol
                    && match self.locals[id].root {
                        Root::Shared => id < self.parameters,
                        Root::Owned => {
                            id < self.parameters || self.proven_owned_locals.contains(&id)
                        }
                        Root::Exclusive | Root::Captured => false,
                    })
                .then_some(id)
            })
        };
        let (Some(expected), Some(local)) = (slot(source), slot(actual)) else {
            return same_source();
        };
        if let Some(call) = call
            && (self
                .src
                .typed
                .call(self.src.id(call))
                .is_some_and(|c| c.receiver().is_some())
                || self.has_nothing(expr)?)
        {
            return same_source();
        }
        if local >= self.parameters && !self.straight_function(true)?.0 {
            return Err(UNPROVEN_RETURN.into());
        }
        let span = bytes(self.src.expression(expr)?.span());
        if let Err(failure) = return_origin::check_parameter((expected, declared), (local, span)) {
            self.return_errors.push(ReturnError {
                block: self.current,
                loops: self.loops.iter().map(|item| item.header).collect(),
                failure,
            });
        }
        Ok(Some(local))
    }

    /// 名称或字段链（括号透明）的根名称表达式；其他形状返回 None。
    pub(super) fn chain_root(&self, expr: ExpressionId) -> Result<Option<ExpressionId>, String> {
        let expr = self.ungroup(expr)?;
        match self.src.expression(expr)?.payload() {
            Expression::Name => Ok(Some(expr)),
            Expression::Member { receiver, .. }
                if self
                    .src
                    .typed
                    .aggregate_projection(self.src.id(expr))
                    .is_some_and(|p| p.kind() == UnitAggregateProjectionKind::Field) =>
            {
                self.chain_root(*receiver)
            }
            _ => Ok(None),
        }
    }

    /// carrier 函数体的返回调用是否从 `source` 交付新描述符：carrier 调用（含范围构造
    /// `rangeView`，其合同来源同样是第一个形参），来源实参恰为来源形参名称或 `this` 本身。前端
    /// 生产者证明（`range_producer::candidates`）同样只承认名称与 `this`，不承认字段链或括号。
    /// 被调方本身须是已证明的生产者（见 `proven_producer`）。
    pub(super) fn produces_from(
        &self,
        call: ExpressionId,
        source: ReturnSource,
    ) -> Result<bool, String> {
        let Some(argument) = self.carrier_source(call)? else {
            return Ok(false);
        };
        let node = self.src.expression(argument)?;
        Ok(match (source, node.payload()) {
            (ReturnSource::Receiver, Expression::This) => true,
            (ReturnSource::Parameter(symbol, _), Expression::Name) => matches!(
                self.src.names.references_at(self.src.unit, node.span()),
                [reference] if reference.target() == &UnitReferenceTarget::Symbol(symbol)
            ),
            _ => false,
        })
    }

    /// 作为一般调用 `outer` 的 Borrow 实参（形参类型 `parameter`）的借用调用：满足前端准入条件的
    /// 保守子集时，返回该调用、其 `from` 实参字段链的根名称与字段链本身。调用方把根（或一级字段）作为外层调用的共享借用
    /// 保留到调用结束（前端 n1、n2）。条件取自前端 `borrow_call_argument` 与
    /// `AdmissionIndex::allows`：函数体为直线（见 `straight_function`）；外层调用结果为 owned、
    /// 无 receiver（调用方判定）；外层调用内没有 `!!`、一元负号或 Nothing 类型的表达式；实参无需
    /// 类型转换（Copyable 结果交给其可空类型的形参除外：前端 `copies`，转换时复制）；内层调用指向
    /// 源码声明，没有 receiver 与 Inout 实参（carrier 调用的 receiver 来源除外）；来源根不是 Inout
    /// 形参。
    pub(super) fn borrow_argument(
        &self,
        expr: ExpressionId,
        outer: ExpressionId,
        parameter: UnitTypeId,
    ) -> Result<Option<BorrowArgument>, String> {
        if !self.straight {
            return Ok(None);
        }
        let call = self.ungroup(expr)?;
        if let Some(map) = self.src.typed.map_require_value(self.src.id(call)).copied() {
            if !self.map_argument_straight
                || !crate::ownership_checking::borrow_result::map_argument::shape(
                    self.src.ast,
                    self.src.typed,
                    self.src.id(outer),
                    self.src.id(expr),
                    parameter,
                    map,
                )
                || self.blocks_borrow_argument(outer)?
            {
                return Ok(None);
            }
            let root = map.receiver().expression();
            let Some(Val::Place(local, _)) = self.name(root)? else {
                return Ok(None);
            };
            let supported = match self.locals[local].root {
                Root::Owned => local >= self.parameters,
                Root::Shared => local < self.parameters,
                Root::Exclusive | Root::Captured => false,
            };
            return Ok(supported.then_some(BorrowArgument {
                call,
                root,
                chain: root,
                copies: false,
            }));
        }
        let Some(inner) = self.src.typed.call(self.src.id(call)) else {
            return Ok(None);
        };
        // carrier 调用（Guide 12 N1a）的来源可以是 receiver，被调方可以是标准库声明。
        let carrier = self.carrier_source(call)?;
        let actual = self.src.typed.expression_type(self.src.id(expr));
        let copies = actual.is_some_and(|actual| {
            self.src.typed.copyability(actual) == Copyability::Copyable
                && matches!(self.src.typed.types().get(parameter),
                    Some(UnitTypeKind::Nullable(inner)) if *inner == actual)
        });
        let receiver_borrow = inner.receiver().is_some_and(|receiver| {
            receiver.mode() == ParameterMode::Borrow
                && inner
                    .borrow_return()
                    .is_some_and(|contract| contract.origin() == BorrowReturnOrigin::Receiver)
        });
        if actual != Some(parameter) && !copies
            || carrier.is_none() && inner.receiver().is_some() && !receiver_borrow
            || !matches!(
                inner.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            || inner
                .arguments()
                .iter()
                .any(|argument| argument.mode() == ParameterMode::Inout)
            || self.blocks_borrow_argument(outer)?
        {
            return Ok(None);
        }
        let argument = match carrier {
            Some(source) => Some(source),
            None => self.borrow_call_source(call)?,
        };
        let Some(argument) = argument else {
            return Ok(None);
        };
        let Some(root) = self.chain_root(argument)? else {
            return Ok(None);
        };
        // 前端 `borrow_call_source_supported`：根为独占绑定（Inout 形参）时不放行。
        let refs = self
            .src
            .names
            .references_at(self.src.unit, self.src.expression(root)?.span());
        let direct = refs.iter().any(|reference| {
            matches!(reference.target(),
                UnitReferenceTarget::Symbol(symbol) if self.inout_parameters.contains(symbol))
        });
        // 前端先把借用局部换成其规范来源（`canonical_borrow_place`）再判定：借用局部的根槽是 Inout
        // 形参（独占根）时同样不放行。
        let through_loan = matches!(self.name(root)?,
            Some(Val::Loan(loan, _)) if self.locals[self.loans[loan].root].root == Root::Exclusive);
        let exclusive = direct || through_loan;
        Ok((!exclusive).then_some(BorrowArgument {
            call,
            root,
            chain: argument,
            copies,
        }))
    }

    /// 外层调用内是否有 `!!`、一元负号或 Nothing 类型的表达式（前端 `AdmissionIndex` 的阻断）。
    fn blocks_borrow_argument(&self, outer: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(outer)?.span();
        let nothing = self.src.builtin(BuiltinType::Nothing)?;
        Ok(self.src.ast.expressions().iter().any(|(id, node)| {
            let inner = node.span();
            span.start() <= inner.start()
                && inner.end() <= span.end()
                && (matches!(
                    node.payload(),
                    Expression::NonNullAssert { .. }
                        | Expression::Prefix {
                            operator: PrefixOperator::Minus,
                            ..
                        }
                ) || self.src.typed.expression_type(self.src.id(id)) == Some(nothing))
        }))
    }

    /// 普通借用实参限于直线函数。局部返回另允许显式 return 和两个出口均可达的名称条件。
    /// 其余条件、穷尽 when 及循环的投影可能多出到达局部返回的边。
    /// 返回 `(straight, straight && !has_lambda)`。
    pub(super) fn straight_function(&self, allow_returns: bool) -> Result<(bool, bool), String> {
        let within = |inner: crate::source::Span| {
            self.span.start <= inner.start() && inner.end() <= self.span.end
        };
        let mut lambda = false;
        for (_, node) in self
            .src
            .ast
            .expressions()
            .iter()
            .filter(|(_, n)| within(n.span()))
        {
            lambda |= matches!(node.payload(), Expression::Lambda { .. });
            match node.payload() {
                Expression::Return { .. } if allow_returns => {}
                Expression::If { condition, .. }
                    if allow_returns
                        && self.symbol_of(*condition)?.is_some()
                        && self
                            .src
                            .typed
                            .ordinary_boolean_outcomes(self.src.id(*condition))
                            == (true, true) => {}
                Expression::If { .. }
                | Expression::When { .. }
                | Expression::Return { .. }
                | Expression::Binary { .. } => return Ok((false, false)),
                _ => {}
            }
        }
        let looping = self.src.ast.statements().iter().any(|(_, node)| {
            within(node.span())
                && matches!(
                    node.payload(),
                    Statement::While { .. } | Statement::For { .. } | Statement::Loop { .. }
                )
        });
        let straight = !looping;
        Ok((straight, straight && !lambda))
    }

    /// 被整体跳过、不逐项投影的子树（表达式 `if`/`when` 与成员/下标链）中若有借用
    /// 结果调用，前端会按其用途报 L0163/L0164，投影无法核对，报告范围外。
    pub(super) fn reject_hidden_borrow_calls(&self, expr: ExpressionId) -> Result<(), String> {
        if self.has_unproven_borrow_call(expr, &[])? {
            return Err("general: borrowed call result outside a proven return".into());
        }
        Ok(())
    }

    /// 只豁免实际作为借用局部初值、且其声明投影成功的那次调用。
    pub(super) fn has_unproven_borrow_call(
        &self,
        expr: ExpressionId,
        bound: &[ExpressionId],
    ) -> Result<bool, String> {
        let span = self.src.expression(expr)?.span();
        Ok(self.src.ast.expressions().iter().any(|(id, node)| {
            let inner = node.span();
            span.start() <= inner.start()
                && inner.end() <= span.end()
                && self.src.typed.call(self.src.id(id)).is_some_and(|call| {
                    !matches!(call.result_source(), CallableResultSource::Owned)
                })
                && !bound.contains(&id)
        }))
    }

    /// carrier 调用（Guide 12 N1a）的来源表达式：合同的唯一来源是形参时取对应实参（带 `&` 或需要
    /// 转换的不承认），是 receiver 时取 receiver 表达式。非 carrier 调用返回 None。
    pub(super) fn carrier_source(
        &self,
        call: ExpressionId,
    ) -> Result<Option<ExpressionId>, String> {
        let Some(facts) = self.src.typed.call(self.src.id(call)) else {
            return Ok(None);
        };
        let CallableResultSource::Carrier(contract) = facts.result_source() else {
            return Ok(None);
        };
        match contract.origin() {
            BorrowReturnOrigin::Receiver => {
                Ok(facts
                    .receiver()
                    .and_then(|receiver| match receiver.origin() {
                        UnitCallReceiverOrigin::Expression(expr) => Some(expr.expression()),
                        _ => None,
                    }))
            }
            BorrowReturnOrigin::Parameter(index) => self.parameter_source(call, facts, index),
        }
    }

    /// 借用调用 `from` 位置的来源表达式：形参来源取对应实参（带 `&` 标记或需要可空转换的不承认），
    /// receiver 来源（`borrow T from this`）在 Borrow receiver 且显式表达式接收者时取 receiver 表达式。
    pub(super) fn borrow_call_source(
        &self,
        call: ExpressionId,
    ) -> Result<Option<ExpressionId>, String> {
        let Some(facts) = self.src.typed.call(self.src.id(call)) else {
            return Ok(None);
        };
        let CallableResultSource::Borrow(callee) = facts.result_source() else {
            return Ok(None);
        };
        match callee.origin() {
            BorrowReturnOrigin::Parameter(index) => self.parameter_source(call, facts, index),
            BorrowReturnOrigin::Receiver => {
                if let Expression::Call { callee, .. } = self.src.expression(call)?.payload()
                    && matches!(
                        self.src.expression(*callee)?.payload(),
                        Expression::Member { safe: true, .. }
                    )
                {
                    return Ok(None);
                }
                Ok(facts.receiver().and_then(|receiver| {
                    if receiver.mode() != ParameterMode::Borrow {
                        return None;
                    }
                    match receiver.origin() {
                        UnitCallReceiverOrigin::Expression(expr)
                            if expr.source_unit() == self.src.unit =>
                        {
                            Some(expr.expression())
                        }
                        _ => None,
                    }
                }))
            }
        }
    }

    /// 调用中绑定到第 `index` 个形参的实参表达式；带 `&` 标记或需要类型转换时为 None。
    fn parameter_source(
        &self,
        call: ExpressionId,
        facts: &UnitCallDescriptor,
        index: usize,
    ) -> Result<Option<ExpressionId>, String> {
        let Expression::Call { arguments, .. } = self.src.expression(call)?.payload() else {
            return Err("general: expected a call expression".into());
        };
        let Some(binding) = facts
            .arguments()
            .iter()
            .find(|binding| binding.parameter_index() == index)
        else {
            return Ok(None);
        };
        Ok(self.unconverted_argument(arguments, binding))
    }

    /// 具名实参按同轮选中的映射取回，不能把形参顺序当作源码顺序。
    fn unconverted_argument(
        &self,
        arguments: &[CallArgument],
        binding: &UnitCallArgumentDescriptor,
    ) -> Option<ExpressionId> {
        let argument = arguments.get(binding.argument_index())?;
        let ty = self.src.typed.expression_type(self.src.id(argument.value));
        (argument.mode_marker.is_none() && ty == Some(binding.parameter_type()))
            .then_some(argument.value)
    }
}
