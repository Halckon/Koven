//! 闭包捕获 L3（闭包捕获提案 §3）：lambda 体作为独立的 callable 投影成单独的内核输入（Guide 07：
//! lambda 是 callable，`return` 退出最近的 lambda）。与前端 `check_lambda` 相同，体从空状态开始，
//! lambda 形参按函数类型的形参模式建槽，末尾的表达式语句是结果值。
//!
//! 本步只投影不捕获跟踪值的 lambda（外层 `touches` 为假）：体内自己的局部与形参由体的输入判定；
//! 对 lambda 外符号的写入与独占借用（未跟踪的捕获）报告范围外。
use super::{Builder, Source};
use crate::host::bytes;
use koven_offline_kernel::input::Edge;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{Expression, Statement},
    source::Span as SourceSpan,
    type_checking::UnitTypeKind,
};

impl Builder<'_> {
    /// 投影 lambda 体，把它（及其中嵌套的 lambda 体）的内核输入加入本投影。
    pub(super) fn project_lambda_body(&mut self, lambda: ExpressionId) -> Result<(), String> {
        let node = self.src.expression(lambda)?;
        let Expression::Lambda {
            opener_span,
            parameters,
            arrow_span,
            body,
            ..
        } = node.payload()
        else {
            return Err("general: expected a lambda".into());
        };
        let span = node.span();
        self.reject_outer_writes(lambda, span)?;
        let ty = self
            .src
            .typed
            .expression_type(self.src.id(lambda))
            .ok_or("general: unresolved lambda type")?;
        let Some(UnitTypeKind::Function {
            parameters: types, ..
        }) = self.src.typed.types().get(ty)
        else {
            return Err("general: lambda without a function type".into());
        };
        // 无 header 的单形参 lambda 绑定隐式 `it`（锚定在 `{`）。
        let names = if arrow_span.is_none() && types.len() == 1 {
            vec![*opener_span]
        } else {
            parameters.clone()
        };
        if names.len() != types.len() {
            return Err("general: lambda parameters do not match its type".into());
        }
        let Statement::LambdaBody { elements } = self.src.statement(*body)?.payload() else {
            return Err("general: lambda without a body".into());
        };
        let src = Source {
            ast: self.src.ast,
            names: self.src.names,
            typed: self.src.typed,
            unit: self.src.unit,
        };
        let mut inner = Builder::new(src, self.text, bytes(span), self.borrowed_receiver)?;
        inner.current = inner.block();
        inner.enclosing_loop = self.within_loop();
        for (name, parameter) in names.iter().zip(types) {
            let symbol = inner.src.symbol_at(*name, SymbolKind::LambdaParameter)?;
            inner.bind_parameter(symbol, parameter.mode(), bytes(*name))?;
        }
        inner.parameters = inner.locals.len();
        inner.statements(elements, true)?;
        inner.close_loans(0);
        inner.finish(Edge::Return);
        let projection = inner.into_projection()?;
        let block = self.current;
        self.lambdas
            .extend(projection.into_inputs().map(|input| (block, input)));
        Ok(())
    }

    /// 体内对 lambda 外符号的赋值或独占借用：前端按捕获规则判定（L0134/L0135），体的输入看不到
    /// 这些符号，报告范围外。体内自己的局部与形参不受限制；字段等其他形状的目标同样报告范围外。
    fn reject_outer_writes(&self, lambda: ExpressionId, span: SourceSpan) -> Result<(), String> {
        let mut places = self.exclusive_places((span.start(), span.end()))?;
        for (id, node) in self.src.ast.expressions().iter() {
            let inner = node.span();
            if span.start() <= inner.start()
                && inner.end() <= span.end()
                && id != lambda
                && let Expression::Assignment { target, .. } = node.payload()
            {
                places.push(*target);
            }
        }
        for place in places {
            let inside = match self.symbol_of(place)? {
                Some(symbol) => self.declared_within(symbol, span)?,
                None => false,
            };
            if !inside {
                return Err("general: lambda writes outside its body".into());
            }
        }
        Ok(())
    }

    /// 符号的声明是否在区间内。外层出现在独占位置的名称都会被外层建槽（`exclusive_names` 扫描整个
    /// 函数），使 lambda 走捕获的投影，因此本步中外层名称不会到达这里；保留它作为“体的输入看不到
    /// 外层符号”的防线。
    fn declared_within(&self, symbol: UnitSymbolId, span: SourceSpan) -> Result<bool, String> {
        if symbol.source_unit() != self.src.unit {
            return Ok(false);
        }
        let declared = self.src.names.source_units()[self.src.unit.index()]
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.id() == symbol.symbol())
            .ok_or("general: unresolved symbol")?
            .span();
        Ok(span.start() <= declared.start() && declared.end() <= span.end())
    }
}
