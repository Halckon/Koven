# SPEC-0902：范围算法教程对齐双入口标准库加载

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：核对单文件和 project 的范围导入示例时 · **唯一真源**：本次双入口验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 基点 | `aa98e5ec3cc1a775a283896e2b554136ec0858f7` 的 v1 合流候选 |
| 路线图 | V5 |
| 语言规范 | [Guide 02 标准环境](../../guide/02-names-files-packages.md#标准环境与允许加载的标准库源) |
| 示例 | [List/View 范围教程](../../tutorials/koven-tour.md#listview-范围与正常短路) |

## 交付

对齐当前 single 和 project CLI 共用的标准库资产加载路径。教程用一个具名 `List<String>`
展示显式导入 `take`、绑定借用范围并遍历。底层借用和控制流范围继续由指南和架构记录。
题为 `range-take` 的具名 fence 提供单文件 CI 合同。项目对照在同一源码前添加标准包头，
使用现有教程 manifest。

## 验收

- 复用 macOS arm64 合流候选，编译器 SHA-256 为
  `c2fca033c100587390a89ae092cb7778abad8374392ec8eddaa9c29faeef95ca`。
  单文件 `kovenc run available-colors.ko` 和添加 `package app` 后的项目
  `kovenc run --project project.toml --entry app.main` 都退出 0，stderr 为空，stdout 精确为
  `amber\nblue\n`。源码 SHA-256 为 `33293632bed242898eda6ffb5186eca2919961aa57eb2f975419467672a1a690`，
  仓外回执 SHA-256 为 `288d8d6f4f548d2e83d2918d8fac138b925b8cbb381fe6a033e54fe1405f7e23`。
- 当前候选复用固定 Linux x86_64 编译器，单文件与项目各通过三条普通命令。
  与 Box 示例共用回执 SHA-256 为 `2b9b79d588e99e3502261383341226f20cd90808dd9bb43362d24f9c031b1264`。
