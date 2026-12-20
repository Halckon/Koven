# SPEC-1072：顺序集合的可空 Unit 元素写入

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 Unit 载荷的集合写入、追加及插入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463`，复用 `c423cd9c1` |
| 所属 Phase | 3、4、5 |
| 路线图 | [N03、S3](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

接续 SPEC-1062。原始样例将 `List<Unit>` 的下标结果写入 `Array<Unit?>`，或将其
追加或插入到 `MutableList<Unit?>` 时，源码检查通过，原生构建报 `InvalidModel / MissingFact`。
核对同一可空类型的构造、下标替换、追加、指定位置插入与读取。复用现有存在位、Unit 求值及所有权事实，
确保合法的可空 Unit 写入不进入内部错误。不改变可变性权限、ABI 或普通类字段支持边界。

元素赋值是容器最后一次使用时，右侧分支不能提前释放仍待写入的目标。
核对普通元素与可空 Unit 的退出清理和正常写入，复用既有赋值保活事实。
替换与插入使用右侧求值前的下标值，即使右侧重新写入了同一变量。边界仍按右侧执行后的容器大小检查。

## 验收

先在单文件和项目入口复现，再分别验证空值与存在的 Unit、索引和副作用次数、元素更新后再次读取、
边界检查及提前退出。非 Unit 元素、只读目标和已有拒绝按现行规则处理。

## 实现与复验

- [元素求值](../../../crates/lang-codegen/src/ssa/refine/build/container.rs)复用原有构造器对 Unit
  的求值方式。构造、追加、插入与替换在适配目标元素类型前区分正常返回和控制转移。
  只有正常返回时才包装存在位。索引、目标检查与旧元素释放仍沿原顺序。
- 提前返回回归暴露另一个问题。赋值为目标容器的最后一次使用时，原先在右侧正常分支末尾
  就释放了目标，普通 Int 与资源元素也可复现。[活跃性分析](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/liveness.rs)
  在反向检查右侧时保留待写入的根。提前退出时沿原转移点清理，正常边在赋值后释放。
- [前端清理事实](../../../crates/lang-frontend/tests/ownership_unit_flow_liveness.rs)17 项、
  [代码生成与验证](../../../crates/lang-codegen/src/ssa/container_lowering_tests.rs)14 项、
  [原生 CLI](../../../crates/lang-cli/tests/native_cli/element_place_internal_errors.rs)12 项定向测试通过。
  双入口覆盖源下标先于目标越界检查、副作用一次、提前退出跳过写入、非 Unit 资源顺序与只读拒绝。
  另以五个组合程序核查带分支的追加、插入和替换，单文件与项目共 20 次检查与运行符合预期。
- 复用三份原始程序核对下标替换、追加与插入。另以八组程序对照两入口，
  七组按预期运行，向 inout 数组形参按下标写入仍为原有 UnsupportedNode。
  普通类字段写入仍不在本片范围内。本地未执行全量测试。
- 独立复审发现对本地下标变量的读取延迟到了右侧调用之后，替换与插入都可能写错位置。
  新增双入口回归在修复前同时复现数组、列表和插入三处错误。两条路径复用已有的
  `snapshot_binding_if_name`，在计算元素之前保留下标值，向容器提交时仍检查当时的大小。
  复审重跑八组程序的两个入口均符合预期，包含分组下标、右侧扩容、非 Unit 元素与 inout 数组对照。
