"""SPEC-1350、1327：由确定性种子组合 v1 近期能力的随机案例生成器。

只产出 generated_lowering 的结构化 IR；合法性由生成期作用域/移动跟踪加参考解释器
试运行共同保证，越出生成域的草稿换下一个子流重试，不向编译器提交。
"""
import hashlib

if __package__:
    from . import generated_lowering as ir
else:
    import generated_lowering as ir

GENERATOR_VERSION = "generated-lowering-v4"
MAX_DRAFTS = 200

COPYABLE = ("Int", "Long", "Boolean", "Pt", "Col", "Wrap<Int>")
ELVIS = (*COPYABLE, "String", "Tag", "List<Int>")
ELEMENTS = ("Int", "String", "Pt", "Col", "Unit", "Res")
ERRORS = ("Int", "String", "Pt", "Res")
PAYLOADS = ("Int", "Long", "Boolean", "String", "Pt", "Col", "Wrap<Int>", "Wrap<Pt>", "Unit", "Res",
            "Int?", "Long?", "Boolean?", "String?", "Pt?", "Col?", "Wrap<Int>?",
            "List<Int>", "List<String>", "MutableList<Int>", "MutableList<Res>",
            "Map<String, Int>", "MutableMap<Int, Res>")
EQUALITY = (*COPYABLE, "String")
# 每个能力族至少要有一个案例实际通过，否则“全部未实现”会伪装成绿灯。
FAMILIES = ("elvis", "propagate", "equality", "unit-element", "resource-element", "inout-list",
            "exit:return", "exit:break", "exit:continue", "carried", "endless")

# 已确认但尚未修复的缺陷：生成器避开该形态，门禁仍逐次运行最小复现并要求原样失败。
# 复现一旦改变结果即报错；届时删除条目以重新放开生成域，并提升 GENERATOR_VERSION。
KNOWN_DEFECTS = {}


class Draw:
    """SHA-256 计数器流：选择只依赖版本、种子、案例序号和草稿序号。"""
    def __init__(self, *key):
        self.key, self.count = "/".join(map(str, (GENERATOR_VERSION, *key))), 0

    def below(self, bound):
        digest = hashlib.sha256(f"{self.key}/{self.count}".encode()).digest()
        self.count += 1
        return int.from_bytes(digest, "big") % bound

    def chance(self, percent):
        return self.below(100) < percent

    def pick(self, items):
        return items[self.below(len(items))]


class Variable:
    def __init__(self, name, ty, block, *, mutable=False, owned=True):
        self.name, self.ty, self.block, self.mutable, self.owned = name, ty, block, mutable, owned
        self.moved = self.locked = False


def _slug(ty):
    return "".join(char for char in ty.replace("?", "Opt") if char.isalnum())


class Builder:
    """一个案例的生成状态；`scopes` 是可见变量，`blocks` 是当前词法块路径。"""
    def __init__(self, draw, prefix):
        self.draw, self.prefix = draw, prefix
        self.functions, self.features = {}, set()
        self.serial = 0
        self.scopes, self.blocks, self.loops = [[]], [0], 0
        self.returns, self.budget = "Unit", 0

    # --- 名称与变量 ---
    def fresh(self, stem):
        self.serial += 1
        return f"{stem}{self.serial}"

    def declare(self, name, ty, **flags):
        variable = Variable(name, ty, self.blocks[-1], **flags)
        self.scopes[-1].append(variable)
        return variable

    def visible(self, *types, mutable=None, here=False):
        return [item for scope in self.scopes for item in scope
                if item.ty in types and not item.moved and (mutable is None or item.mutable == mutable)
                and (not here or item.block == self.blocks[-1])]

    def movable(self, ty):
        """只在声明所在的同一词法块无条件移动；条件移动属于 E2 细化，不在本域。"""
        return [item for item in self.visible(ty, here=True) if item.owned and not item.locked]

    def move(self, variable):
        variable.moved = True
        return ["move", variable.name]

    # --- 值的构造 ---
    def integer(self):
        choices = self.visible("Int")
        if choices and self.draw.chance(60):
            return ["var", self.draw.pick(choices).name]
        return ["int", self.draw.below(7)]

    def condition(self):
        flags = self.visible("Boolean")
        if flags and self.draw.chance(50):
            return ["var", self.draw.pick(flags).name]
        return ["bin", self.draw.pick((">", "<", "==", "!=")), self.integer(), ["int", self.draw.below(5)]]

    def flag(self):
        flags = self.visible("Boolean")
        return ["var", self.draw.pick(flags).name] if flags else ["bool", self.draw.chance(50)]

    def make(self, ty, k, pre=None):
        """由 Int 表达式 k 构造 ty；需要先建可变容器的类型把语句写入 pre。"""
        if ty == "Int":
            return k
        if ty == "Long":
            return ["tolong", k]
        if ty == "Boolean":
            return ["bin", ">", k, ["int", 2]]
        if ty == "String":
            return ["interp", ["s", k]]
        if ty == "Pt":
            return ["new", "Pt", [k, ["int", self.draw.below(3)]]]
        if ty == "Col":
            return ["col", None if self.draw.chance(25) else k]
        if ty == "Wrap<Int>":
            return ["new", ty, [k]]
        if ty == "Wrap<Pt>":
            return ["new", ty, [["new", "Pt", [k, ["int", 1]]]]]
        if ty == "Tag":
            return ["new", "Tag", [["interp", ["t", k]]]]
        if ty == "Res":
            return ["new", "Res", [["interp", [self.fresh("r") + "-", k]], k]]
        if ty == "Unit":
            return ["call", self.note(), [k]]
        if ty in ("List<Int>", "MutableList<Int>"):
            return ["listof", "listOf" if ty[0] == "L" else "mutableListOf", [k, ["int", 5]]]
        if ty == "List<String>":
            return ["listof", "listOf", [["interp", ["e", k]], ["str", "z"]]]
        if ty == "Map<String, Int>":
            return ["mapof", [[["str", "a"], k], [["str", "b"], ["int", 2]]]]
        name = self.fresh("c")
        if ty == "MutableList<Res>":
            pre.append(["var", name, ty, ["listof", "mutableListOf", []]])
            pre += [["do", ["method", name, "add", [self.make("Res", k)]]] for _ in range(1 + self.draw.below(2))]
        elif ty == "MutableMap<Int, Res>":
            pre.append(["var", name, None, ["listof", "mutableMapOf<Int, Res>", []]])
            pre.append(["do", ["method", name, "put", [k, self.make("Res", k)]]])
        else:
            raise ValueError(f"no maker for {ty}")
        return ["move", name]

    # --- 顶层 helper：同一案例内按类型复用 ---
    def helper(self, name, params, ret, build):
        name = f"{self.prefix}{name}"
        if name not in self.functions:
            self.functions[name] = None  # 占位，防止 build 内递归生成
            self.functions[name] = {"params": params, "ret": ret, "body": build()}
        return name

    def note(self):
        return self.helper("note", [["", "k", "Int"]], "Unit", lambda: [["print", ["interp", ["note ", ["var", "k"]]]]])

    def optional(self, ty):
        return self.helper(f"opt{_slug(ty)}", [["", "some", "Boolean"], ["", "k", "Int"]], ty + "?", lambda: [
            ["print", ["interp", ["opt ", ["var", "k"]]]],
            ["if", ["var", "some"], [["return", self.make(ty, ["var", "k"])]], []], ["return", ["null"]]])

    def fallback(self, ty):
        return self.helper(f"fb{_slug(ty)}", [["", "k", "Int"]], ty, lambda: [
            ["print", ["interp", ["fb ", ["var", "k"]]]], ["return", self.make(ty, ["var", "k"])]])

    def attempt(self, ty, error):
        def build():
            k, body = ["var", "k"], []
            if self.draw.chance(50):
                body.append(["val", "inner", None, self.make("Res", k)])
            body.append(["if", ["bin", "==", ["bin", "%", k, ["int", 3]], ["int", 0]],
                         [["return", ["err", self.make(error, k)]]], []])
            if ty.endswith("?"):
                body.append(["if", ["bin", "==", ["bin", "%", k, ["int", 3]], ["int", 1]],
                             [["return", ["ok", ["null"]]]], []])
            value = self.make(ty.rstrip("?"), k, body)
            return [*body, ["return", ["ok", value]]]
        return self.helper(f"try{_slug(ty)}Or{_slug(error)}", [["", "k", "Int"]], f"Result<{ty}, {error}>", build)

    # --- 观察 ---
    def pending(self):
        """目前明确未实现的写法只留少量样本，接线后它们会自动转为通过。"""
        return self.draw.chance(3)

    def show(self, ty, place):
        """打印一个具名 place；只借用或复制，不改变所有权。"""
        if "." in place and (ty == "Pt" or ty.startswith("Wrap<")) and not self.pending():
            # 值类载荷的直接两级投影 `r.success.x` 未实现，先复制到局部。
            name = self.fresh("v")
            return [["val", name, None, ["var", place]], *self.show(ty, name)]
        if ty.endswith("?"):
            inner = ty[:-1]
            if inner == "String" and "." in place:
                return [["print", ["interp", ["absent=", ["bin", "==", ["var", place], ["null"]]]]]]
            pre = []
            if "." in place:
                name = self.fresh("v")
                pre, place = [["val", name, None, ["var", place]]], name
            return [*pre, ["if", ["bin", "==", ["var", place], ["null"]], [["print", ["str", "null"]]],
                           self.show(inner, place)]]
        if ty in ("Int", "Long", "Boolean"):
            return [["print", ["interp", ["=", ["var", place]]]]]
        if ty == "String":
            return [["print", ["concat", ["str", "="], ["var", place]]]]
        if ty == "Pt":
            return [["print", ["interp", ["pt ", ["field", place, "x"], ",", ["field", place, "y"]]]]]
        if ty == "Col":
            return [["print", ["call", "colText", [["var", place]]]]]
        if ty.startswith("Wrap<"):
            name = self.fresh("w")
            return [["val", name, None, ["field", place, "item"]], *self.show(ty[5:-1], name)]
        if ty == "Tag":
            return [["print", ["field", place, "name"]]]
        if ty == "Res":
            return [["print", ["interp", ["res ", ["field", place, "n"]]]]]
        if ty == "Unit":
            return [["print", ["str", "unit"]]]
        if ty.startswith("Map<") and "." not in place:
            return [["print", ["interp", [["size", place], " ", ["elvis", ["index", place, ["str", "a"]], ["int", -1]]]]]]
        shown = [["print", ["interp", ["size ", ["size", place]]]]]
        element = ty.partition("<")[2][:-1]
        if "Map<" not in ty and element != "Unit" and self.draw.chance(60):
            name = self.fresh("e")
            shown.append(["foreach", name, place, self.show(element, name)])
        return shown

    def bind(self, ty, value, *, annotation=None):
        name = self.fresh("v")
        self.declare(name, ty)
        return [["val", name, annotation, value], *([] if self.draw.chance(15) else self.show(ty, name))]

    # --- 离开当前路径 ---
    def result(self, pre):
        """构造返回值；返回即离开函数，因此 Res 载荷可移动任一可见 owner。"""
        ty = self.returns
        k = self.integer()
        if ty == "Unit":
            return None
        if not ty.startswith("Result<"):
            return self.make(ty, k)
        payload, error = ty[7:-1].rsplit(", ", 1)
        if self.draw.chance(35):
            return ["err", self.make(error, k)]
        if payload == "Res":
            owned = [item for item in self.visible("Res") if item.owned and not item.locked]
            if owned and self.draw.chance(50):
                return ["ok", ["move", self.draw.pick(owned).name]]
        if payload.endswith("?"):
            return ["ok", ["null"] if self.draw.chance(40) else self.make(payload[:-1], k)]
        return ["ok", self.make(payload, k, pre)]

    def leave(self):
        """以 return / break / continue 结束一个分支。"""
        if self.loops and self.draw.chance(60):
            return [[self.draw.pick(("break", "continue"))]]
        pre = []
        value = self.result(pre)
        return [["print", ["str", "leave"]], *pre, ["return", value]]

    def exit_expression(self):
        if self.loops and self.draw.chance(60):
            return ["exit", self.draw.pick(("break", "continue")), None]
        pre = []
        value = self.result(pre)
        return None if pre else ["exit", "return", value]

    # --- 语句片段 ---
    def nested(self, statements=3, *, loop=False, leave=0, bindings=()):
        """生成一个子块；`loop` 表示 break/continue 在此合法。"""
        # Guide 09：块内建立的非空事实不随退出带到外层，外层绑定的静态类型须复原。
        outer = [(item, item.ty) for scope in self.scopes for item in scope]
        self.serial += 1
        self.blocks.append(self.serial)
        self.scopes.append([])
        self.loops += loop
        for name, ty in bindings:
            self.declare(name, ty, owned=False)
        body = self.sequence(1 + self.draw.below(statements))
        if loop and self.draw.chance(60):
            # 离开点前后各有资源声明：离开路径清理前者，正常路径逆序清理两者。
            body += self.guard()
            body += [["if", self.condition(), self.leave(), []], *self.guard()]
        if self.draw.chance(leave):
            body += self.leave()
        self.loops -= loop
        self.scopes.pop()
        self.blocks.pop()
        for item, ty in outer:
            item.ty = ty
        return body

    def sequence(self, count):
        body = []
        for _ in range(count):
            if self.budget <= 0:
                break
            self.budget -= 1
            fragments = [self.guard, self.guard, self.elvis, self.elvis, self.elvis, self.equality, self.equality,
                         self.listing, self.listing, self.listing, self.reassign, self.transfer, self.optional_owner,
                         self.matching]
            if self.returns.startswith("Result<"):
                fragments += [self.propagate] * 4
            if len(self.blocks) < 4:
                fragments += [self.branch, self.branch, self.looping, self.looping, self.carried, self.endless]
            body += self.draw.pick(fragments)()
        return body or self.guard()

    def guard(self):
        name = self.fresh("g")
        value = self.make("Res", self.integer())
        mutable = self.draw.chance(30)
        self.declare(name, "Res", mutable=mutable)
        return [["var" if mutable else "val", name, None, value]]

    def elvis(self):
        ty = self.draw.pick(ELVIS)
        self.features.add(f"elvis:{ty}")
        k, pre, narrowed = self.integer(), [], None
        # 聚合的形参 / getOrNull 左侧配调用回退、具名 MoveOnly 左侧配发散回退，目前明确未实现。
        call_fallback = exit_fallback = True
        named = self.visible(ty + "?") if ty in COPYABLE else self.movable(ty + "?")
        lists = self.visible(f"MutableList<{ty}>") if ty in COPYABLE else []
        if named and self.draw.chance(60):
            variable = self.draw.pick(named)
            left = ["var", variable.name] if ty in COPYABLE else self.move(variable)
            call_fallback = ty not in ("Pt", "Col", "Wrap<Int>")
            exit_fallback, narrowed = ty in COPYABLE and variable.block == self.blocks[-1], variable
        elif lists and self.draw.chance(60):
            left = ["method", self.draw.pick(lists).name, "getOrNull", [["int", self.draw.below(4)]]]
            call_fallback = ty not in ("Pt", "Col", "Wrap<Int>")
        else:
            bound = self.draw.chance(40)
            # Elvis 左侧调用目前只接受平凡 Boolean 实参；复合条件先绑定可空局部即可。
            flag = self.condition() if bound or self.pending() else self.flag()
            left = ["call", self.optional(ty), [flag, k]]
            if bound:
                name = self.fresh("o")
                pre.append(["val", name, ty + "?", left])
                local = self.declare(name, ty + "?")
                left = ["var", name] if ty in COPYABLE else self.move(local)
                exit_fallback, narrowed = ty in COPYABLE, local
        style = self.draw.below(10)
        right = None
        if style < 2 and (exit_fallback or self.pending()):
            right = self.exit_expression()
            if right is not None:
                self.features.add("elvis-exit")
                if narrowed is not None:
                    # Guide 09：发散回退之后同一 place 保留非空事实，不再是可空左侧。
                    narrowed.ty = ty
        elif 2 <= style < 5 and (call_fallback or self.pending()):
            right = ["call", self.fallback(ty), [self.integer()]]
        elif style in (5, 6) and ty == "Int":
            right = ["ifx", self.condition(), ["int", self.draw.below(9)], ["bin", "+", self.integer(), ["int", 1]]]
        if right is None:
            constant = ["int", 3 + self.draw.below(5)]
            right = {"Long": ["long", 9], "Boolean": ["bool", True], "String": ["str", "lit"]}.get(ty) \
                or self.make(ty, constant)
        return [*pre, *self.bind(ty, ["elvis", left, right])]

    def propagate(self):
        error = self.returns[7:-1].rsplit(", ", 1)[1]
        ty = self.draw.pick(PAYLOADS)
        self.features |= {f"propagate:{ty}", f"propagate-error:{error}"}
        operand = ["try", ["call", self.attempt(ty, error), [self.integer()]]]
        if ty == "Unit":
            return [["do", operand]]
        return self.bind(ty, operand)

    def matching(self):
        ty, error = self.draw.pick(PAYLOADS), self.draw.pick(ERRORS)
        self.features.add(f"match:{ty}")
        name = self.fresh("m")
        call = ["call", self.attempt(ty, error), [self.integer()]]
        self.declare(name, f"Result<{ty}, {error}>")
        return [["val", name, None, call], ["whenres", name, self.show(ty, name + ".success"),
                                            [["print", ["str", "err"]], *self.show(error, name + ".error")]]]

    def equality(self):
        ty = self.draw.pick(EQUALITY)
        self.features.add(f"equality:{ty}")
        left, right = self.fresh("a"), self.fresh("b")
        k = ["int", self.draw.below(3)]
        optional = ["call", self.optional(ty), [self.condition(), self.integer()]]
        other = ["call", self.optional(ty), [self.condition(), k]] if self.draw.chance(25) else self.make(ty, k)
        self.declare(left, ty + "?")
        names = [["var", left], ["var", right]]
        if self.draw.chance(50):
            names.reverse()
        checks = [["bin", self.draw.pick(("==", "!=")), *names]]
        if self.draw.chance(50):
            checks.append(["bin", "==", ["var", left], ["null"]])
        parts = [part for check in checks for part in (" ", check)]
        return [["val", left, None, optional], ["val", right, None, other], ["print", ["interp", ["eq", *parts]]]]

    def edits(self, ty, name, owners=()):
        """对具名 MutableList 生成 1–3 个修改；下标操作由长度检查保护。"""
        body = []
        for _ in range(1 + self.draw.below(3)):
            k = self.integer()
            operation = self.draw.pick(("add", "add", "set", "insertAt", "removeAt", "removeLast", "swap", "clear"))
            index = self.draw.below(2)
            if operation == "add":
                owner = [item for item in owners if not item.moved]
                value = self.move(self.draw.pick(owner)) if owner and self.draw.chance(50) else self.make(ty, k)
                body.append(["do", ["method", name, "add", [value]]])
                continue
            if operation == "clear":
                body.append(["do", ["method", name, "clear", []]])
                continue
            if operation == "set" and name == "xs" and ty != "Int" and not self.pending():
                operation = "insertAt"
            if operation == "set":
                action = [["set", name, ["int", index], self.make(ty, k)]]
            elif operation == "insertAt":
                action = [["do", ["method", name, operation, [["int", index], self.make(ty, k)]]]]
            elif operation == "swap":
                index, action = 1, [["do", ["method", name, "swap", [["int", 0], ["int", 1]]]]]
            else:
                taken = ["method", name, operation, [["int", index]] if operation == "removeAt" else []]
                index = index if operation == "removeAt" else 0
                local = self.fresh("x")
                action = [["do", taken]] if ty == "Unit" or self.draw.chance(30) else [
                    ["val", local, None, taken], *self.show(ty, local)]
            body.append(["if", ["bin", ">", ["size", name], ["int", index]], action, []])
        return body

    def editor(self, ty):
        """`inout MutableList<T>` helper；一部分再经另一层 `&xs` 转借。"""
        params = [["inout", "xs", f"MutableList<{ty}>"], ["", "k", "Int"]]
        name = self.fresh(f"{self.prefix}edit")
        self.functions[name] = {"params": params, "ret": "Unit", "body": self.isolated_edits(ty)}
        if self.draw.chance(25):
            inner, name = name, self.fresh(f"{self.prefix}relay")
            self.functions[name] = {"params": params, "ret": "Unit", "body": [
                ["do", ["call", inner, [["inout", "xs"], ["var", "k"]]]], *self.isolated_edits(ty)]}
        return name

    def isolated_edits(self, ty):
        """helper 函数体只能看见自己的形参 `k` 与 `xs`。"""
        saved = self.scopes, self.blocks, self.loops
        self.serial += 1
        self.scopes, self.blocks, self.loops = [[Variable("k", "Int", self.serial, owned=False)]], [self.serial], 0
        body = self.edits(ty, "xs")
        self.scopes, self.blocks, self.loops = saved
        return body

    def listing(self):
        ty = self.draw.pick(ELEMENTS)
        self.features.add({"Unit": "unit-element", "Res": "resource-element"}.get(ty, f"element:{ty}"))
        found = [item for item in self.visible(f"MutableList<{ty}>", mutable=True) if not item.locked]
        body = []
        if found and self.draw.chance(70):
            name = self.draw.pick(found).name
        else:
            name = self.fresh("xs")
            initial = [self.make(ty, self.integer()) for _ in range(self.draw.below(3))]
            body.append(["var", name, f"MutableList<{ty}>", ["listof", "mutableListOf", initial]])
            self.declare(name, f"MutableList<{ty}>", mutable=True)
        if self.draw.chance(50):
            self.features.add("inout-list")
            body.append(["do", ["call", self.editor(ty), [["inout", name], self.integer()]]])
        if self.draw.chance(70):
            body += self.edits(ty, name, self.movable(ty) if ty == "Res" else ())
        return [*body, *self.show(f"MutableList<{ty}>", name)]

    def reassign(self):
        found = [item for item in self.visible("Res", mutable=True) if not item.locked]
        if not found:
            return self.guard()
        self.features.add("reassign")
        return [["assign", self.draw.pick(found).name, self.make("Res", self.integer())]]

    def transfer(self):
        found = self.movable("Res")
        if not found:
            return self.guard()
        self.features.add("move")
        source = self.draw.pick(found)
        if self.draw.chance(50):
            name = self.fresh("g")
            moved = self.move(source)
            self.declare(name, "Res")
            return [["val", name, None, moved]]
        eat = self.helper("eat", [["own", "r", "Res"]], "Int", lambda: [
            ["print", ["interp", ["eat ", ["field", "r", "n"]]]], ["return", ["field", "r", "n"]]])
        return self.bind("Int", ["call", eat, [self.move(source)]])

    def optional_owner(self):
        self.features.add("optional-resource")
        name = self.fresh("n")
        self.declare(name, "Res?")
        return [["val", name, None, ["call", self.optional("Res"), [self.condition(), self.integer()]]],
                *self.show("Res?", name)]

    def branch(self):
        condition = self.condition()
        then = self.nested(2, leave=45)
        return [["if", condition, then, self.nested(2) if self.draw.chance(35) else []]]

    def looping(self):
        kind = self.draw.pick(("for", "for", "foreach", "while", "loop"))
        self.features.add(f"loop:{kind}")
        if kind == "for":
            name = self.fresh("i")
            return [["for", name, ["int", 0], ["int", 1 + self.draw.below(3)],
                     self.nested(3, loop=True, leave=15, bindings=[(name, "Int")])]]
        if kind == "foreach":
            types = [f"MutableList<{ty}>" for ty in ELEMENTS if ty != "Unit"]
            found = self.visible(*types)
            if not found:
                return self.listing()
            source, name = self.draw.pick(found), self.fresh("e")
            element, before = source.ty[12:-1], source.locked
            source.locked = True
            body = self.nested(2, loop=True, leave=15, bindings=[(name, element)])
            source.locked = before
            return [["foreach", name, source.name, [*self.show(element, name), *body]]]
        # 计数在循环体首句推进，continue 不会造成死循环。
        name, bound = self.fresh("i"), 1 + self.draw.below(3)
        step = ["assign", name, ["bin", "+", ["var", name], ["int", 1]]]
        body = self.nested(3, loop=True, leave=15)
        head = [["var", name, None, ["int", 0]]]
        if kind == "while":
            return [*head, ["while", ["bin", "<", ["var", name], ["int", bound]], [step, *body]]]
        return [*head, ["loop", [step, ["if", ["bin", ">", ["var", name], ["int", bound]], [["break"]], []], *body]]]

    def carried(self):
        """外层 `var` 在循环内有条件或无条件重赋，循环结束后仍读取：旧值恰好析构一次，新值跨轮保留。"""
        self.features.add("carried")
        name, index = self.fresh("g"), self.fresh("i")
        variable = self.declare(name, "Res", mutable=True)
        variable.locked = True
        first = self.make("Res", self.integer())
        assign = ["assign", name, self.make("Res", ["var", index])]
        body = self.nested(2, loop=True, bindings=[(index, "Int")])
        if self.draw.chance(50):
            assign = ["if", ["bin", self.draw.pick(("==", ">")), ["var", index], ["int", self.draw.below(3)]], [assign], []]
        body.insert(0 if self.draw.chance(50) else len(body), assign)
        variable.locked = False
        return [["var", name, None, first],
                ["for", index, ["int", 0], ["int", self.draw.below(4)], body], *self.show("Res", name)]

    def endless(self):
        """没有 `break` 的 `loop`：唯一出口是 `return`，函数末尾不可达。"""
        self.features.add("endless")
        name = self.fresh(f"{self.prefix}spin")
        saved = self.scopes, self.blocks, self.loops, self.returns
        self.serial += 1
        self.scopes, self.blocks = [[Variable("k", "Int", self.serial, owned=False)]], [self.serial]
        self.loops, self.returns = 0, "Int"
        owner, index = self.guard(), self.fresh("i")
        step = ["assign", index, ["bin", "+", ["var", index], ["int", 1]]]
        body = self.nested(2)
        leave = ["if", ["bin", ">", ["var", index], ["int", self.draw.below(3)]], self.leave(), []]
        self.scopes, self.blocks, self.loops, self.returns = saved
        self.functions[name] = {"params": [["", "k", "Int"]], "ret": "Int", "body": [
            *owner, ["var", index, None, ["int", 0]], ["loop", [step, *body, leave]]]}
        return self.bind("Int", ["call", name, [self.integer()]])

    # --- 案例 ---
    def case(self, identity):
        payload = self.draw.pick(PAYLOADS)
        self.returns = self.draw.pick(("Unit", "Int", "String", *[f"Result<{payload}, {self.draw.pick(ERRORS)}>"] * 4))
        params, optional = [["", "b", "Boolean"], ["", "k", "Int"]], None
        self.declare("b", "Boolean", owned=False)
        self.declare("k", "Int", owned=False)
        if self.draw.chance(60):
            optional = self.draw.pick((*COPYABLE, "String", "Tag"))
            params.append(["own", "p", optional + "?"])
            self.declare("p", optional + "?")
        self.budget = 5 + self.draw.below(6)
        body = self.sequence(self.budget)
        if self.returns != "Unit":
            pre = []
            value = self.result(pre)
            body += [*pre, ["return", value]]
        name = f"{self.prefix}run"
        self.functions[name] = {"params": params, "ret": self.returns, "body": body}
        calls = []
        for flag, k in ((True, 1 + self.draw.below(3)), (False, self.draw.below(3)), (self.draw.chance(50), 3 + self.draw.below(3))):
            arguments = [["bool", flag], ["int", k]]
            if optional is not None:
                arguments.append(["null"] if self.draw.chance(45) else self.make(optional, ["int", self.draw.below(5)]))
            calls += self.report(["call", name, arguments])
        return {"id": identity, "functions": {key: value for key, value in self.functions.items() if value},
                "calls": calls, "features": sorted(self.features)}

    def report(self, call):
        if self.returns == "Unit":
            return [["do", call]]
        if self.returns == "Int":
            return [["print", ["interp", ["returned ", call]]]]
        if self.returns == "String":
            return [["print", call]]
        payload, error = self.returns[7:-1].rsplit(", ", 1)
        # 收窄 own 形参后读取类载荷字段 `r.error.n` 未实现；移入局部后读取已支持。
        rebind = "Res" in (payload, error) and not self.pending()
        subject = "m" if rebind else "r"
        name = self.helper("report", [["own", "r", self.returns]], "Unit", lambda: [
            *([["val", "m", None, ["move", "r"]]] if rebind else []),
            ["whenres", subject, [["print", ["str", "ok"]], *self.show(payload, subject + ".success")],
             [["print", ["str", "err"]], *self.show(error, subject + ".error")]], ["print", ["str", "reported"]]])
        return [["do", ["call", name, [call]]]]


def generate(seed, index):
    """返回一个合法案例；草稿越出生成域时换子流重试，保持确定。"""
    identity = f"s{seed}c{index}"
    for draft in range(MAX_DRAFTS):
        case = Builder(Draw(seed, index, draft), identity).case(identity)
        try:
            built = ir.program([case])
        except ir.InvalidProgram:
            continue
        events = [name for name in built["events"] if name.startswith("exit:")]
        return {**case, "functions": ir.closure(case["functions"], case["calls"]),
                "features": sorted({*case["features"], *events}),
                "generator_version": GENERATOR_VERSION, "seed": seed, "index": index, "draft": draft}
    raise RuntimeError(f"no valid draft for {identity}")
