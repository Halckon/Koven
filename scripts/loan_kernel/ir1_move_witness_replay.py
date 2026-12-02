"""重放 #518 的三个 L0131，另核对图上的先前移动位置和 K8 消息中的变量名。"""

import argparse
from dataclasses import asdict
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from . import ir1_straight_line, kernel_differential as baseline
from .ir1_move_witness import unique_prior_move


# 固定 .ko/.lk 源码对中的同一条语句。循环第二次访问与首次交付共用一个静态位置。
PRIOR_LINES = {"use-after-move": 5, "use-after-conditional-move": 7, "use-after-loop-backedge": 8}


def compare(name, compiler):
    ko_name, lk_name = name + ".ko", name + ".lk"
    source = (baseline.CORPUS / ko_name).read_bytes()
    model_source = (baseline.CORPUS / lk_name).read_bytes()
    # v1 只接收单独的源码副本。后续三方定位使用同一组原始字节。
    with TemporaryDirectory() as directory:
        compiled = Path(directory) / ko_name
        compiled.write_bytes(source)
        observation = baseline.v1_check(compiler, compiled)
        try:
            unchanged = compiled.is_file() and not compiled.is_symlink() and compiled.read_bytes() == source
        except OSError:
            unchanged = False
        if not unchanged:
            observation = {"verdict": "INPUT_CHANGED"}
    with TemporaryDirectory() as directory:
        koven, model = Path(directory) / ko_name, Path(directory) / lk_name
        koven.write_bytes(source)
        model.write_bytes(model_source)
        return compare_snapshot(name, koven, model, observation)


def compare_snapshot(name, koven, model, observation):
    case = baseline.compare_observation(name, koven, model, observation)
    result = {"case": name, "baseline_status": case["comparison_status"],
              "ko_sha256": case["v1"]["input_sha256"], "lk_sha256": case["graph"]["input_sha256"],
              "prior_move_matched": None, "subject_matched": None, "status": "not_compared"}
    if not case["matched"]:
        result["uncompared_by"] = case["uncompared_by"]
        return result

    # 已匹配的基线只接受含一个函数的图，并保留源文件实际换行字节。
    graphs = ir1_straight_line.build_graphs(model.read_bytes().decode("utf-8")).graphs
    graph, = graphs.values()
    prior = unique_prior_move(graph)
    [diagnostic] = [d for d in case["v1"]["diagnostics"] if d["severity"] == "error"]
    details = diagnostic.get("details")
    labels = []
    if isinstance(details, list):
        labels = [d.get("location") for d in details if isinstance(d, dict)
                  and d.get("kind") == "label" and d.get("message") == "value was moved here"]

    # 历史比较已核实 primary 与 graph local。K8 另提供实际变量名，未提供先前移动区间。
    primary = diagnostic["primary"]
    subject = koven.read_bytes()[primary["byte_start"]:primary["byte_end"]].decode("utf-8")
    message = case["prototype"]["diagnostics"][0]["message"]
    result.update(v1_prior_labels=labels, graph_prior=asdict(prior) if prior else None,
                  reference_message=message, subject=subject)
    suffix = " 已被移动或可能已被移动"
    if message.endswith(suffix) and message != suffix:
        result["subject_matched"] = subject == case["graph"]["diagnostics"][0]["local"] == message[:-len(suffix)]
    if prior is None:
        return result
    line = PRIOR_LINES[name]
    token = subject.encode("utf-8")
    span = baseline.source_span(model, line, b"move " + token)
    result["prior_move_matched"] = (span is not None and span[1:] == (prior.start, prior.end)
                                    and len(labels) == 1
                                    and baseline.matches_v1_location(labels[0], koven, line, token))
    if result["subject_matched"] is not None:
        result["status"] = "matched" if result["prior_move_matched"] and result["subject_matched"] else "mismatch"
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    args = parser.parse_args(argv)
    compiler = args.compiler.resolve()
    if not compiler.is_file():
        parser.error("--compiler must name a regular file")
    if any(baseline.sha256(baseline.MODEL_ROOT / name) != digest for name, digest in baseline.MODEL_DIGESTS.items()):
        parser.error("frozen reference model digest differs")
    digest = baseline.sha256(compiler)
    cases = [compare(name, compiler) for name in PRIOR_LINES]
    if not compiler.is_file() or digest != baseline.sha256(compiler):
        parser.error("compiler changed during replay")
    print(json.dumps({"scope": "offline-unique-prior-move", "compiler_sha256": digest,
                      "reference_cause_verified": False, "cases": cases}, indent=2))
    return int(any(row["status"] != "matched" for row in cases))


if __name__ == "__main__":
    raise SystemExit(main())
