# V1 真实程序的编译器回归

[缺口清单](compiler-gaps.md)按历史编号记录直接写法、绕路和验收范围。这里只维护编译器最小复现、对照输入和回归脚本。
完整复写、上游兼容测试及耗时对照由独立的 Koven-Benchmarks 仓库维护。
[拆分前的命令与补丁](https://github.com/Halckon/Koven/tree/82d77fc2b5f0a68ffd754a3b552c511962a16aa3/bench/v1-repairs)只用于还原历史证据。

## 定向复测

在 Koven 根目录设置 `CLI` 为本机 `kovenc` 的绝对路径。每条命令可单独运行。
输出使用新的临时目录，保留原始回执在仓库外。检查失败、构建失败、运行结果分开记录。

```sh
set -e
d=bench/v1-repairs
out=$(mktemp -d)
python3 -B "$d/p0_probes.py" "$CLI" "$out/p0.json"
python3 -B "$d/book_probes.py" "$CLI" "$out/book.json"
for group in ledger leveldb clox goawk map-remove payload capture nested loop temporary sibling; do
    python3 -B "$d/book_probes.py" "$CLI" "$out/$group.json" "--$group"
done
python3 -B "$d/conditional_exit.py" "$CLI" "$out/conditional.json"
python3 -B "$d/conditional_exit.py" "$CLI" "$out/arithmetic.json" --arithmetic
python3 -B "$d/conditional_exit.py" "$CLI" "$out/ledger_exit.json" --ledger
python3 -B "$d/iteration_probe.py" "$CLI" "$out/iteration.json"
python3 -B "$d/map_key_probe.py" "$CLI" "$out/keys"
python3 -B "$d/xsv/verify_probes.py" "$CLI" "$out/xsv.json"
```

每份输入分别走单文件和项目入口。驱动会核对运行结果，或匹配已知失败及其阶段。
已知拒绝可以令复测脚本正常退出，核对时必须查看各例的 `check` 和 `build`。
xsv 的 `minimal` 含主动终止，只核对构建。Rust Book 的 `reduced` 入口为空，不验证网络行为。
编译器修复后先用同一输入核对两种入口，再在独立仓库验证对应程序的实际行为。
