# SPEC-1059：临时父对象字段的安全读取

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：检查临时所有者上的字段投影和安全成员读取时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `main@c073a06954da56174d26c2ce40f44c3f9e2bc463`，复用 `fa75f9949` |
| 所属 Phase | 3、4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 09](../../guide/09-nullability-errors.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md) |

## 范围

接续 SPEC-1052，读取构造或函数返回的普通类临时对象上的类字段，再通过 `?.` 读取 Copyable 成员。
只借用字段，父对象求值一次。依据实际的临时值和退出事实，在读取完成后结束借用并且只析构一次。

## 验收

分别检查直接返回可空值和接 Elvis 的写法。对照空字段和非空字段、原始程序与先绑定父对象的程序，
单文件与项目均核对输出及析构顺序。未取得所有者或清理事实时维持原有边界，不借此允许移动字段。

### 清理事实

- [前端字段投影](../../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner/field_read.rs)把整条投影链的非空父对象登记为接收者读取后的清理目标。字段为空也要析构父对象。
- [细化层](../../../crates/lang-codegen/src/ssa/refine/subset/safe_member.rs)核对唯一清理点、临时值身份、
  同源位置、普通类类型及投影链。构造结果或自有的普通调用结果满足条件时，
  先结束字段借用再释放父对象。透明分组与根共用同一槽，在根清理后移除相应别名。
- 当前只放行已有 Copyable 成员的安全读取。移动临时对象的字段、以安全成员读取 String
  的对照分别保留 L0132、L0175。

### 验收记录

- 直接构造、工厂调用、可空返回、Elvis 与分组五组先通过检查，原生单文件退出 2、项目退出 1。
  先绑定父对象的对照先前可运行。六组同源复验，两入口所有输出均与相应预期逐字节一致。
- [原生回归](../../../crates/lang-cli/tests/native_cli/safe_member.rs)覆盖空字段、空载荷、多层投影、
  循环与带副作用的回退，核对父子析构顺序以及回退次数。另有分组父对象后继续执行自有
  Elvis 的组合，先复现 `InvalidModel`，修复后保留两次读取的预期值。
- 定向测试通过 45 项，含前端 `ownership_temporary_field_consumption` 12 项，
  代码生成 `borrow_storage_contract_tests` 12 项和原生 CLI `safe_member` 21 项。
  独立复核追加深层分组、嵌套构造、值类中间层和提前返回，两入口运行通过。
  回退只在空值时发生，父子对象均只析构一次。未运行本地全量测试。
