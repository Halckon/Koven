# SPEC-1333：MoveOnly 元素用于只读运算

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或核对本项规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-GUIDE-1333` |
| 所属 Phase | Phase 3–5 |
| 语言规范 | 现行 [Guide v0.100](../../guide/README.md)，[Guide 12](../../guide/12-collections-destructuring.md) |
| 批准依据 | 2026-12-24 用户对三项裁定建议答复「3个问题都按建议来」 |
| 前置 Spec | [SPEC-1330](../../archive/specs/1330-e5-second-layered-review.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | `lang-frontend`（类型、所有权）、`lang-codegen` |
| 语言语义变更 | 是，随 Guide v0.100 启用 |

## 1. Goal

`xs[i] == s`、`xs[i] + s` 与 `"${xs[i]}"` 在元素为 MoveOnly 时可编译运行，且不移动、不复制元素。

## 2. 背景

此前这些写法报 L0136，用户只能先 `clone()` 或改用辅助函数。

## 3. 范围与需求

- 覆盖 `Array`、`List`、`MutableList`、`View` 的元素，以及六个比较运算、`String` 拼接 `+` 与插值；运算须对该类型本就合法。
- 元素按共享借用读取，借用保持到整个运算或整个字符串完成；期间移动或变异容器报 L0135。
- receiver 与 index 各求值一次，越界按既有合同 abort；右侧提前退出时临时值恰好释放一次。
- 未迁移的原生形状必须给出明确的不支持诊断，不得报内部错误，并在本 Spec 登记。

## 4. 非目标

- `when` 主体、`in`、Elvis、`!!`、解构和 owned 初始化中的元素读取继续拒绝。

### 未支持形状

以下形状给出诊断，不报内部错误：

| 形状 | 诊断 |
|---|---|
| 临时值字段或 `Rc` 内容中的容器元素，如 `mk().xs[1]`、`rc.value[0]` | L0164 |
| `s += xs[0]`（须写成 `s = s + xs[0]`） | L0165 |
| 用户代码中 Copyable 元素的 `View` 下标，如 `"${v[0]}"` 对 `View<Int>` | L0165，原有边界，未随本片放开 |
| 借用枚举载荷中的容器元素、`List<List<Int>>` 的元素相等 | UnsupportedNode |
| 泛型 `View<T>` 实例化为 Copyable 元素后的下标 | UnsupportedNode |
| 元素与借用形参的 value class 或 enum 比较 | UnsupportedNode |
| 函数体内有 `borrow val` 视图时的其他二元运算 | UnsupportedNode |

既有缺陷，本片未改：`V("a") == (if (b) { return … } else { V("a") })` 仍报 InvalidModel。

## 5. 验收标准

- [x] 正例：四种容器、左右两侧、`String` 与 `String?` 元素、嵌套下标、分组括号，双入口原生运行
- [x] 反例：运算期间变异容器报 L0135；`val s = xs[i]` 仍报 L0136
- [x] 析构恰好一次：资源元素、提前退出、越界 abort；macOS `leaks` 为 0
- [x] 求值顺序与次数有可观察断言

## 6. 实施计划

1. [x] 先写失败测试 → 验证：旧实现报 L0136
2. [x] 前端按操作数位置形成借用 → 验证：所有权定向测试
3. [x] 原生按借用读取 → 验证：双入口与析构测试

## 7. 验证记录

| 验收项 / 命令 | 结果 | 未运行原因 |
|---|---|---|
| 修前证据 | 基线二进制对正例报 L0136 / L0165 | — |
| 前端：`ownership_containers` 及合流后 `type_map`、`type_callable`、`ownership_checking`、`multifile_type_checking`、`ownership_nullable_when` | 545 通过，0 失败 | 其余目标由 PR 的 CI 覆盖 |
| 原生：`native_cli` 元素读取、插值、比较等过滤集 | 204 通过，0 失败 | 同上 |
| 中后端：受影响模块过滤集 | 87 通过，0 失败 | 同上 |
| macOS `leaks` | 0 | Linux 未在本地运行 |
| 三个受影响 crate 的 clippy、fmt、尺寸护栏 | 通过 | — |
| 独立复核 | 主代理逐行复核前端与中后端改动，无新增缺陷 | — |
