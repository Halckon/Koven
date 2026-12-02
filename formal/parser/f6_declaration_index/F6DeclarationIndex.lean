namespace F6DeclarationIndex

inductive SigEndSource where
  | absent
  | equalsStart (pos : Nat)
  | block (id : Nat)
  deriving DecidableEq, Repr

inductive FuncForm where
  | implicitUnitAbsent
  | implicitUnitBlock (id : Nat)
  | explicit (body : SigEndSource)
  deriving DecidableEq, Repr

def sigEndSource : FuncForm → SigEndSource
  | .implicitUnitAbsent => .absent
  | .implicitUnitBlock id => .block id
  | .explicit body => body

def resolveSigEnd (src : SigEndSource) (nodeEnd : Nat) (blockStart : Nat → Option Nat) :
    Option Nat :=
  match src with
  | .absent => some nodeEnd
  | .equalsStart pos => some pos
  | .block id => blockStart id

def shouldExportOrdinary (hasPresentName hasExtReceiver : Bool) : Bool :=
  hasPresentName && !hasExtReceiver

/-- 定理 1（complete finite domain）：省略返回标注且无体时投影为 `.absent`。 -/
theorem formBody_implicitAbsent_is_absent :
    sigEndSource .implicitUnitAbsent = .absent := by
  rfl

/-- 定理 2（unbounded）：省略返回标注的块体精确保留块 ID。 -/
theorem formBody_implicitBlock_is_block (id : Nat) :
    sigEndSource (.implicitUnitBlock id) = .block id := by
  rfl

/-- 定理 3（unbounded）：显式返回形态原样保留其体来源。 -/
theorem formBody_explicit_preserves_body (body : SigEndSource) :
    sigEndSource (.explicit body) = body := by
  rfl

/-- 定理 4（unbounded）：无体与表达式体恒返回 `nodeEnd` / `pos`，与 `blockStart` 无关。 -/
theorem signatureEnd_absent_and_expr_exact
    (nodeEnd pos : Nat) (blockStart : Nat → Option Nat) :
    resolveSigEnd .absent nodeEnd blockStart = some nodeEnd ∧
    resolveSigEnd (.equalsStart pos) nodeEnd blockStart = some pos := by
  simp [resolveSigEnd]

/-- 定理 5（unbounded）：块体恒委托 `blockStart id`，与 `nodeEnd` 无关。 -/
theorem signatureEnd_block_uses_blockStart
    (id nodeEnd : Nat) (blockStart : Nat → Option Nat) :
    resolveSigEnd (.block id) nodeEnd blockStart = blockStart id := by
  rfl

/-- 定理 6（complete finite domain）：顶层普通函数导出当且仅当名称真实存在且无扩展接收者。 -/
theorem exportOrdinaryFunction_exact (hasName hasExt : Bool) :
    shouldExportOrdinary hasName hasExt = true ↔ hasName = true ∧ hasExt = false := by
  cases hasName <;> cases hasExt <;> simp [shouldExportOrdinary]

end F6DeclarationIndex
