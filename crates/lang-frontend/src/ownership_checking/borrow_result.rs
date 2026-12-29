//! 普通借用的实际来源、结果绑定依赖与显式终止事实。

use crate::{
    ast::{ExpressionId, TypeRefId},
    parser::{Expression, NameMarker, ParsedFile},
    source::Span,
};

use super::OwnershipCheckingError;

mod call;
pub(crate) use call::borrow_result_call;

pub(super) mod map_argument;

mod source;
pub(crate) use source::borrow_return_source;

/// 从实际返回表达式验证的来源；E/T 保持 single 与 source-qualified unit 的 ID 边界。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorrowReturnOriginFact<E, T> {
    expression: E,
    origin: T,
    declaration_span: Span,
}

impl<E: Copy, T> BorrowReturnOriginFact<E, T> {
    pub(crate) const fn new(expression: E, origin: T, declaration_span: Span) -> Self {
        Self {
            expression,
            origin,
            declaration_span,
        }
    }

    /// 返回实际交付的表达式 identity。
    #[must_use]
    pub const fn expression(&self) -> E {
        self.expression
    }

    /// 返回已验证的稳定 place/receiver 来源。
    #[must_use]
    pub const fn origin(&self) -> &T {
        &self.origin
    }

    /// 返回声明端 borrow marker，供下游未支持诊断定位。
    #[must_use]
    pub const fn declaration_span(&self) -> Span {
        self.declaration_span
    }
}

/// 已证明交付新内联 descriptor 的实际根；与既有存储借用返回分离。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeReturnOriginFact<E, T> {
    expression: E,
    origin: T,
    declaration_span: Span,
    inline_source: Option<[BorrowSourceLoan<E>; 2]>,
}
impl<E: Copy, T> RangeReturnOriginFact<E, T> {
    pub(crate) const fn new(expression: E, origin: T, declaration_span: Span) -> Self {
        Self {
            expression,
            origin,
            declaration_span,
            inline_source: None,
        }
    }
    pub(crate) fn with_inline_source(mut self, source: Option<[BorrowSourceLoan<E>; 2]>) -> Self {
        self.inline_source = source;
        self
    }

    /// Actual returned provider source and its imported-entry BorrowCall acquisition.
    pub const fn inline_source(&self) -> Option<[BorrowSourceLoan<E>; 2]> {
        self.inline_source
    }
    /// 实际返回构造/已证明转发的表达式。
    pub const fn expression(&self) -> E {
        self.expression
    }
    /// 经过实际 source 操作数验证的根。
    pub const fn origin(&self) -> &T {
        &self.origin
    }
    /// 真实 producer from 标记。
    pub const fn declaration_span(&self) -> Span {
        self.declaration_span
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ReturnSource<S> {
    pub(crate) symbol: Option<S>,
    pub(crate) is_receiver: bool,
    pub(crate) span: Span,
    pub(crate) marker: Span,
    pub(crate) type_ref: TypeRefId,
    pub(crate) new_range: bool,
}

/// 新 descriptor 的短期使用边界，不延长普通 borrow val 的来源寿命。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeUseSite<E> {
    /// metadata 与根依赖保持到同步 Borrow 调用结束。
    Call(E),
    /// metadata 与 hidden root 由既有 provider 正常退出计划结束。
    Iteration,
}

/// 真实构造调用的 source loan 被短期 descriptor/provider 延续。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeUseFact<E, T> {
    pub(crate) expression: E,
    pub(crate) source_loan: BorrowSourceLoan<E>,
    pub(crate) upstream_source: Option<BorrowSourceLoan<E>>,
    pub(crate) origin: T,
    pub(crate) site: RangeUseSite<E>,
}
impl<E: Copy, T> RangeUseFact<E, T> {
    /// 实际求值的新 descriptor 调用。
    pub const fn expression(&self) -> E {
        self.expression
    }
    /// 构造调用实际建立并续接的来源 loan。
    pub const fn source_loan(&self) -> BorrowSourceLoan<E> {
        self.source_loan
    }
    /// 普通借用调用交给 Range 的真实上游 source loan；不在 Range 返回时结束。
    pub const fn upstream_source_loan(&self) -> Option<BorrowSourceLoan<E>> {
        self.upstream_source
    }
    /// 从实际来源操作数验证的根 owner/place。
    pub const fn origin(&self) -> &T {
        &self.origin
    }
    /// 短期使用结束边界，不能提升为持久绑定。
    pub const fn site(&self) -> RangeUseSite<E> {
        self.site
    }
}

/// Group 透明；普通包装调用只沿 Phase 2 发布的唯一实际来源实参追踪。
pub(crate) fn origin_expression(
    parsed: &ParsedFile,
    mut expression: ExpressionId,
    call_source: impl Fn(ExpressionId) -> Option<ExpressionId>,
) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
    loop {
        match parsed.ast().expressions().get(expression)?.payload() {
            Expression::Group { expression: inner } => expression = *inner,
            Expression::Call { .. } => {
                let Some(source) = call_source(expression) else {
                    return Ok(None);
                };
                expression = source;
            }
            Expression::Name | Expression::This | Expression::Member { .. } => {
                return Ok(Some(expression));
            }
            _ => return Ok(None),
        }
    }
}

impl super::OwnershipCheckedFile {
    /// 实际返回来源证明；不将它当作 caller loan 的结束/恢复计划。
    #[must_use]
    pub fn borrow_return_origins(
        &self,
    ) -> &[BorrowReturnOriginFact<ExpressionId, super::LoanTarget>] {
        &self.borrow_return_origins
    }
}

impl super::CompilationUnitOwnership {
    /// source-qualified 的实际返回来源证明。
    #[must_use]
    pub fn borrow_return_origins(
        &self,
    ) -> &[BorrowReturnOriginFact<crate::type_checking::UnitExpressionId, super::UnitLoanTarget>]
    {
        &self.borrow_return_origins
    }
}

pub(crate) const fn marker_span(marker: NameMarker) -> Span {
    match marker {
        NameMarker::Present(span) | NameMarker::Missing(span) | NameMarker::Error(span) => span,
    }
}

/// 被结果延续的原调用 loan identity；不把来源重新借成无关的 loan。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorrowSourceLoan<E> {
    pub(crate) call: E,
    pub(crate) argument: E,
}
impl<E: Copy> BorrowSourceLoan<E> {
    /// 建立来源 loan 的调用。
    pub const fn call(&self) -> E {
        self.call
    }
    /// 建立来源 loan 的实参。
    pub const fn argument(&self) -> E {
        self.argument
    }
}

/// borrow val 的实际存储种类；新 metadata 不拥有根或元素。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BorrowBindingStorage {
    /// 借用既有普通值存储。
    BorrowedStorage,
    /// 借用既有 carrier metadata，保留父 metadata 依赖。
    BorrowedCarrierMetadata,
    /// 新交付的 root-flat 内联描述符存储。
    NewRangeDescriptor,
}

/// 确定结果绑定的存储种类、真实来源 lease、来源 loan 与必要父依赖。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorrowBindingFact<E, S, T> {
    pub(crate) binding: S,
    pub(crate) initializer: E,
    pub(crate) storage: BorrowBindingStorage,
    pub(crate) origin: T,
    pub(crate) parent: Option<S>,
    pub(crate) source_loan: Option<BorrowSourceLoan<E>>,
    pub(crate) upstream_range_source: Option<BorrowSourceLoan<E>>,
    pub(crate) marker: Span,
    pub(crate) cursor: bool,
}
impl<E: Copy, S: Copy, T> BorrowBindingFact<E, S, T> {
    /// 结果 loan 的唯一绑定 identity。
    pub const fn binding(&self) -> S {
        self.binding
    }
    /// 完成初始化的源码表达式。
    pub const fn initializer(&self) -> E {
        self.initializer
    }
    /// 返回既有存储借用或新描述符交付的明确事实。
    pub const fn storage(&self) -> BorrowBindingStorage {
        self.storage
    }
    /// 经过别名和投影解析的来源 lease；新 metadata 由 storage() 区分。
    pub const fn origin(&self) -> &T {
        &self.origin
    }
    /// shared 重借用依赖的父结果绑定。
    pub const fn parent(&self) -> Option<S> {
        self.parent
    }
    /// 调用返回时交接给结果的来源 loan；stable-place 绑定没有调用 loan。
    pub const fn source_loan(&self) -> Option<BorrowSourceLoan<E>> {
        self.source_loan
    }
    /// 新 Range 接管的普通借用调用来源；必须与两层结果一起延续到本绑定结束。
    pub const fn upstream_range_source(&self) -> Option<BorrowSourceLoan<E>> {
        self.upstream_range_source
    }
    /// 显式 `borrow val`/`borrow var` 的建立位置。
    pub const fn marker_span(&self) -> Span {
        self.marker
    }
    /// 是否以 `borrow var` 声明；它的 origin 是整个根。
    pub const fn is_cursor(&self) -> bool {
        self.cursor
    }
}

/// `borrow var` 的一次换绑（SPEC-1381）。新来源与声明时的来源同根，游标的持有不间断。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorrowRebindFact<E, S> {
    pub(crate) binding: S,
    pub(crate) assignment: E,
    pub(crate) value: E,
    pub(crate) source_loan: Option<BorrowSourceLoan<E>>,
}
impl<E: Copy, S: Copy> BorrowRebindFact<E, S> {
    /// 被换绑的游标。
    pub const fn binding(&self) -> S {
        self.binding
    }
    /// 换绑所在的赋值表达式。
    pub const fn assignment(&self) -> E {
        self.assignment
    }
    /// 提供新来源的右侧表达式。
    pub const fn value(&self) -> E {
        self.value
    }
    /// 右侧经借用调用取得来源时的调用 loan；调用返回后由游标的整根 loan 覆盖。
    pub const fn source_loan(&self) -> Option<BorrowSourceLoan<E>> {
        self.source_loan
    }
}

/// 实际可达边上的结果结束；子结果先结束，然后解除其来源/父依赖，最后清理 owner。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorrowBindingEndFact<S, P> {
    pub(crate) binding: S,
    pub(crate) point: P,
}
impl<S: Copy, P: Copy> BorrowBindingEndFact<S, P> {
    /// 被结束的结果 loan identity。
    pub const fn binding(&self) -> S {
        self.binding
    }
    /// 终止边；同点的 owner drop 必须在这些结果终止之后。
    pub const fn point(&self) -> P {
        self.point
    }
}

/// 普通借用结果在一次具名同步调用中的非逃逸使用；不创造局部 binding 或 owner。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorrowCallUseFact<E, S, T, P> {
    pub(crate) expression: E,
    pub(crate) call: E,
    pub(crate) argument: E,
    pub(crate) source_loan: BorrowSourceLoan<E>,
    pub(crate) origin: T,
    pub(crate) parent: Option<S>,
    pub(crate) end_point: P,
}
impl<E: Copy, S: Copy, T, P: Copy> BorrowCallUseFact<E, S, T, P> {
    /// 去除透明 Group 后的实际借用结果调用。
    pub const fn expression(&self) -> E {
        self.expression
    }
    /// 同步消费结果的外层调用。
    pub const fn call(&self) -> E {
        self.call
    }
    /// 外层调用的原始源码 operand，保留 Group identity。
    pub const fn argument(&self) -> E {
        self.argument
    }
    /// 被结果继续持有的原始来源 loan。
    pub const fn source_loan(&self) -> BorrowSourceLoan<E> {
        self.source_loan
    }
    /// 来源的 canonical lease；不是结果 payload 的存储地址或类型。
    pub const fn origin(&self) -> &T {
        &self.origin
    }
    /// 若来源是已有显式借用绑定，保留其依赖且不提前终止它。
    pub const fn parent(&self) -> Option<S> {
        self.parent
    }
    /// 结果及来源链在直接交付时于外层 CallReturn 结束，在复制时于外层实参完成后结束。
    pub const fn end_point(&self) -> P {
        self.end_point
    }
}

/// 借用结果在一次插值、比较或成员读取中的同步只读使用；来源借用持续到 `consumer` 完成。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorrowReadFact<E, T> {
    pub(crate) consumer: E,
    pub(crate) operand: E,
    pub(crate) source_loan: BorrowSourceLoan<E>,
    pub(crate) origin: T,
}
impl<E: Copy, T> BorrowReadFact<E, T> {
    /// 持有来源借用的运算、字符串或成员表达式。
    pub const fn consumer(&self) -> E {
        self.consumer
    }
    /// 使用处的源码操作数，含分组括号与只读成员链。
    pub const fn operand(&self) -> E {
        self.operand
    }
    /// 被结果继续持有的原始来源 loan；其 `call` 即借用结果调用。
    pub const fn source_loan(&self) -> BorrowSourceLoan<E> {
        self.source_loan
    }
    /// 来源的 canonical lease。
    pub const fn origin(&self) -> &T {
        &self.origin
    }
}

// Original Unit checker witness, internal until confirmed by the owning product.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClosedRangeJoin<E, S, P> {
    pub(crate) control: E,
    pub(crate) terminal: Option<E>,
    pub(crate) terminal_move: Option<ClosedRangeJoinTerminalMove<E, S>>,
    pub(crate) continuing_move: Option<ClosedRangeJoinContinuingMove<E, S>>,
    pub(crate) binding: S,
    pub(crate) root: S,
    pub(crate) end: P,
    pub(crate) consume: E,
    pub(crate) consumed_operand: E,
}

/// Exact checker candidate, separately certified against final Unit facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AliasRangeReplacement<E, S, P> {
    pub(crate) control: E,
    pub(crate) bindings: [S; 2],
    pub(crate) backing: S,
    pub(crate) spare: S,
    pub(crate) spare_origin: Span,
    pub(crate) spare_decl: crate::type_checking::UnitStatementId,
    pub(crate) rhs: [E; 2],
    pub(crate) end: P,
    pub(crate) moves: [(E, E); 2],
}

/// Planner-sealed normal lexical sibling delivery; no interpreter state is exported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LexicalAliasReplacement<E, S> {
    pub(crate) control: E,
    pub(crate) bindings: [S; 2],
    pub(crate) backing: S,
    pub(crate) call: E,
    pub(crate) operand: E,
}

/// An exact distinct local owner moved only on the terminal arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClosedRangeJoinTerminalMove<E, S> {
    pub(crate) call: E,
    pub(crate) operand: E,
    pub(crate) root: S,
}

// Exact true-arm move of a distinct owner that reaches the ordinary join.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClosedRangeJoinContinuingMove<E, S> {
    pub(crate) movement: ClosedRangeJoinTerminalMove<E, S>,
    pub(crate) birth: crate::source::Span,
}

/// The two cuts of one selected, not independently publishable, scoped pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClosedRangePair<E, S, P> {
    pub(crate) lanes: [ClosedRangeJoin<E, S, P>; 2],
    pub(crate) initializers: [E; 2],
    pub(crate) owned_entry: Option<S>,
    pub(crate) common_backing: bool,
}

/// Distinct checked transfer roles for a named Range loop. A continue cannot
/// consume the provider/source retirement assigned to a break.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NamedRangeLoopTransfer<E> {
    /// Leaves this loop and retires its provider.
    Break(E),
    /// Returns to this loop's header, retaining its provider.
    Continue(E),
    /// Leaves the function and retires this provider and its original owner.
    Return(E),
}

/// A candidate to verify against actual provider exit/end and value delivery.
/// Kept distinct from a closed if or a declaration-scope lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NamedRangeLoopReuse<E, S, P> {
    pub(crate) loop_exit: P,
    pub(crate) source: E,
    pub(crate) body_control: E,
    pub(crate) transfer: Option<NamedRangeLoopTransfer<E>>,
    pub(crate) binding: S,
    pub(crate) root: S,
    pub(crate) observer: E,
    pub(crate) end: P,
    pub(crate) consume: E,
    pub(crate) consumed_operand: E,
}

/// Internal, post-handoff trace for a direct List-backed borrowed result.
/// This identifies the checked evaluation and actual function body. It does not
/// authorize the producer's returned projection or a planner-confirmed lifetime end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IndexedBorrowBindingTrace<E, S, T> {
    pub(crate) caller: crate::type_checking::UnitItemId,
    pub(crate) caller_declaration: crate::name_resolution::DeclarationId,
    pub(crate) binding: S,
    pub(crate) initializer: E,
    pub(crate) callee: crate::name_resolution::DeclarationId,
    pub(crate) source: BorrowSourceLoan<E>,
    pub(crate) origin: T,
    pub(crate) begin: Span,
}

pub(crate) const INDEXED_RETURN_REFUSAL: &str =
    "borrowed indexed field return requires ordered projection lowering";

/// Internal producer observation, not a place, accepted return, or lowering
/// receipt. The element address and subsequent fields retain evaluation order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IndexedBorrowReturnTrace {
    pub(crate) return_span: Span,
    pub(crate) declaration: crate::name_resolution::DeclarationId,
    pub(crate) item: crate::type_checking::UnitItemId,
    pub(crate) source: crate::name_resolution::UnitSymbolId,
    pub(crate) declared_contract: crate::type_checking::BorrowReturnContract,
    pub(crate) address: crate::type_checking::UnitElementPlaceDescriptor,
    pub(crate) middle: Option<crate::type_checking::UnitAggregateProjectionDescriptor>,
    pub(crate) leaf: crate::type_checking::UnitAggregateProjectionDescriptor,
}

impl IndexedBorrowReturnTrace {
    /// Confirm the producer still names the original signed Borrow formal.
    /// Callers must separately authenticate the body item and final receipt.
    pub(crate) fn matches_declared_contract(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
    ) -> bool {
        use crate::type_checking::{
            BorrowReturnOrigin, BuiltinType, ParameterMode, UnitCallableTarget,
        };
        let source_unit = self.item.source_unit();
        let Some(signature) = typed.signatures().declaration(self.declaration) else {
            return false;
        };
        let Some(callable) = signature.callable() else {
            return false;
        };
        let BorrowReturnOrigin::Parameter(parameter) = self.declared_contract.origin() else {
            return false;
        };
        self.source.source_unit() == source_unit
            && signature.symbol().source_unit() == source_unit
            && self.address.expression().source_unit() == source_unit
            && self.leaf.expression().source_unit() == source_unit
            && callable.target() == UnitCallableTarget::Declaration(self.declaration)
            && callable.receiver().is_none()
            && callable.has_body()
            && typed.types().builtin(BuiltinType::String) == Some(callable.return_type())
            && callable.borrow_return() == Some(self.declared_contract)
            && callable.parameters().get(parameter).is_some_and(|formal| {
                formal.symbol() == Some(self.source) && formal.mode() == ParameterMode::Borrow
            })
    }
}

/// Joined checked facts only. The eventual lowering contract still needs planner
/// transport and instance identity; this row never discharges diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IndexedBorrowContinuity<E, S, P> {
    pub(crate) caller: crate::type_checking::UnitItemId,
    pub(crate) call: E,
    pub(crate) producer: IndexedBorrowReturnTrace,
    pub(crate) end: BorrowBindingEndFact<S, P>,
}

/// 只读、原子发布的 caller continuation 与转发合同。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorrowResultFacts<E, S, T, P> {
    pub(crate) bindings: Vec<BorrowBindingFact<E, S, T>>,
    pub(crate) indexed_return_traces: Vec<IndexedBorrowReturnTrace>,
    pub(crate) indexed_binding_traces: Vec<IndexedBorrowBindingTrace<E, S, T>>,
    pub(crate) indexed_continuities: Vec<IndexedBorrowContinuity<E, S, P>>,
    pub(crate) rebinds: Vec<BorrowRebindFact<E, S>>,
    pub(crate) ends: Vec<BorrowBindingEndFact<S, P>>,
    pub(crate) alias_range_replacements: Vec<AliasRangeReplacement<E, S, P>>,
    pub(crate) lexical_alias_replacements: Vec<LexicalAliasReplacement<E, S>>,
    pub(crate) closed_range_joins: Vec<ClosedRangeJoin<E, S, P>>,
    pub(crate) closed_range_pairs: Vec<ClosedRangePair<E, S, P>>,
    pub(crate) named_range_loop_reuses: Vec<NamedRangeLoopReuse<E, S, P>>,
    pub(crate) forwarded: Vec<BorrowSourceLoan<E>>,
    pub(crate) range_returns: Vec<RangeReturnOriginFact<E, T>>,
    pub(crate) range_uses: Vec<RangeUseFact<E, T>>,
    pub(crate) call_uses: Vec<BorrowCallUseFact<E, S, T, P>>,
    pub(crate) reads: std::collections::BTreeMap<E, BorrowReadFact<E, T>>,
}
impl<E, S, T, P> Default for BorrowResultFacts<E, S, T, P> {
    fn default() -> Self {
        Self {
            bindings: Vec::new(),
            indexed_return_traces: Vec::new(),
            indexed_binding_traces: Vec::new(),
            indexed_continuities: Vec::new(),
            rebinds: Vec::new(),
            ends: Vec::new(),
            alias_range_replacements: Vec::new(),
            lexical_alias_replacements: Vec::new(),
            closed_range_joins: Vec::new(),
            closed_range_pairs: Vec::new(),
            named_range_loop_reuses: Vec::new(),
            forwarded: Vec::new(),
            range_returns: Vec::new(),
            range_uses: Vec::new(),
            call_uses: Vec::new(),
            reads: std::collections::BTreeMap::new(),
        }
    }
}
impl<E, S, T, P> BorrowResultFacts<E, S, T, P> {
    /// Merge checker-side facts for one source. The planner publishes the
    /// authoritative end rows separately after validating actual exits.
    pub(crate) fn append_checked_source(&mut self, source: Self)
    where
        E: Ord,
    {
        self.reads.extend(source.reads);
        self.range_returns.extend(source.range_returns);
        self.range_uses.extend(source.range_uses);
        self.call_uses.extend(source.call_uses);
        self.bindings.extend(source.bindings);
        self.rebinds.extend(source.rebinds);
        self.indexed_return_traces
            .extend(source.indexed_return_traces);
        self.indexed_binding_traces
            .extend(source.indexed_binding_traces);
        self.forwarded.extend(source.forwarded);
        self.alias_range_replacements
            .extend(source.alias_range_replacements);
        self.closed_range_joins.extend(source.closed_range_joins);
        self.closed_range_pairs.extend(source.closed_range_pairs);
        self.named_range_loop_reuses
            .extend(source.named_range_loop_reuses);
    }

    /// 源码求值顺序的普通借用结果同步消费及明确终止证明。
    pub fn call_uses(&self) -> &[BorrowCallUseFact<E, S, T, P>] {
        &self.call_uses
    }
    /// 以借用结果调用为键的同步只读使用。
    pub fn reads(&self) -> &std::collections::BTreeMap<E, BorrowReadFact<E, T>> {
        &self.reads
    }
    /// 源码顺序的 shared 结果绑定。
    pub fn bindings(&self) -> &[BorrowBindingFact<E, S, T>] {
        &self.bindings
    }
    /// `borrow var` 的已证明换绑。
    pub fn rebinds(&self) -> &[BorrowRebindFact<E, S>] {
        &self.rebinds
    }
    /// 实际终止边，保留子结果先于父结果的顺序。
    pub fn ends(&self) -> &[BorrowBindingEndFact<S, P>] {
        &self.ends
    }
    /// 新 descriptor 的实际返回根证明；不使用普通借用返回 ABI。
    pub fn range_return_origins(&self) -> &[RangeReturnOriginFact<E, T>] {
        &self.range_returns
    }
    /// 返回实际交付给 caller 的来源 loan，不能在 CallReturn 结束。
    pub fn forwarded_source_loans(&self) -> &[BorrowSourceLoan<E>] {
        &self.forwarded
    }
    /// 同步调用/for 的短期新 descriptor 及真实根来源。
    pub fn range_uses(&self) -> &[RangeUseFact<E, T>] {
        &self.range_uses
    }
}

pub(crate) type FileBorrowResults = BorrowResultFacts<
    ExpressionId,
    crate::name_resolution::SymbolId,
    super::LoanTarget,
    super::DropPoint,
>;
pub(crate) type UnitBorrowResults = BorrowResultFacts<
    crate::type_checking::UnitExpressionId,
    crate::name_resolution::UnitSymbolId,
    super::UnitLoanTarget,
    super::UnitDropPoint,
>;

impl super::OwnershipCheckedFile {
    /// 显式结果绑定及其来源延续、父依赖和终止边。
    pub fn borrow_results(&self) -> &FileBorrowResults {
        &self.borrow_results
    }
}
impl super::CompilationUnitOwnership {
    /// source-qualified 的结果 continuation 与终止边。
    pub fn borrow_results(&self) -> &UnitBorrowResults {
        &self.borrow_results
    }
}

/// 本片只发布直线 caller 事实，不将短期结果/source 链推送到未证明 CFG。
#[cfg(test)]
pub(crate) fn call_use_is_straight_line(parsed: &ParsedFile, call: ExpressionId) -> bool {
    use crate::parser::{Item, PrefixOperator, Statement};
    let Ok(call_node) = parsed.ast().expressions().get(call) else {
        return false;
    };
    let contains = |outer: Span, inner: Span| {
        outer.source_id() == inner.source_id()
            && outer.start() <= inner.start()
            && inner.end() <= outer.end()
    };
    let Some(function) = parsed
        .ast()
        .items()
        .iter()
        .filter(|(_, node)| {
            matches!(node.payload(), Item::Function { .. })
                && contains(node.span(), call_node.span())
        })
        .map(|(_, node)| node.span())
        .min_by_key(|span| span.end() - span.start())
    else {
        return false;
    };
    !parsed.ast().expressions().iter().any(|(_, node)| {
        contains(function, node.span())
            && matches!(
                node.payload(),
                Expression::If { .. }
                    | Expression::When { .. }
                    | Expression::Return { .. }
                    | Expression::Binary { .. }
            )
            || contains(call_node.span(), node.span())
                && matches!(
                    node.payload(),
                    Expression::NonNullAssert { .. }
                        | Expression::Prefix {
                            operator: PrefixOperator::Minus,
                            ..
                        }
                )
    }) && !parsed.ast().statements().iter().any(|(_, node)| {
        contains(function, node.span())
            && matches!(
                node.payload(),
                Statement::While { .. } | Statement::For { .. } | Statement::Loop { .. }
            )
    })
}
