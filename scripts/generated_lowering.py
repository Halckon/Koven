"""SPEC-1350：通用 lowering 随机程序的结构化 IR、源码渲染器与独立参考解释器。

渲染器和解释器只共享这里的 JSON 形状；解释器不读源码、编译器事实或原生输出，
按 Guide 09/10/12 自行执行求值顺序、`?` 传播、短路与词法作用域逆序析构。
IR 把 move 与借用读取分成不同节点，两者渲染成同样的源码。
"""
import collections

I32 = range(-2**31, 2**31)
STEP_LIMIT = 20_000

PRELUDE = '''class Res(val tag: String, val n: Int) {
    deinit() { println("drop " + this.tag) }
}
class Tag(val name: String)
value class Pt(val x: Int, val y: Int)
value class Wrap<T>(val item: T)
enum class Col { Red, Num(v: Int) }
fun colText(c: Col): String = when (c) {
    is Col.Red -> "Red".clone()
    is Col.Num -> { val v = c.v; "Num${v}" }
}
'''


class InvalidProgram(ValueError):
    """程序越出生成域：未定义名称、使用已移动值、越界、溢出或不终止。"""


# --- 渲染 -----------------------------------------------------------------

def _string(value):
    if any(char in value for char in '"\\$\n'):
        raise InvalidProgram("string literal outside the generated alphabet")
    return f'"{value}"'


def expression(node):
    """渲染一个表达式；复合子表达式一律加括号，不依赖优先级表。"""
    kind, *rest = node
    if kind == "int":
        return str(rest[0])
    if kind == "long":
        return f"{rest[0]}L"
    if kind == "bool":
        return "true" if rest[0] else "false"
    if kind == "str":
        return _string(rest[0])
    if kind == "null":
        return "null"
    if kind in ("var", "move"):
        return rest[0]
    if kind == "clone":
        return f"{rest[0]}.clone()"
    if kind == "new":
        return f"{rest[0]}({', '.join(map(expression, rest[1]))})"
    if kind == "col":
        return "Col.Red" if rest[0] is None else f"Col.Num({expression(rest[0])})"
    if kind == "field":
        return f"{rest[0]}.{rest[1]}"
    if kind == "tolong":
        return f"{_operand(rest[0])}.toLong()"
    if kind == "interp":
        return '"' + "".join(_string(part)[1:-1] if isinstance(part, str) else "${" + expression(part) + "}"
                             for part in rest[0]) + '"'
    if kind == "concat":
        return " + ".join(map(_operand, rest))
    if kind == "call":
        return f"{rest[0]}({', '.join(map(expression, rest[1]))})"
    if kind == "inout":
        return f"&{rest[0]}"
    if kind == "elvis":
        return f"{_operand(rest[0])} ?: {_operand(rest[1])}"
    if kind == "try":
        return f"{expression(rest[0])}?"
    if kind == "bin":
        return f"{_operand(rest[1])} {rest[0]} {_operand(rest[2])}"
    if kind == "ifx":
        return f"if ({expression(rest[0])}) {_operand(rest[1])} else {_operand(rest[2])}"
    if kind in ("ok", "err"):
        return f"{kind.capitalize()}({expression(rest[0])})"
    if kind == "exit":
        return rest[0] if rest[1] is None else f"{rest[0]} {expression(rest[1])}"
    if kind == "listof":
        return f"{rest[0]}({', '.join(map(expression, rest[1]))})"
    if kind == "mapof":
        return "mapOf(" + ", ".join(f"{expression(k)} to {expression(v)}" for k, v in rest[0]) + ")"
    if kind == "index":
        return f"{rest[0]}[{expression(rest[1])}]"
    if kind == "size":
        return f"{rest[0]}.size"
    if kind == "method":
        return f"{rest[0]}.{rest[1]}({', '.join(map(expression, rest[2]))})"
    raise InvalidProgram(f"unknown expression {kind}")


def _operand(node):
    text = expression(node)
    return f"({text})" if node[0] in ("bin", "ifx", "elvis", "concat") else text


def _statements(body, indent):
    pad = "    " * indent
    lines = []
    for node in body:
        kind, *rest = node
        if kind in ("val", "var"):
            annotation = "" if rest[1] is None else f": {rest[1]}"
            lines.append(f"{pad}{kind} {rest[0]}{annotation} = {expression(rest[2])}")
        elif kind == "assign":
            lines.append(f"{pad}{rest[0]} = {expression(rest[1])}")
        elif kind == "set":
            lines.append(f"{pad}{rest[0]}[{expression(rest[1])}] = {expression(rest[2])}")
        elif kind == "do":
            lines.append(f"{pad}{expression(rest[0])}")
        elif kind == "print":
            lines.append(f"{pad}println({expression(rest[0])})")
        elif kind == "return":
            lines.append(f"{pad}return" + ("" if rest[0] is None else f" {expression(rest[0])}"))
        elif kind in ("break", "continue"):
            lines.append(pad + kind)
        elif kind == "whenres":
            lines += [f"{pad}when ({rest[0]}) {{", f"{pad}    is Ok -> {{", *_statements(rest[1], indent + 2),
                      f"{pad}    }}", f"{pad}    is Err -> {{", *_statements(rest[2], indent + 2),
                      f"{pad}    }}", f"{pad}}}"]
        elif kind == "if":
            lines += [f"{pad}if ({expression(rest[0])}) {{", *_statements(rest[1], indent + 1)]
            if rest[2]:
                lines += [f"{pad}}} else {{", *_statements(rest[2], indent + 1)]
            lines.append(f"{pad}}}")
        else:
            if kind == "for":
                head = f"for ({rest[0]} in {expression(rest[1])}..<{expression(rest[2])})"
            elif kind == "foreach":
                head = f"for ({rest[0]} in {rest[1]})"
            elif kind == "while":
                head = f"while ({expression(rest[0])})"
            elif kind in ("loop", "block"):
                head = kind
            else:
                raise InvalidProgram(f"unknown statement {kind}")
            lines += [f"{pad}{head} {{", *_statements(rest[-1], indent + 1), f"{pad}}}"]
    return lines


def render(functions, calls):
    """完整单文件源码；`main` 依次调用 calls，并以标记行分隔。"""
    parts = [PRELUDE]
    for name, function in functions.items():
        parameters = ", ".join(f"{mode + ' ' if mode else ''}{param}: {ty}" for mode, param, ty in function["params"])
        parts.append("\n".join([f"fun {name}({parameters}): {function['ret']} {{",
                                *_statements(function["body"], 1), "}"]) + "\n")
    parts.append("\n".join(["fun main(): Unit {", *_statements(calls, 1), "}"]) + "\n")
    return "".join(parts)


# --- 参考解释器 -------------------------------------------------------------

class Resource:
    """带 deinit 的 `Res` 实例；`dropped` 用于自检恰好一次析构。"""
    def __init__(self, tag, n):
        self.tag, self.n, self.dropped = tag, n, False


class Cell:
    def __init__(self, value):
        self.value = value


class _Exit(Exception):
    def __init__(self, kind, value=None):
        self.kind, self.value = kind, value


_MOVED, UNIT = object(), ("unit",)


class Interpreter:
    def __init__(self, functions):
        self.functions = functions
        self.output, self.resources = [], []
        self.events = collections.Counter()
        self.steps = 0

    def run(self, calls):
        self.block(calls, [{}])
        if any(not resource.dropped for resource in self.resources):
            raise AssertionError("reference interpreter leaked a resource")
        return "".join(line + "\n" for line in self.output)

    # 作用域是有序 dict 列表；声明顺序即插入顺序。
    def lookup(self, scopes, name):
        for scope in reversed(scopes):
            if name in scope:
                return scope[name]
        raise InvalidProgram(f"unbound {name}")

    def read(self, scopes, name):
        """读取局部或已收窄 `Result` 局部的活动载荷（`r.success` / `r.error`）。"""
        name, _, payload = name.partition(".")
        value = self.lookup(scopes, name).value
        if value is _MOVED:
            raise InvalidProgram(f"use after move: {name}")
        if not payload:
            return value
        if value[0] != {"success": "ok", "error": "err"}[payload]:
            raise InvalidProgram("payload of the inactive case")
        return value[1]

    def present(self, scopes, name):
        """读取必须非空的 place；缩减可能剥掉判空分支，此时候选越出生成域。"""
        value = self.read(scopes, name)
        if value is None:
            raise InvalidProgram(f"absent value used as present: {name}")
        return value

    def drop(self, value):
        if isinstance(value, Resource):
            if value.dropped:
                raise AssertionError(f"reference interpreter dropped {value.tag} twice")
            value.dropped = True
            self.output.append(f"drop {value.tag}")
        elif isinstance(value, list):
            for item in reversed(value):
                self.drop(item)
        elif isinstance(value, dict):
            owned = [item for item in value.values() if holds_resource(item)]
            if len(owned) > 1:
                raise InvalidProgram("Map drop order is unspecified for several resources")
            for item in owned:
                self.drop(item)
        elif isinstance(value, tuple) and value[0] in ("ok", "err"):
            self.drop(value[1])

    def block(self, body, scopes, bindings=None):
        """执行一个词法块；任何离开方式都先逆序析构本块仍持有的 owner。"""
        scope = {} if bindings is None else bindings
        inner = [*scopes, scope]
        borrowed = set(scope)  # 循环变量、when 视图与借用形参不拥有值
        try:
            for statement in body:
                self.statement(statement, inner)
        except _Exit as leave:
            if any(holds_resource(cell.value) for name, cell in scope.items() if name not in borrowed):
                self.events[f"exit:{leave.kind}"] += 1
            raise
        finally:
            # InvalidProgram 传播时输出不再被采用，析构结果无意义但也无害。
            for name, cell in reversed(scope.items()):
                if name not in borrowed and cell.value is not _MOVED:
                    self.drop(cell.value)

    def statement(self, node, scopes):
        self.steps += 1
        if self.steps > STEP_LIMIT:
            raise InvalidProgram("step limit")
        kind, *rest = node
        temporaries = []
        value = lambda item: self.value(item, scopes, temporaries)
        try:
            if kind in ("val", "var"):
                result = value(rest[2])
                if any(rest[0] in scope for scope in scopes):
                    raise InvalidProgram(f"redeclared {rest[0]}")
                scopes[-1][rest[0]] = Cell(result)
            elif kind == "assign":
                result, cell = value(rest[1]), self.lookup(scopes, rest[0])
                old, cell.value = cell.value, result
                if old is not _MOVED:
                    self.drop(old)
            elif kind == "set":
                index, result, target = value(rest[1]), value(rest[2]), self.read(scopes, rest[0])
                self.bounds(index, len(target))
                old, target[index] = target[index], result
                self.drop(old)
            elif kind == "do":
                self.drop(value(rest[0]))
            elif kind == "print":
                self.output.append(self.text(value(rest[0])))
            elif kind == "return":
                raise _Exit("return", UNIT if rest[0] is None else value(rest[0]))
            elif kind in ("break", "continue"):
                raise _Exit(kind)
            elif kind == "if":
                self.block(rest[1] if value(rest[0]) else rest[2], scopes)
            elif kind == "block":
                self.block(rest[0], scopes)
            elif kind == "whenres":
                self.block(rest[1] if self.read(scopes, rest[0])[0] == "ok" else rest[2], scopes)
            else:
                self.loop(node, scopes, value)
        finally:
            for item in reversed(temporaries):
                self.drop(item)

    def loop(self, node, scopes, value):
        kind, *rest = node
        if kind == "for":
            low, high = value(rest[1]), value(rest[2])
            rounds = ({rest[0]: Cell(index)} for index in range(low, high))
        elif kind == "foreach":
            rounds = ({rest[0]: Cell(item)} for item in list(self.present(scopes, rest[1])))
        elif kind == "while":
            rounds = iter(lambda: {} if value(rest[0]) else None, None)
        elif kind == "loop":
            rounds = iter(dict, None)
        else:
            raise InvalidProgram(f"unknown statement {kind}")
        for bindings in rounds:
            self.steps += 1
            if self.steps > STEP_LIMIT:
                raise InvalidProgram("step limit")
            try:
                self.block(rest[-1], scopes, bindings)
            except _Exit as leave:
                if leave.kind == "break":
                    break
                if leave.kind != "continue":
                    raise

    @staticmethod
    def bounds(index, size):
        if not 0 <= index < size:
            raise InvalidProgram("index out of bounds")

    @staticmethod
    def text(value):
        if isinstance(value, bool):
            return "true" if value else "false"
        if isinstance(value, (int, str)):
            return str(value)
        raise InvalidProgram("value has no generated text form")

    def value(self, node, scopes, temporaries):
        kind, *rest = node
        value = lambda item: self.value(item, scopes, temporaries)
        if kind in ("int", "long", "bool", "str"):
            return rest[0]
        if kind == "null":
            return None
        if kind in ("var", "clone"):
            return self.read(scopes, rest[0])
        if kind == "move":
            result = self.read(scopes, rest[0])
            self.lookup(scopes, rest[0]).value = _MOVED
            return result
        if kind == "new":
            arguments = [value(item) for item in rest[1]]
            if rest[0] == "Res":
                resource = Resource(*arguments)
                self.resources.append(resource)
                return resource
            return (rest[0].split("<")[0], *arguments)
        if kind == "col":
            return ("Col", None if rest[0] is None else value(rest[0]))
        if kind == "field":
            owner = self.present(scopes, rest[0])
            if isinstance(owner, Resource):
                return getattr(owner, "tag" if rest[1] == "tag" else "n")
            position = {("Pt", "x"): 1, ("Pt", "y"): 2, ("Wrap", "item"): 1, ("Tag", "name"): 1}
            return owner[position[owner[0], rest[1]]]
        if kind == "tolong":
            return value(rest[0])
        if kind == "interp":
            return "".join(part if isinstance(part, str) else self.text(value(part)) for part in rest[0])
        if kind == "concat":
            return self.text(value(rest[0])) + self.text(value(rest[1]))
        if kind == "call":
            return self.call(rest[0], rest[1], scopes, temporaries)
        if kind == "elvis":
            left = value(rest[0])
            self.events["elvis:absent" if left is None else "elvis:present"] += 1
            return value(rest[1]) if left is None else left
        if kind == "try":
            tag, payload = value(rest[0])
            if tag == "err":
                raise _Exit("return", ("err", payload))
            return payload
        if kind == "bin":
            return self.binary(rest[0], rest[1], rest[2], value)
        if kind == "ifx":
            return value(rest[1] if value(rest[0]) else rest[2])
        if kind in ("ok", "err"):
            return (kind, value(rest[0]))
        if kind == "exit":
            raise _Exit(rest[0], UNIT if rest[1] is None else value(rest[1]))
        if kind == "listof":
            return {} if rest[0].startswith("mutableMapOf") else [value(item) for item in rest[1]]
        if kind == "mapof":
            return dict([(value(k), value(v)) for k, v in rest[0]])
        if kind == "size":
            return len(self.present(scopes, rest[0]))
        if kind == "index":
            key, target = value(rest[1]), self.present(scopes, rest[0])
            if isinstance(target, dict):
                return target.get(key)
            self.bounds(key, len(target))
            return target[key]
        if kind == "method":
            return self.method(self.read(scopes, rest[0]), rest[1], [value(item) for item in rest[2]])
        raise InvalidProgram(f"unknown expression {kind}")

    def binary(self, op, left, right, value):
        first = value(left)
        if op == "&&":
            return first and value(right)
        if op == "||":
            return first or value(right)
        second = value(right)
        if op in ("==", "!="):
            # 生成域两侧静态类型一致（至多差一层可空），Python 的结构相等即语义相等。
            return (first == second) == (op == "==")
        if op in ("<", ">"):
            return first < second if op == "<" else first > second
        if op == "%":
            if first < 0 or second <= 0:
                raise InvalidProgram("remainder outside the generated domain")
            return first % second
        result = {"+": first + second, "-": first - second, "*": first * second}[op]
        if result not in I32:
            raise InvalidProgram("integer overflow")
        return result

    def method(self, target, name, arguments):
        if name == "put":
            old = target.get(arguments[0])
            target[arguments[0]] = arguments[1]
            self.drop(old)
        elif name == "add":
            target.append(arguments[0])
        elif name == "insertAt":
            self.bounds(arguments[0], len(target) + 1)
            target.insert(*arguments)
        elif name == "swap":
            first, second = arguments
            self.bounds(first, len(target))
            self.bounds(second, len(target))
            target[first], target[second] = target[second], target[first]
        elif name == "clear":
            while target:
                self.drop(target.pop())
        elif name == "getOrNull":
            return target[arguments[0]] if 0 <= arguments[0] < len(target) else None
        elif name in ("removeAt", "removeFirst", "removeLast"):
            index = arguments[0] if name == "removeAt" else 0 if name == "removeFirst" else len(target) - 1
            self.bounds(index, len(target))
            return target.pop(index)
        else:
            raise InvalidProgram(f"unknown method {name}")
        return UNIT

    def call(self, name, arguments, scopes, temporaries):
        if name == "colText":
            color = self.value(arguments[0], scopes, temporaries)
            if color is None:
                raise InvalidProgram("absent value used as present: colText")
            return "Red" if color[1] is None else f"Num{color[1]}"
        function = self.functions[name]
        owned, borrowed = {}, {}
        for (mode, parameter, _), argument in zip(function["params"], arguments, strict=True):
            if mode == "inout":
                borrowed[parameter] = self.lookup(scopes, argument[1])
                continue
            result = self.value(argument, scopes, temporaries)
            (owned if mode == "own" else borrowed)[parameter] = Cell(result)
            if mode == "" and argument[0] not in ("var", "field", "index") and holds_resource(result):
                temporaries.append(result)
        frame = [borrowed, owned]
        returned = UNIT
        try:
            self.block(function["body"], frame)
            if function["ret"] != "Unit":
                raise InvalidProgram("missing return")
        except _Exit as leave:
            if leave.kind != "return":
                raise InvalidProgram("loop exit left its function") from leave
            returned = leave.value
        finally:
            for cell in reversed(owned.values()):
                if cell.value is not _MOVED:
                    self.drop(cell.value)
        return returned


def holds_resource(value):
    if isinstance(value, Resource):
        return True
    if isinstance(value, dict):
        return any(map(holds_resource, value.values()))
    if isinstance(value, list) or isinstance(value, tuple) and value and value[0] in ("ok", "err"):
        return any(map(holds_resource, value))
    return False


# --- 程序组装 ---------------------------------------------------------------

def _called(node, names):
    if isinstance(node, list):
        if node and node[0] == "call":
            names.append(node[1])
        for child in node:
            _called(child, names)


def closure(functions, calls):
    """按首次引用顺序保留可达函数，使缩减后的源码不携带无关 helper。"""
    kept, pending = [], []
    _called(calls, pending)
    while pending:
        name = pending.pop(0)
        if name == "colText" or name in kept:
            continue
        if name not in functions:
            raise InvalidProgram(f"unknown function {name}")
        kept.append(name)
        _called(functions[name]["body"], pending)
    return {name: functions[name] for name in functions if name in kept}


def program(cases):
    """合并若干案例：同名 helper 必须完全一致，案例函数名由生成器保证唯一。"""
    functions, calls = {}, []
    for case in cases:
        for name, function in case["functions"].items():
            if functions.setdefault(name, function) != function:
                raise InvalidProgram(f"conflicting helper {name}")
        calls.append(["print", ["str", f"-- {case['id']}"]])
        calls += case["calls"]
    functions = closure(functions, calls)
    interpreter = Interpreter(functions)
    stdout = interpreter.run(calls)
    return {"source": render(functions, calls), "stdout": stdout, "events": dict(interpreter.events)}


# --- 结构化缩减 -------------------------------------------------------------

_BODIES = {"if": (2, 3), "whenres": (2, 3), "for": (4,), "foreach": (3,), "while": (2,), "loop": (1,), "block": (1,)}


def _smaller_bodies(body):
    for index, node in enumerate(body):
        yield body[:index] + body[index + 1:]
        for slot in _BODIES.get(node[0], ()):
            if node[slot]:
                yield body[:index] + node[slot] + body[index + 1:]
            for inner in _smaller_bodies(node[slot]):
                yield body[:index] + [node[:slot] + [inner] + node[slot + 1:]] + body[index + 1:]


def shrink_candidates(case):
    """删语句或用子块替换复合语句；越出生成域的候选在这里丢弃，同因性由重放判断。"""
    candidates = [{**case, "calls": calls} for calls in _smaller_bodies(case["calls"])]
    for name, function in case["functions"].items():
        candidates += [{**case, "functions": {**case["functions"], name: {**function, "body": body}}}
                       for body in _smaller_bodies(function["body"])]
    for candidate in candidates:
        try:
            candidate = {**candidate, "functions": closure(candidate["functions"], candidate["calls"])}
            program([candidate])
        except (InvalidProgram, AssertionError):
            continue
        yield candidate
