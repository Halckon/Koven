# ADR-0046：同一 project.toml 中的 workspace 与本地源码依赖

> **性质**：架构决策记录 · **状态**：accepted · **读取时机**：实现 workspace 聚合、选择成员或解析本地源码依赖时 · **唯一真源**：本 ADR 的工具层合同

## 状态

accepted

## 接受依据

2026-12-12 用户明确启用。局部扩展 [ADR-0022](0022-minimal-project-manifest-source-discovery.md) 的可选字段，沿用 [ADR-0020](0020-multifile-compilation-unit.md) 的单 object 边界。项目可见性见 [Guide 02](../../guide/02-names-files-packages.md#跨文件可见性)。

## 根与成员

一个目录只需一个 `project.toml`。根文件沿用 `schema = "koven.project"` 和整数 `version = 1`。只有 workspace 表的根用于聚合；同时有 project 表时，根自身也是成员。

```toml
schema = "koven.project"
version = 1

[workspace]
members = ["apps/report", "apps/audit", "libs/textkit"]
```

成员路径指向含 `project.toml` 的工作区子目录，显式列举；重复路径、无项目的成员、重名成员及越界路径是加载错误。成员名取自其 project 表。CLI 接收显式 manifest 路径；单个项目可从自身 manifest 独立运行。workspace 聚合只决定要对哪些项目执行命令，不产生依赖。

```toml
# apps/report/project.toml；apps/audit 可声明同一个依赖。
schema = "koven.project"
version = 1

[project]
name = "report"
language-version = "1"
source-roots = ["src"]

[dependencies]
textkit = { path = "../../libs/textkit" }
```

库使用相同的 project 表、自己的名字和 source roots。依赖路径相对声明方目录，可用父目录段并可指向 workspace 外的本地项目。键须与被依赖项目的 name 完全一致。首版只接受 path 项；source roots 仍限所属项目。

## 从一张图构建一个成员

1. 加载所选项目及传递依赖的 manifest，边从使用者指向提供者。用解析后的物理项目身份折叠钻石；一个闭包内项目名唯一。缺失、同名异址、环及 IO 错误经 operational error 报告。
2. 依赖先于使用者，稳定遍历使用项目名打破顺序差异。每个源码拥有独立的 (项目名、root、逻辑路径)；物理路径只用于 IO、物理重叠检查、调试和 URI 展示。同一物理文件不能被两个项目收录。
3. driver 将整个闭包及正常标准源交给一次 frontend。完整诊断先于 entry 选择；构建只从所选项目选 entry，生成一个 object 后沿用现有的链接和发布流程。
4. `source-set --project … --graph` 显式导出 `koven.project.source-graph` v1，含根项目、项目的直接边、分项目的 roots 和源文件。旧 `koven.lsp.source-set` v1 有严格字段校验，只服务可用旧协议表达的输入。图导出失败时 stdout 为空。

## 取舍

参照 Cargo 的根清单和成员选择，以及 Maven reactor 的聚合与依赖排序。选用显式路径有利于复核输入，成员独立检查能避免无关应用的同名包冲突。与现有编译器共用单态化和单 object，可直接验证一库双应用；代价是两个应用各自检查其闭包。远程版本求解、二进制库、增量缓存与全工作区 IDE 导航分别立项。[Cargo Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html) · [Maven reactor](https://maven.apache.org/guides/mini/guide-multiple-modules.html)
