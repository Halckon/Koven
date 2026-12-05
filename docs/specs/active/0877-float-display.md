# SPEC-0877：Float 与 Double 的 Display 文本

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：实现或核对浮点 `toString()` 与插值时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md#p3-语言增量)、[V1](../../roadmap/by-stage.md#p5-验收与发布) |
| 语言规范 | [Guide 03 Float 与 Double 的 Display 文本](../../guide/03-types-generics.md#float-与-double-的-display-文本) |
| 启用账本 | [v0.54](../../archive/migrations/v0.54-enablement.md) |

前端已接受 `Float`/`Double` 的 `toString()`、字符串插值与 `Display` 上界，原生降级仍以
`UnsupportedNode` 拒绝。本片沿既有 `StringFromScalar` 操作接通两种位宽，
不新增 SSA 操作或公开 API。

## 实现边界

- 降级：`unit_lower` 与细化路径对 `Float`/`Double` 操作数放行 `StringFromScalar`。
- 运行时：模块内私有 helper `koven.float.format` 把值写入调用方的栈上缓冲区，再按既有
  String owner 构造复制。最短数字由宿主 libc 的 `snprintf("%.*e")` 逐位求得，
  并用 `strtod`/`strtof` 回读判定是否往返；正确舍入的候选不能往返时，再检查另一侧
  相邻的同长度十进制数，以覆盖二的幂附近不对称的舍入区间。最短长度为 1 时改取
  长度 2 中最接近者。之后按 Guide 规则排成定点或科学形式。
- 不新增 crate 依赖或外部源码。helper 只调用两宿主 libc 都已有的符号，沿现有原生目标文件和链接路径交付；
  原生程序不调用 `setlocale`，libc 的数字格式保持 C locale。

## 验收

- 以 OpenJDK 25.0.5 的 `Double.toString`/`Float.toString` 生成的对照表为 oracle，
  覆盖零、负零、非有限值、定点与科学形式的分界、最短往返、最小次正规数、
  最大有限值和二的幂边界。
- 单文件与项目入口在两种位宽下的插值、显式 `toString()` 与 `Display` 泛型调用。
- `query_pipeline` 原第 54 行的 Double 插值重新观察。

### 本地回执

- macOS arm64：`native_cli::float_display` 的单文件与项目入口逐字节符合 JDK 对照，覆盖
  27 个值、三条 Display 路径。另在仓库外运行 JDK 生成的 8375 值扫描：全部 2098 个 Double 和
  277 个 Float 的二的幂、3000 个随机位模式 Double、1000 个十进制量级随机 Double、
  2000 个随机位模式 Float，插值输出与 `Double.toString`/`Float.toString` 全部一致。
- `query_pipeline` 前 54 行单独运行输出 `delegated sum: 4.0`。完整程序仍以 `UnsupportedNode`
  停在后续能力：`weighted[0].boosted()` 这种对索引元素调用方法再插值的形态报 `InvalidModel`，
  Int 版本同样失败，与浮点无关；mutable capture 仍单独验收。登记保持 `known_unimplemented`。
- Linux x86_64 glibc 未在本地运行，由 PR CI 的 native CLI 作业验证；sanitizer 插桩同样待 CI。
