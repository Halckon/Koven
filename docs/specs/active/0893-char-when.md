# SPEC-0893：Char 主体的 when 原生等值匹配

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Char 主体的 when 降级 · **唯一真源**：本切片实现与验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 当前基点 | `9e0075aa6e8c6d3a8b4cbff6dffd026badcf3c1c` 的 v1 合流树 |
| 来源 | `e4d6ff0bc20a234bb1ed81cf3c147b42ea5924e5` 的历史 SPEC-0893 切片 |
| 路线图 | N02 |
| 语言规范 | [Guide 06](../../guide/06-blocks-control-flow.md#when) |

## 交付

普通 `when` 接受非空 `Char` 主体和同型表达式选择器。后端在分支前求值一次主体，沿用等值比较
按源码顺序求值选择器，并在匹配后停止。异型选择器继续由 Phase 2 报 `L0107`。

## 验收

- 历史候选的正向回归在 macOS 的单文件和项目入口验证 ASCII、非 ASCII、补充平面 Unicode 标量、
  `else` 及短路顺序。当前基点附近的冻结 Mac CLI 在双入口对同一输入 check 成功，原生报告
  `UnsupportedNode`。Char 主体加 Int 选择器在两入口均报 `L0107`。回执 SHA-256 为
  `9c3b743a39f77542f2ced38a4e621a4897e382928cee5c6adbe5e7f37c212100`。
- 原始 [config_parse](../../../conformance/programs/config_parse/main.ko) 的历史首错位于
  `digit` 的 `when`，源码字节 `1019..1152`。配置计数对照保留 `digit`、`parseConfig` 和原三组
  输入，两入口通过 check 并在 Phase 4 失败。仅把对照中的 `digit` 改写成同义 if 链，单文件输出
  `4 settings` 和两个原始错误，表明计数路径所用的 Result 传播及活动容器长度已可执行。
- 原始 [expr_eval](../../../conformance/programs/expr_eval/main.ko) 同样使用 Char 主体。
  保留原六组输入的解析对照以同义 if 链替换 `digit` 后，单文件执行四个成功分支及两项原始位置
  错误。原程序与目标输出登记保留。两原程序及区分性对照回执 SHA-256 为
  `735a7bb52b6ad4fc2a4bfb402fe65dba4e6c9038424dfde3f824edb2afffdb78`。
- 当前候选的两个 `native_cli native_char_when` 回归在 macOS arm64 与固定 Linux x86_64 均通过。
  两宿主在相同双入口中保留原始 Char `when`，配置计数与表达式解析对照均匹配原输出。两份完整
  程序继续在 Phase 4 报 `UnsupportedNode`。配置报告的字段来源迭代见
  [Guide 12 IR/Phase 交接与非目标](../../guide/12-collections-destructuring.md#irphase-交接与非目标)。
  `Setting.toString` 和 `expr_eval.show` 的共享借用枚举属于已有 E3 路线。正式候选 CI 待验。
