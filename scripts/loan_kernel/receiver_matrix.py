"""从三份固定源码产生同根、异根与重命名变体，期望值独立于两个被测实现。"""

from __future__ import annotations

from dataclasses import dataclass
from hashlib import sha256

from .kernel_differential import CORPUS


@dataclass(frozen=True)
class Fixture:
    call: str
    argument_prefix: str
    argument_effect: str
    conflict: str = ""


FIXTURES = {
    "receiver-reservation-completed-read": Fixture("worker.update(worker.read())", "worker.update(", "nested-read"),
    "receiver-reservation-live-shared": Fixture(
        "worker.link(worker)", "worker.link(", "held-shared", "LOAN_ACTIVATION_CONFLICT",
    ),
    "receiver-reservation-move": Fixture("worker.update(consume(worker))", "consume(", "move", "LOAN_CONFLICT"),
}


EXPECTED_NAMES = frozenset(
    f"{name}-{root}-{spelling}"
    for name in FIXTURES
    for root in ("same", "other")
    for spelling in ("original", "renamed")
)
RETURN_NAMES = frozenset(
    name + "-return-moved" for name in EXPECTED_NAMES if name.startswith("receiver-reservation-move-")
)


@dataclass(frozen=True)
class Case:
    name: str
    source: bytes
    template_sha256: str
    conflict: str | None
    primary: tuple[int, int] | None
    origin: tuple[int, int] | None
    parameter: tuple[int, int] | None
    prior_move: tuple[int, int] | None = None


def replace_once(text: str, original: str, replacement: str) -> str:
    if text.count(original) != 1:
        raise ValueError(f"receiver fixture must contain exactly one {original!r}")
    return text.replace(original, replacement)


def cases(*, return_moves=False):
    for name, fixture in FIXTURES.items():
        if return_moves and fixture.argument_effect != "move":
            continue
        original = (CORPUS / f"{name}.ko").read_bytes()
        digest = sha256(original).hexdigest()
        for distinct in (False, True):
            operand = "output" if distinct else "worker"
            if fixture.argument_effect == "nested-read":
                call = f"worker.update({operand}.read( /* 内 */ ) /* 外 */ )"
            else:
                call = replace_once(fixture.call, fixture.argument_prefix + "worker", fixture.argument_prefix + operand)
            program = replace_once(original.decode("utf-8"), fixture.call, call)
            if return_moves:
                program = replace_once(program, "return output", "return " + operand)
            elif distinct and fixture.argument_effect == "move":
                program = replace_once(program, "return output", "return worker")
            for renamed in (False, True):
                rendered = program
                rendered_call = call
                root = b"worker"
                if renamed:
                    rendered = "// 中文位置\n" + program.replace("worker", "selected").replace("output", "remainder")
                    rendered_call = call.replace("worker", "selected").replace("output", "remainder")
                    root = b"selected"
                source = rendered.encode("utf-8")
                conflict = fixture.conflict if not distinct and fixture.conflict else None
                primary = origin = parameter = prior_move = None
                if conflict:
                    call_bytes = rendered_call.encode("utf-8")
                    start = source.index(call_bytes)
                    argument = start + call_bytes.rindex(root)
                    origin = (start, start + len(root))
                    primary = (argument, argument + len(root))
                    if fixture.argument_effect == "move":
                        formal = b"own item: Counter"
                        if source.count(formal) != 1:
                            raise ValueError("receiver fixture requires one Own parameter anchor")
                        position = source.index(formal)
                        parameter = (position, position + len(formal))
                elif return_moves:
                    # 只有异根调用能执行完交付并继续到 return。
                    conflict = "MOVE_UNAVAILABLE"
                    moved = b"remainder" if renamed else b"output"
                    argument = source.index(b"consume(" + moved + b")") + len(b"consume(")
                    returned = source.index(b"return " + moved) + len(b"return ")
                    prior_move = (argument, argument + len(moved))
                    primary = (returned, returned + len(moved))
                variant = f"{name}-{'other' if distinct else 'same'}-{'renamed' if renamed else 'original'}"
                if return_moves:
                    variant += "-return-moved"
                yield Case(variant, source, digest, conflict, primary, origin, parameter, prior_move)
