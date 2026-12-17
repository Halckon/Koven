# SPEC-0934：普通 class 的字段返回清理与 String 插值借用

> **性质**：实现合同与验收账本 · **状态**：done · **读取时机**：维护普通 Unit 字段读取与 Refine 路由时 · **唯一真源**：本实现切片

| 字段 | 值 |
|---|---|
| 状态 | done |
| 所属 Phase | 4（Unit → typed SSA Refine） |
| 语言规范 | [Guide 所有权](../../guide/10-ownership-borrowing-drop.md)、[Guide 表达式](../../guide/04-expressions-operators.md) |
| 前置 Spec | [SPEC-0341](../../specs/active/0341-shared-lowering-core.md)、[SPEC-0368](../../specs/active/0368-text-byte-foundation.md) |
| 语言语义变更 | 否 |

## 范围

- 已通过普通 subset、且处于两条路都可达的普通 `if` 分支内的标量 class 字段提前返回，只有同源、已形成并为当前 callable 所知的普通非资源类局部 owner，且核对该字段读取结束或本次 return 的唯一真实 Named drop 时，才可作为 Refine 路由触发。复用现有返回和清理 lowering，不制造析构，也不据初始化历史断言跨路径存活。直线返回仍沿用原路由，`if` 之后的返回不会单独触发迁移。
- 普通 class 的直接 String 字段插值按统一字段投影借用和现有文本拼接流程处理。接收者仅限已形成的同源自有局部、共享 Borrow 形参、Borrow `this`；核对字段符号、类型及读取和形成事实。片段按来源顺序求值，仅在追加到 builder 后结束临时的字段借用，不结束从调用方收到的父借用。

本次不新增资源类的 lowering，也不扩展到临时/可空/链式接收者、Inout 接收者或一般插值扩张。不改 Guide、Socket、IO2 或 ABI。

## 验收

- `cargo test -p lang-codegen --lib ordinary_class_early_return`：单文件、跨文件和内存输入均查询真实函数 Refine 路由与 SSA verifier；两条返回边先读后清理，并核对真实原生分配/回收身份和输出。
- `cargo test -p lang-codegen --lib lexical_resource_scalar_early_return`：仅为既有资源路径补回归。对带 `deinit` 的 class 及内含资源的 value class，沿实际 SSA 后继参数追踪同一 owner 和标量读取结果，核对两条返回边都先结束字段借用、再清理该 owner 一次。
- `cargo test -p lang-codegen --lib interpolation_class_string`：插值只关闭临时字段贷款，继续保持传入父借用。
- `cargo test -p lang-cli --test project_cli interpolation_class_string`：默认单文件和真实项目入口，核对自有局部、Borrow 形参、显式/隐式 Borrow `this` 的输出和片段副作用顺序。

当前 `7ad3f5b` 独立候选（不含 #816、#823 或 #824）的 3 项 SSA 与 1 项插值 CLI 用例在 Linux 通过。另以同一原生二进制验证带析构的 class 与资源 value class 早退／普通边，单文件和项目共 4 项，输出验证每次恰释放一次。资源部分是既有清理的测试，不增加生产 lowering。合入前的双平台 CI 和评审仍需完成。
