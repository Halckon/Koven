# ADR-0047：在 project manifest 中单独声明测试源根

> **性质**：架构决策记录 · **状态**：accepted · **读取时机**：评审项目测试源的归属、装载与隔离时 · **唯一真源**：本 ADR 的项目装载边界

## 状态

accepted

## 背景

[M1-S4](../../development/ecosystem/M1.md) 要求用户从项目中发现、筛选并运行测试。
[ADR-0022](../accepted/0022-minimal-project-manifest-source-discovery.md) 把源码发现限定在显式声明的根内，version 1 拒绝未知字段。
测试需要调用被测项目的 `internal` 声明，生产构建和源码清单则应继续仅包含生产源。

## 决定

- 在已有 `[project]` 表中接受可选字符串数组 `test-roots`。缺省或空数组都表示没有测试根。每个元素相对该项目的 manifest 目录解析，复用 `source-roots` 的相对路径、组件、符号链接、越界和重复物理文件检查。两组根的逻辑身份须互不重复、互不嵌套。测试模式还联合检查物理根重叠及跨根 hard link 重复收录。未知字段继续报错。
- `build`、`run`、`check` 和普通 `source-set` 验证 manifest 字段及逻辑根关系，只枚举生产根。声明的测试根约束构建输出：拒绝在其中发布新的 `.ko`，以免下次测试把产物读成源码。已存在的构建输出继续受现有禁止覆盖合同保护。
- 测试模式只为本次调用组装“生产源、测试源、测试模式标准源”三类输入。在装载时保留真实源身份和所属根，用于定位、发现与诊断。测试源按同项目规则访问 `internal`；文件级 `private` 沿用原规则。测试通过仅证明这个联合单元可以测试，生产源独立编译由原 `check/build` 验证。
- 首片只接单项目 manifest。遇到 `[workspace]` 或 `[dependencies]` 的测试请求按 operational error 拒绝。后续接入模块图时，测试源只能属于被测成员，依赖项目只贡献生产源；跨项目 `internal` 边界和现有成员身份必须保留。

## 替代方案与兼容性

按文件后缀从生产根排除测试会改变既有项目的文件发现结果，也会使同一文件仅因改名而退出生产编译。把所有测试放在生产根会让生产构建依赖测试断言库。显式根把选择写在 manifest 中，同一树中的普通源码命名继续有效。

schema 及整数 version 保持既有值。缺省字段时旧项目继续使用原源码集；只实现 ADR-0022 的旧 CLI 遇到新字段会报告未知字段。首片 LSP 的 manifest 入口继续按生产根工作。IDE 测试执行和跨文件测试分析留给 [M3-S5](../../development/ecosystem/M3.md)。

## 接受依据

2026-12-12 用户明确启用 M1-S4 合同。见[启用账本](../../archive/migrations/v0.80-enablement.md)和 [SPEC-0930](../../archive/specs/0930-kovenc-test.md)。

2026-12-15 用户启用上文预留的模块图接入。[Guide v0.84](../../guide/13-program-runtime-standard-library.md#用户项目测试) 与 [SPEC-0979](../../archive/specs/0979-member-tests.md) 落实指定成员测试，保留 JSON v1 与原测试名。
