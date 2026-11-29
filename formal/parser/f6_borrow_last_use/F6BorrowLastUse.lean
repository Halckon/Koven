namespace F6BorrowLastUse

inductive BinaryOpKind where
  | logicalAnd
  | logicalOr
  | elvis
  | arithmeticOrComparison
  deriving DecidableEq, Repr

def seedIsLive (inActive inFuture inInherited : Bool) : Bool :=
  inActive && (inFuture || inInherited)

def shouldPropagateParentLive (parentInActive parentAlreadyLive : Bool) : Bool :=
  parentInActive && !parentAlreadyLive

def isDeadAfterClosure (inActive inLive : Bool) : Bool :=
  inActive && !inLive

def isSupportedStraightLineBinaryOp (op : BinaryOpKind) : Bool :=
  match op with
  | .logicalAnd | .logicalOr | .elvis => false
  | .arithmeticOrComparison => true

def shouldRecordAfterStatement (namedLoopLastRead : Option Nat) (stmt : Nat) : Bool :=
  match namedLoopLastRead with
  | none => true
  | some lastRead => stmt == lastRead

/-- 定理 1（complete finite domain）：初始存活种子必须属于 active 且至少满足 future 或 inherited。 -/
theorem seedIsLive_exact (inActive inFuture inInherited : Bool) :
    seedIsLive inActive inFuture inInherited = true ↔
      inActive = true ∧ (inFuture = true ∨ inInherited = true) := by
  cases inActive <;> cases inFuture <;> cases inInherited <;> simp [seedIsLive]

/-- 定理 2（complete finite domain）：死绑定与存活标记在 active 集上构成精确互斥划分。 -/
theorem dead_and_live_partition_active (inActive inLive : Bool) :
    (isDeadAfterClosure inActive inLive = true → inActive = true ∧ inLive = false) ∧
    (inActive = true → (inLive = true ∨ isDeadAfterClosure inActive inLive = true)) ∧
    ¬(inLive = true ∧ isDeadAfterClosure inActive inLive = true) := by
  cases inActive <;> cases inLive <;> simp [isDeadAfterClosure]

/-- 定理 3（complete finite domain）：父绑定扩展门精确防止重复入队并保持 active 封闭性。 -/
theorem shouldPropagateParentLive_exact (parentInActive parentAlreadyLive : Bool) :
    shouldPropagateParentLive parentInActive parentAlreadyLive = true ↔
      parentInActive = true ∧ parentAlreadyLive = false := by
  cases parentInActive <;> cases parentAlreadyLive <;> simp [shouldPropagateParentLive]

/-- 定理 4（complete finite domain）：直线表达式分析严格排斥全部三类短路/条件二元运算符。 -/
theorem supportedBinaryOp_excludes_shortCircuit (op : BinaryOpKind) :
    isSupportedStraightLineBinaryOp op = false ↔
      (op = .logicalAnd ∨ op = .logicalOr ∨ op = .elvis) := by
  cases op <;> simp [isSupportedStraightLineBinaryOp]

/-- 定理 5（unbounded）：无命名范围循环时，对任意语句编号均记录未来使用集合。 -/
theorem recordAfterStatement_none_always_true (stmt : Nat) :
    shouldRecordAfterStatement none stmt = true := by
  rfl

/-- 定理 6（unbounded）：存在命名范围循环时，仅在精确匹配 `lastRead` 语句时记录。 -/
theorem recordAfterStatement_some_iff_eq (lastRead stmt : Nat) :
    shouldRecordAfterStatement (some lastRead) stmt = true ↔ stmt = lastRead := by
  simp [shouldRecordAfterStatement]

end F6BorrowLastUse
