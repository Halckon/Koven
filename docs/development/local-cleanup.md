# 本地工作树与构建缓存清理

> **性质**：操作指南 · **状态**：current · **读取时机**：本机磁盘清理前 · **唯一真源**：本页

入口为 [`scripts/cleanup_local.py`](../../scripts/cleanup_local.py)，只使用 Python 标准库、Git 和
`lsof`。面向当前用户的 macOS 本机维护，不属于编译器 Phase，也不改变语言或 CI 行为。

## 使用

```bash
# 默认预览：刷新 origin/main 并读取状态，不删除任何文件或分支
python3 scripts/cleanup_local.py

# 确认预览后执行；建议先停止其他终端、Agent 和构建任务
python3 scripts/cleanup_local.py --apply > /private/tmp/cleanup-koven-latest.log

# 只考虑超过 12 小时的缓存（最小允许值为 3）
python3 scripts/cleanup_local.py --hours 12 --apply

# 安全边界测试，不清理真实仓库
python3 -m unittest scripts.tests.test_cleanup_local
```

预览和执行都会 fetch，因此需要可访问 `origin`；预览不是完全无 Git 元数据写入。
执行会重新扫描，不读取或信任之前保存的计划。输出逐项 JSON 操作及最终摘要，错误时非零退出；
已经完成的删除不可回滚。日志放仓库外，不提交原始运行输出。

## 保留边界

- 以本次 fetch 后固定的 `origin/main` 提交为准，只有其祖先 tip 才视为已合并。
  squash/cherry-pick 后没有祖先关系的分支保守保留，不按同名 PR 或 patch 相似度判断。
- 保留主工作树、脚本所在工作树、locked 工作树、未合并工作树，以及任何存在已跟踪改动、
  未跟踪文件或 **ignored 文件** 的工作树。不使用 `--force`。
- 通过当前用户的 `lsof` 识别打开文件与 cwd，保留命中的目录；`lsof` 失败即停止。
  不使用 sudo，不能保证发现其他用户或权限受限进程的访问。
- 仅删除未被任何工作树检出的已合并本地分支；保留 `main`、`master`。
  使用 `git branch -d`，Git 额外拒绝时停止，不回退到 `-D`。不删除远程分支，不 reset 或提交。
- 构建缓存限 `/private/tmp` 下大小写不敏感的 `koven*` 实体目录内，且输出根同时有
  `.rustc_info.json` 与 `CACHEDIR.TAG`。根目录含 `.git`、`Cargo.toml`、`src` 或 `crates`
  则拒绝；递归发现这些源码/仓库标记、`.rs`、`.ko`、`.patch`、`.diff` 文件、符号链接或跨设备
  节点也拒绝整个候选。扫描不会进入任何已注册工作树，也不会穿越其他 `.git` 工作树边界；
  因此工作树内的旧 `target/` 同样保留，需另行人工处理。
- 递归检查缓存内所有节点及根的 mtime，全部早于启动时的阈值才考虑删除；删除前重新核时间和占用。
  不按顶层目录 mtime 猜测整个缓存年龄，不运行 `cargo clean`。
- 源码、日志、补丁、验收记录及未识别的构建目录不单独删除。失效工作树登记不自动 prune，
  避免把暂时离线的磁盘目录视为废弃；需要时单独检查 `git worktree prune --dry-run --verbose`。

这是可信本机目录的尽力保护工具，不是针对恶意并发进程的安全隔离器。检查与删除之间仍有竞态，
**执行时不要启动新构建、切换待清理分支或修改候选目录**。输出的 bytes 是文件分配块统计，
不承诺 APFS 快照、克隆或硬链接场景中的实际可用空间增量；工作树的文件不另估算空间。
