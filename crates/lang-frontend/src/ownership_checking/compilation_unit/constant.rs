//! Independent constant ownership capability; never converts to the base native input.
use std::sync::Arc;

use super::{CompilationUnitOwnership, OwnershipCheckingError, analysis};
use crate::{
    name_resolution::{SourceUnitInput, ValidatedCompilationUnitNames},
    ownership_checking::ConstantMaterializationKind,
    source::SourceMap,
    type_checking::{
        ConstEnabledTypedUnit, TypeEnvironment, UnitConstantUseDescriptor, UnitExpressionId,
    },
};

/// One runtime use of the exact Phase 2 constant value; cleanup is in the same ownership product.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitConstantMaterializationPlan {
    pub(super) descriptor: UnitConstantUseDescriptor,
    pub(super) kind: ConstantMaterializationKind,
}

impl UnitConstantMaterializationPlan {
    /// 返回该次读取的 source-qualified identity、target、精确类型与编译期值。
    #[must_use]
    pub const fn descriptor(&self) -> &UnitConstantUseDescriptor {
        &self.descriptor
    }

    /// 返回标量 inline 或独立 String temporary 的物化类别。
    #[must_use]
    pub const fn kind(&self) -> ConstantMaterializationKind {
        self.kind
    }
}

/// 专用常量 ownership recovery；无完整物化/drop 事实时不能产生 validated capability。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompilationUnitConstantOwnership(CompilationUnitOwnership);

impl CompilationUnitConstantOwnership {
    /// 返回普通 ownership 事实；克隆该 recovery 也不能通过基础 validate。
    #[must_use]
    pub const fn ownership(&self) -> &CompilationUnitOwnership {
        &self.0
    }

    /// 错误或 deferred 时为 None；空切片表示没有运行时常量读取。
    #[must_use]
    pub fn materializations(&self) -> Option<&[UnitConstantMaterializationPlan]> {
        self.0.constant_materializations.as_deref()
    }

    /// 错误或 deferred 时为 None；空切片表示没有实际访问的短路表达式。
    #[must_use]
    pub fn short_circuits(&self) -> Option<&[UnitShortCircuitPlan]> {
        self.0.short_circuits.as_deref()
    }

    /// 同一轮 typed 分析的克隆保留身份；相同源码的重新分析不保留身份。
    #[must_use]
    pub fn is_compatible_with(&self, typed: &ConstEnabledTypedUnit) -> bool {
        Arc::ptr_eq(
            &self.0.provenance.typed_analysis_owner,
            typed.types().analysis_owner(),
        )
    }

    /// 仅在主分析已原子发布完整物化与短路事实时验证；不会取得基础 native capability。
    pub fn validate(self) -> Result<ConstEnabledOwnedUnit, Box<Self>> {
        if self.0.provenance.typed_const_is_valid
            && self.0.deferred.is_empty()
            // Prepared resource joins are not a constant lowering capability.
            && self.0.when_observation.is_none()
            && self.0.nullable_lexical_resource.is_none()
            && self.0.prepared_partial_resources.is_empty()
            && self.0.prepared_loop_resources.is_empty()
            && self.0.constant_materializations.is_some()
            && self.0.short_circuits.is_some()
            && self.0.ownership_primitives_are_valid()
            && self.0.field_replacements_are_valid()
            && self.0.iterations_are_valid()
        {
            Ok(ConstEnabledOwnedUnit(self))
        } else {
            Err(Box::new(self))
        }
    }
}

/// 常量专用无错误、无 deferred 的 unit ownership capability。
///
/// ```compile_fail,E0308
/// use lang_frontend::ownership_checking::{ConstEnabledOwnedUnit, ValidatedCompilationUnitOwnership};
/// fn reject(owned: &ConstEnabledOwnedUnit) {
///     let base: &ValidatedCompilationUnitOwnership = owned;
/// }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstEnabledOwnedUnit(CompilationUnitConstantOwnership);

impl ConstEnabledOwnedUnit {
    /// 返回同一分析的 loan、delivery、capture 和 drop 事实。
    #[must_use]
    pub const fn ownership(&self) -> &CompilationUnitOwnership {
        self.0.ownership()
    }

    /// 按 source-qualified expression 稳定排序；初始化器和未访问读取没有计划。
    #[must_use]
    pub fn materializations(&self) -> &[UnitConstantMaterializationPlan] {
        self.0
            .materializations()
            .expect("constant ownership validates complete materializations")
    }

    /// 按实际常量读取 identity 查询；Group 不生成第二个 owner。
    #[must_use]
    pub fn materialization_at(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&UnitConstantMaterializationPlan> {
        let plans = self.materializations();
        plans
            .binary_search_by_key(&expression, |plan| plan.descriptor().expression())
            .ok()
            .map(|index| &plans[index])
    }

    /// 返回按 source-qualified expression 排序的完整短路计划。
    #[must_use]
    pub fn short_circuits(&self) -> &[UnitShortCircuitPlan] {
        self.0
            .short_circuits()
            .expect("constant ownership validates complete short-circuit facts")
    }

    /// 仅以实际短路 expression identity 查询，不接受操作数 identity。
    #[must_use]
    pub fn short_circuit_at(&self, expression: UnitExpressionId) -> Option<&UnitShortCircuitPlan> {
        let plans = self.short_circuits();
        plans
            .binary_search_by_key(&expression, UnitShortCircuitPlan::expression)
            .ok()
            .map(|index| &plans[index])
    }

    /// 检查输入是否属于本产物验证时使用的 typed 分析。
    #[must_use]
    pub fn is_compatible_with(&self, typed: &ConstEnabledTypedUnit) -> bool {
        self.0.is_compatible_with(typed)
    }

    /// 解包专用 recovery；不提供基础 validated owned 的转换。
    #[must_use]
    pub fn into_ownership(self) -> CompilationUnitConstantOwnership {
        self.0
    }
}

/// 校验完整 source/name/environment/typed 身份链后分析 unit 常量 ownership。
/// 即使没有常量声明，专用入口来源也随 recovery 保留，不能绕回基础验证出口。
///
/// ```compile_fail,E0308
/// use lang_frontend::{source::SourceMap, name_resolution::{SourceUnitInput, ValidatedCompilationUnitNames},
///     type_checking::{ValidatedCompilationUnitTypes, TypeEnvironment}, ownership_checking::check_compilation_unit_constant_ownership};
/// fn reject(sources: &SourceMap, inputs: &[SourceUnitInput<'_>], names: &ValidatedCompilationUnitNames,
///     environment: &TypeEnvironment, typed: &ValidatedCompilationUnitTypes) {
///     check_compilation_unit_constant_ownership(sources, inputs, names, environment, typed);
/// }
/// ```
pub fn check_compilation_unit_constant_ownership(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ConstEnabledTypedUnit,
) -> Result<CompilationUnitConstantOwnership, OwnershipCheckingError> {
    let mut owned = analysis::analyze(
        sources,
        inputs,
        names.names(),
        environment,
        typed.types(),
        true,
    )?;
    owned.provenance.requires_constant_capability = true;
    Ok(CompilationUnitConstantOwnership(owned))
}

/// 常量单元的 [`super::check_compilation_unit_conditional_ownership`]；规则相同，仍走常量专用验证。
pub fn check_compilation_unit_constant_conditional_ownership(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ConstEnabledTypedUnit,
    refused: &CompilationUnitConstantOwnership,
) -> Result<Option<ConstEnabledOwnedUnit>, OwnershipCheckingError> {
    if !refused.is_compatible_with(typed) || !refused.ownership().awaits_only_resource_lifetimes() {
        return Ok(None);
    }
    let mut owned = analysis::analyze_conditional(
        sources,
        inputs,
        names.names(),
        environment,
        typed.types(),
        true,
    )?;
    owned.provenance.requires_constant_capability = true;
    Ok(CompilationUnitConstantOwnership(owned).validate().ok())
}

/// 左操作数正常完成后 RHS 的执行条件；该决定不允许跳过左侧求值。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitShortCircuitRhs {
    /// 左侧正常完成后必定求值 RHS。
    Always,
    /// 左侧正常完成后跳过 RHS。
    Never,
    /// 按左侧运行时 Boolean 值选择 RHS 或 skip 后继。
    Conditional,
}

/// 同一次 ownership 分析发布的 source-qualified 短路计划；字段不可外部构造。
///
/// ```compile_fail,E0451
/// use lang_frontend::{ownership_checking::{UnitShortCircuitPlan, UnitShortCircuitRhs}, type_checking::UnitExpressionId};
/// fn forge(id: UnitExpressionId) -> UnitShortCircuitPlan {
///     UnitShortCircuitPlan { expression: id, left: id, right: id, rhs: UnitShortCircuitRhs::Never, rhs_branch: 0 }
/// }
/// ```
///
/// ```compile_fail,E0616
/// use lang_frontend::ownership_checking::{UnitShortCircuitPlan, UnitShortCircuitRhs};
/// fn change(plan: &mut UnitShortCircuitPlan) { plan.rhs = UnitShortCircuitRhs::Never; }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitShortCircuitPlan {
    pub(super) expression: UnitExpressionId,
    pub(super) left: UnitExpressionId,
    pub(super) right: UnitExpressionId,
    pub(super) rhs: UnitShortCircuitRhs,
    /// Same branch numbering as If: 0=true, 1=false.
    pub(super) rhs_branch: usize,
}

impl UnitShortCircuitPlan {
    /// 短路运算 expression 的 source-qualified identity。
    #[must_use]
    pub const fn expression(&self) -> UnitExpressionId {
        self.expression
    }
    /// 始终首先求值的左操作数。
    #[must_use]
    pub const fn left(&self) -> UnitExpressionId {
        self.left
    }
    /// 受 rhs 执行条件控制的右操作数。
    #[must_use]
    pub const fn right(&self) -> UnitExpressionId {
        self.right
    }
    /// 左侧正常完成后 RHS 的执行条件。
    #[must_use]
    pub const fn rhs(&self) -> UnitShortCircuitRhs {
        self.rhs
    }
    /// RHS 的 BranchExit 编号：0=true（AND），1=false（OR）；skip 使用另一编号。
    #[must_use]
    pub const fn rhs_branch(&self) -> usize {
        self.rhs_branch
    }
}

#[cfg(test)]
mod tests {
    use super::super::constants_tests::analyze;
    use super::{CompilationUnitConstantOwnership, UnitShortCircuitRhs};

    #[test]
    fn short_circuit_plans_follow_typed_boolean_uses_and_exclude_initializers_and_tails() {
        for (value, operator, rhs) in [
            ("false", "&&", UnitShortCircuitRhs::Never),
            ("true", "||", UnitShortCircuitRhs::Never),
            ("true", "&&", UnitShortCircuitRhs::Always),
            ("false", "||", UnitShortCircuitRhs::Always),
        ] {
            let owned = analyze(&format!(
                "package a\nconst val FLAG = {value} && true\nconst val TEXT = \"hi\"\nfun view(text: String): Boolean = true\nfun read(): Boolean = (FLAG) {operator} view(TEXT)\nfun dead(): Unit {{ return\nval unused = false && view(TEXT) }}"
            ));
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let plans = owned.short_circuits.as_ref().unwrap();
            assert_eq!(plans.len(), 1);
            assert_eq!(plans[0].rhs, rhs);
            assert_eq!(plans[0].rhs_branch, usize::from(operator == "||"));
            assert_eq!(
                plans[0].left.source_unit(),
                plans[0].expression.source_unit()
            );
            assert_eq!(
                plans[0].right.source_unit(),
                plans[0].expression.source_unit()
            );
            assert_eq!(
                owned.constant_materializations.as_ref().unwrap().len(),
                if rhs == UnitShortCircuitRhs::Never {
                    1
                } else {
                    2
                }
            );
        }
    }

    #[test]
    fn prepared_resource_is_not_a_constant_capability_even_without_raw_marker() {
        let ordinary = super::super::formed_tests::Fixture::standard_source(
            "a/resource.ko",
            r#"
package a
class Guard() { deinit() { println("drop") } }
fun sink(own item: Guard): Unit { println("move") }
fun run(flag: Boolean): Unit {
    val original = Guard()
    val unrelated = Guard()
    if (flag) { sink(original) } else { println("retain") }
    println("join")
    return
}
"#,
            true,
        )
        .shared();
        assert_eq!(ordinary.prepared_partial_resources.len(), 1);
        assert_eq!(ordinary.deferred().len(), 1);

        let mut constant = analyze("package a\nconst val N = 1\nfun read(): Int = N");
        assert!(
            CompilationUnitConstantOwnership(constant.clone())
                .validate()
                .is_ok()
        );
        assert!(constant.deferred().is_empty());
        // Fault-inject only the ordinary receipt. Constant analysis does not
        // produce this receipt, and no deferred marker can account for rejection.
        constant.prepared_partial_resources = ordinary.prepared_partial_resources;
        assert!(
            CompilationUnitConstantOwnership(constant)
                .validate()
                .is_err()
        );
    }

    #[test]
    fn constant_validation_requires_complete_short_circuit_facts() {
        let mut recovery = CompilationUnitConstantOwnership(analyze(
            "package a\nconst val FLAG = false\nfun read(): Boolean = FLAG && true",
        ));
        assert!(recovery.clone().validate().is_ok());
        recovery.0.short_circuits = None;
        assert!(recovery.0.constant_materializations.is_some());
        assert!(
            recovery.validate().is_err(),
            "materializations alone cannot validate control flow"
        );
    }
}

#[cfg(test)]
mod primitive_tests {
    use super::CompilationUnitConstantOwnership;
    use crate::ownership_checking::OwnershipPrimitiveValueTransfer;

    #[test]
    fn field_replace_constant_validation_checks_commit_structure() {
        let owned = super::super::constants_tests::analyze(
            "package a\nconst val N = 2\nclass Holder(var state: Int)\nfun run(): Unit {\nval holder = Holder(1)\nreplace(&holder.state, N)\n}",
        );
        assert_eq!(owned.field_replacements().len(), 1);
        assert!(owned.ownership_primitives().is_empty());
        assert_eq!(
            owned.field_replacements()[0].new_value_transfer(),
            OwnershipPrimitiveValueTransfer::Temporary
        );
        let valid = CompilationUnitConstantOwnership(owned);
        assert!(valid.clone().validate().is_ok());
        let mut invalid = valid;
        invalid.0.field_replacement_types.clear();
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn root_primitive_constant_validation_checks_commit_structure() {
        let owned = super::super::constants_tests::analyze(
            "package a\nconst val N = 2\nfun run(): Unit {\nvar a = 1\nreplace(&a, N)\n}",
        );
        assert_eq!(owned.ownership_primitives().len(), 1);
        assert_eq!(
            owned.ownership_primitives()[0].new_value_transfer(),
            Some(OwnershipPrimitiveValueTransfer::Temporary)
        );
        let valid = CompilationUnitConstantOwnership(owned);
        assert!(valid.clone().validate().is_ok());
        let mut invalid = valid;
        invalid.0.ownership_primitives[0].places.clear();
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn root_primitive_constant_short_circuit_registers_only_reachable_commit() {
        let owned = super::super::constants_tests::analyze(
            "package a\nfun run(): Unit {\nvar a = false\nvar b = true\nreplace(&a, true || replace(&b, error(\"stop\")))\n}",
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert_eq!(owned.ownership_primitives().len(), 1);
        assert_eq!(owned.loans().len(), 1);
        assert!(CompilationUnitConstantOwnership(owned).validate().is_ok());
    }
}

#[cfg(test)]
mod iteration_tests {
    use super::CompilationUnitConstantOwnership;

    #[test]
    fn constant_capability_rejects_missing_iteration_facts() {
        let valid = super::super::constants_tests::analyze(
            "package a\nconst val N = 1\nfun run() { for (_ in listOf(N)) {} }",
        );
        assert!(
            CompilationUnitConstantOwnership(valid.clone())
                .validate()
                .is_ok()
        );
        let mut incomplete = valid;
        incomplete.iterations.clear();
        assert!(
            CompilationUnitConstantOwnership(incomplete)
                .validate()
                .is_err()
        );
    }
}
