# V2 标准库与编译器的职责边界

> **性质**：非规范候选设计 · **状态**：未启用 · **读取时机**：评估集合与文本的编译器特判或标准库迁移时 · **唯一真源**：本页维护 E01 的代码清单和 E02 的最小原语候选与隔离对照，现行语义见 [Guide 12](../guide/12-collections-destructuring.md) 与 [Guide 13](../guide/13-program-runtime-standard-library.md)

建议先用现有安全操作表达算法，再单独验证存储与析构能否下移。首个实验只替换非可空 `Copyable` 元素的 `getOrNull` 实现。
E01 清单和普通函数探针基于 `main@c073a0695`，E02 隔离对照基于 `902eb16ee`。两者均不改变 Phase 边界或授权生产切换。

## E01 现有特判与已在标准库中的部分

### 共同入口

- [`standard_environments`](../../crates/lang-frontend/src/type_checking/mod.rs) 注册 `BuiltinType::String`、顺序容器、映射、`View`、`Box` 和 `Rc` 的类型身份。
  [`IntrinsicCallable`](../../crates/lang-frontend/src/type_checking/container.rs) 区分五种 `*Of` 构造、`replace`、`swap`、`rangeView` 与标准源专属操作。
- [标准源装配](../../crates/lang-cli/src/standard_sources.rs)按实际加载的源码授权。[`bind_trusted_extension`](../../crates/lang-frontend/src/type_checking/compilation_unit/signatures/trusted_extension.rs)核对来源、声明、接收者模式和结果来源。
  受信扩展的 `borrow T from this` 只放行顺序容器和 `View`，`inout` 只放行 `Array`、`MutableList` 的自有结果方法。用户复用包名或函数名不能取得权限。
- [`intrinsic_operands`](../../crates/lang-frontend/src/ownership_checking/kernel_projection/intrinsic.rs)也消费操作数模式。每次迁移要对照 Phase 2 的类型事实、Phase 3 的所有权判断与影子投影、Phase 4 的 SSA 验证和清理路径。

### 顺序容器与视图

| 对象 | 编译器仍负责 | 可下移的部分与约束 |
|---|---|---|
| `Array<T>` | [构造、大小、元素位置和可空读取描述符](../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/container.rs)记录定长存储、`arrayOf` 或按长初始化，支持独占写 | 初始化循环可下移。需清理时只能处理已初始化的前缀。V1 在 abort 路径不承诺部分构造清理 |
| `List<T>` | 同一组描述符支持 `listOf` 和按长初始化，元素只读。[`check_element_expression`](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/container.rs)约束复制与借读 | `getOrNull` 的边界分支可试迁。直接读取不能把 `MoveOnly` 元素移出 |
| `MutableList<T>` | 空构造、`mutableListOf` 与 [`add/insertAt/removeAt/removeFirst/removeLast/clear`](../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/container_operations.rs)，[`ensure_container_capacity`](../../crates/lang-codegen/src/llvm/container.rs) 等执行增长与搬移 | 容量策略、首尾操作和清空循环可下移。尾部未初始化，扩容前须排除活跃借用，移出元素不再析构 |
| `Array` 与 `MutableList` | [`swap(i,j)` 定型](../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/container_swap.rs)与 [`verify_container_swap`](../../crates/lang-codegen/src/ssa/verify_ownership/element_swap.rs)单独校验 | 暂留交换原语。两下标先检查边界，同槽不动，异槽交换不复制、不析构 |
| `View<T>` | `rangeView`、来源传播、相对索引与[借用迭代](../adr/accepted/0023-borrowed-sequential-iteration-provider.md) | [`ranges.ko`](../../crates/lang-std/koven/algorithms/ranges.ko) 已按 `List` 或 `View` 实现 `take/drop/dropLast`，范围始终绑定唯一来源 |

[`iteration.ko`](../../crates/lang-std/koven/algorithms/iteration.ko) 与 [`transforms.ko`](../../crates/lang-std/koven/algorithms/transforms.ko) 已承载 `forEach/any/all`、`map/fold`、`contains/indexOf` 等算法。
[`check_sequential_membership`](../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/sequential_membership.rs) 仍为 `in` 绑定 `containsElement`，须保留先左后右、各求值一次及提前退出，不能直接改写为接收者优先的普通调用。

- 主干已含 #924（`a590993bb`）。`first/last` 从四类接收者借出元素，`reverse` 在可变顺序容器上复用 `size` 和 `swap`。验收入口见 [`collection_first_last.rs`](../../crates/lang-cli/tests/native_cli/collection_first_last.rs) 和 [`collection_reverse.rs`](../../crates/lang-cli/tests/native_cli/collection_reverse.rs)。
- `feat/s3-inplace-sort@9323bcd30` 基于该合并点，尚未进入此快照。`sort/sortWith` 以索引和交换实现堆排序，还改动 `ssa/refine/inout_field.rs` 与 `ssa/refine/subset/container/borrowed_element.rs` 对独占字段和借读的支持。仅核对分支差异，未复跑其原生测试。

### 映射

- [`UnitMapDescriptors`](../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/map.rs) 和[构造检查](../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/map_construction.rs)约束 `K : Hashable`、[标准 `Pair`](../../crates/lang-std/koven/core/pair.ko) 身份及参数定型。`mapOf/mutableMapOf` 先按序求值全部条目，再按序插入。
- `Map` 与 `MutableMap` 的 [`size/get/[]/contains`](../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/map.rs)、`in` 和有序迭代仍有专门规则。按值查询要求 `Copyable`，取槽借用用 `requireValue`，`withValue` 可区分缺失与命中 `null`，回调借用不能逃逸。
  [`iteration.ko`](../../crates/lang-std/koven/algorithms/iteration.ko) 已实现 `containsKey/isEmpty/isNotEmpty/forEach`。
- [`MutableMap` 写入与交接检查](../../crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/map.rs)约束 `put/[]=/remove` 的独占权限，`consume` 仅接受无冲突的本地自有根，转为只读时不复制、不重装。
- [`find_slot`](../../crates/lang-codegen/src/llvm/map/lookup.rs)、[`rehash_into`](../../crates/lang-codegen/src/llvm/map.rs) 与 [`put/remove`](../../crates/lang-codegen/src/llvm/map/mutation.rs) 的探测、扩容和顺序维护可下移。
  覆盖保留首次插入位置，旧键和旧值各析构一次。删除交付值并析构对应键，重排不得使任何活跃槽借用失效。

### 文本

- `String` 的[字面量、拼接、比较和复制](../../crates/lang-codegen/src/llvm/string.rs)、[显式 `clone` 检查](../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/string.rs)与[分配和按长度输出](../../crates/lang-codegen/src/llvm/runtime/string.rs)仍依赖 [owner ABI](../adr/accepted/0018-string-owner-runtime-abi.md) 和 [clone ABI](../adr/accepted/0027-explicit-string-clone-abi.md)。
  不可变 `MoveOnly` 值要保持有效 UTF-8、字节数不超过 `Int.MAX_VALUE`，允许嵌入 NUL。静态字面量的只读字节不能按堆分配释放。
- [`StandardPrimitiveKind`](../../crates/lang-frontend/src/type_checking/text_primitive.rs)中的文本子集为 `ByteLength/ByteAt/Utf8ErrorOffset/CopyBytes/CopySlice`，`is_authorized_source` 限制调用来源。
  [`text.ko`](../../crates/lang-std/koven/text/text.ko) 已实现 `decodeUtf8/toBytes/sliceBytes/checkedPlus`、搜索、裁剪、拆分、数字解析与 `buildString`。可继续下移校验算法，但从字节构造值前必须证明 UTF-8 合法，切片两端都落在标量边界。

## E02 最小原语候选

短期复用既有原语。长期按[分层设计](evolution-09-architecture.md)与[路线 U](evolution-04-route-capability-unsafe-suspend.md)拆开特权操作和普通库策略。
先约定[来历、别名与失败清理](unsafe-aliasing-contract-outline.md)，再评估下列仅供受信源码使用的能力。每一项都应通过[内核收缩判据](evolution-01-kernel-and-decisions.md)。

| 必须保留的能力 | 最小接口候选及验证义务 |
|---|---|
| 布局与分配 | `sizeOf/alignOf` 与配对的 `alloc/dealloc`。检查步长、数量乘积溢出、对齐及零大小，分配只产生未初始化存储。扩容倍率和重哈希阈值交给库 |
| 位置与借用 | `addressOf`、同一分配内有界 `offset`、受检的只读或独占槽访问。保留原始来历、所有者存活屏障及 `from`，不得把裸地址当作可逃逸的安全借用 |
| 移动与析构 | `read` 将已初始化槽移出，`write` 消费值并写入空槽，`dropInPlace` 只销毁活槽。每一步更新所有权事实。重叠搬移按安全方向进行，提前退出依清理义务处理剩余值 |
| 类型与语言入口 | 保留类型能力判定、哈希与相等的一致性、字面量物化和合法文本构造边界。库通过受检的类型操作取得哈希与相等结果，禁止按任意对象的内存字节比较 |
| 控制流与验证 | 复用既有边界失败、Abort、清理与 SSA 验证。调用事实须绑定获授权的源、声明、实参模式与返回来源，无法验证时拒绝，不能由包名推断特权 |

这些容器的单线程算法不要求新增原子操作或开放用户 `unsafe/extern`。`Rc` 控制块与计数、跨线程共享另行论证。
完整存储替换先核对[演进总纲](evolution-13-implementation-roadmap.md)列出的 U1 特权原语、L4 独占来源、J38 条件实现和标准库三分边界。按 [U2](evolution-04-route-capability-unsafe-suspend.md) 的 `Box → Array → List/MutableList → String → Rc → Map/MutableMap` 分片，泛型析构与部分初始化清理是前置条件。

## 首个实验与停止条件

[`check_container_get_or_null_call`](../../crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/container/get_or_null.rs) 保留预声明成员、`index` 标签、复制能力诊断和可空结果折叠。
只尝试把 [`container_get_or_null`](../../crates/lang-codegen/src/ssa/refine/build/container/get_or_null.rs) 的负索引、上界与读取分支交给受信私有函数，接收者和索引按原次序求值一次，不增加用户 import。
先在 `Array/List/MutableList` 各用 `fun <T : Copyable> read(xs: List<T>, i: Int): T?` 的对应接收者版本，`i < 0 || i >= xs.size` 时返回 `null`，否则返回 `xs[i]`。

以下是 `c073a0695` 的 macOS arm64 开发版 `kovenc check` 与 `kovenc run` 独立单文件对照。探针使用普通函数，尚未切换真实标准源。

| 输入与观察点 | 内建 | 普通函数 |
|---|---|---|
| 三类 `Int` 容器装入 `7,11`，依次读 `-1,0,1,2` 和空表的 `0`，用 `?: 0` 输出 | 三份均成功，逐行 `0,7,11,0,0` | 三份均成功，输出一致 |
| `List<String>` 读第一个元素 | `check` 拒绝，L0136 | `check` 拒绝，L0115，诊断位置和类别不同 |
| `List<Int?>` 装入 `null,11`，把结果赋给 `Int?` | 索引 `0,1,2` 输出 `0,11,0` | `check` 报 L0084，实际 `Int??`。另改成 `T?` 元素的专用签名，三类容器均 `check` 成功但 `run` 退出 2，`UnsupportedNode` |

另测 `MutableList<String>` 的 `removeFirst()` 与直接 `removeAt(0)` 均能取首项并读取余项。通过 `inout` 形参返回 `xs.removeAt(0)` 时，具体类型和泛型函数均通过检查，原生构建均报 `UnsupportedNode`。
[`named_container_owner`](../../crates/lang-codegen/src/ssa/refine/subset/container.rs) 对此路径排除 `Inout`。暂缓首尾移除迁移，后续还须保留空表专用 Abort 信息。

### E02 隔离对照（SPEC-1046）

[复跑脚本](../../scripts/loan_kernel/stdlib_get_or_null.py)在临时工作区串行构建同源开发版 `kovenc`。需有本地主机 LLVM、链接器和已缓存的 Cargo 依赖。

```sh
python3 -m unittest scripts.tests.test_stdlib_get_or_null
CARGO_BUILD_JOBS=2 python3 -m scripts.loan_kernel.stdlib_get_or_null
```

脚本默认自行构建基线，也可用 `--compiler` 指定已核对的同源开发版。本轮在 macOS arm64 上用 `replay` 复用独立增量目录，基线为 SPEC-1083 开发版，SHA-256 为 `6b8fb1eaeb737d9d712e5adb028fd683a1497d91175052c9ac5958750c1c2f9d`，候选为 `f5a64f95f489f3083fcfd0744ae79029039ad9e8fecf43d40074bab4d44c3f12`。
在 CLI 实际装配的 `transforms.ko` 副本内，为三种容器各追加一个私有泛型扩展 `e02Read(own index: Int): T?`。
[调用绑定](../../scripts/loan_kernel/stdlib_get_or_null/bind.rs)放在原成员的参数映射、类型和复制能力检查之后。只对已确定的非可空元素选取唯一受信私有声明，核对实际源码身份、接收者、实参和结果，再复用泛型实例化与普通调用登记。调用方继续写 `xs.getOrNull(index = i)`，不增加 import。可空元素、未闭合泛型以及静态确认不会抵达分派的调用保留原内建分支。

**直接调用与提前退出走不同路径。** 仅切换私有调用时，[最小反例](../../scripts/loan_kernel/stdlib_get_or_null/elvis.ko.in) 的 `xs.getOrNull(index) ?: 0` 通过检查，原生构建退出 2，报 `UnsupportedNode`。无需字符串模板就能复现。
[Refine 的 Copyable 合流](../../crates/lang-codegen/src/ssa/refine/elvis.rs)找不到原内建描述符，普通调用的 `copyable_call_temporary` 又要求无接收者且无类型实参。[隔离适配](../../scripts/loan_kernel/stdlib_get_or_null/elvis.rs)只对该受信目标的已确认调用复用原有合流和普通调用降低。在同一候选编译器中关闭适配可复现失败，开启后输出 `11 0`。另测 [索引直接返回](../../crates/lang-cli/tests/native_cli/nullable_elvis.rs)的 `receiver().getOrNull(return 42) ?: fallback()`，调用在分派前已退出，初版同样报 `UnsupportedNode`。因此绑定前须先检查 `falls_through`。

**诊断须比较辅助标签。** 在 `val moved = xs` 后调用 `xs.getOrNull(0)`，或在 `val moved = item` 后用 `item.i` 作索引，初版仍报 L0131 且主位置相同，却分别多指向私有函数的 `borrow` 和 `own index`。
内建的[接收者与索引合同](../../crates/lang-frontend/src/ownership_checking/compilation_unit/contracts.rs)均无参数声明位置。隔离副本复用上述受信身份判断，仅对实际绑定到该私有实现的调用将这两处声明位置置空，保留用户同名函数的参数标签。15 份完整 JSON 诊断均与基线相同。除三组接收者和索引对象被移走的错误外，还包括同名普通函数的 L0131、三种容器的 L0136，以及标签 L0120、实参标记 L0122、索引内修改 L0135、访问私有扩展 L0165 和冒用标准包与路径 L0176。

[边界与副作用样例](../../scripts/loan_kernel/stdlib_get_or_null/bounds.ko.in)用两元素容器读取 `Int.MIN_VALUE,-1,0,1,2,Int.MAX_VALUE` 和空容器的 `0`，逐行核对接收者、索引、仅在缺值时执行的回退，以及正常、索引提前返回、索引提前返回并附带 Elvis 三条路径上局部 `Trace` 的析构。另覆盖 `Point` 复制及 `Int?` 原路径。三种容器、Elvis 最小反例、模板内直接使用及读取结束后追加元素共六份程序，两版检查均成功且原生输出逐字节相同。
第七份程序[核验实际分派](../../scripts/loan_kernel/stdlib_get_or_null/dispatch.ko.in)，两版均输出 `7 11 13 17 19`。再让私有实现故意拒绝索引 `0`，输出变为 `0 0 0 17 19`，只有前三个非空具体实例改变，可空和泛型两项保留原结果。
单列的 `List<T?>` 普通函数探针仍然两版均通过检查、原生构建退出 2 并报 `UnsupportedNode`，不计入七份一致的原生程序。脚本在其恢复正确输出时会报告改善。

脚本外另验双文件项目。在 `Read.ko` 声明恒返 `99` 的用户同名私有普通函数 `e02Read` 及 `read(xs: List<Int>, index: Int)`，后者使用 `xs.getOrNull(index = index) ?: 0`。`Main.ko` 调用后者读取 `7,11` 的索引 `1,2`，两版 `check --project` 无诊断，`run --project` 均输出 `11 0`。

切换前仍需独立 Spec 固定性能阈值与语料，补齐其余类型、字段和更复杂的跨文件调用。
用同一源码对照诊断及位置、SSA 验证、原生输出、Abort 和析构次数。任何差异都保留旧路径。只有全量适用实例等价并达标，才能删除专用分支并核查关联的 [Elvis 降级](../../crates/lang-codegen/src/ssa/refine/elvis.rs)。
