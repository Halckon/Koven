/-
  F6 第五十片：`type_checking/constant_graph` Kosaraju SCC 循环过滤与自环检测形式化模型。
  对应生产内核：`crates/lang-frontend/src/type_checking/constant_graph_kernel.rs`
-/

namespace F6ConstantGraph

def hasSelfLoop (root : Nat) : List Nat → Bool
  | [] => false
  | s :: rest => if s == root then true else hasSelfLoop root rest

def shouldEmitSccComponent (includeAcyclic : Bool) (componentLen : Nat) (selfLoop : Bool) : Bool :=
  includeAcyclic || decide (1 < componentLen) || selfLoop

def needsSelfLoopCheck (includeAcyclic : Bool) (componentLen : Nat) : Bool :=
  !includeAcyclic && decide (componentLen ≤ 1)

/-- 1. 无界定理：对任意节点编号 `root : Nat` 与任意长度邻接表 `succs : List Nat`，
    `hasSelfLoop root succs = true` 当且仅当 `root ∈ succs`。 -/
theorem hasSelfLoop_iff_mem (root : Nat) (succs : List Nat) :
    hasSelfLoop root succs = true ↔ root ∈ succs := by
  induction succs with
  | nil => simp [hasSelfLoop]
  | cons s rest ih =>
    by_cases h : s = root
    · subst h; simp [hasSelfLoop]
    · have hne : (s == root) = false := beq_false_of_ne h
      simp [hasSelfLoop, hne, ih, Ne.symm h]

/-- 2. 无界定理：对任意两段后继列表 `xs, ys : List Nat`，`hasSelfLoop` 满足拼接同态律。 -/
theorem hasSelfLoop_append (root : Nat) (xs ys : List Nat) :
    hasSelfLoop root (xs ++ ys) = (hasSelfLoop root xs || hasSelfLoop root ys) := by
  induction xs with
  | nil => simp [hasSelfLoop]
  | cons s rest ih =>
    by_cases h : s = root
    · subst h; simp [hasSelfLoop]
    · have hne : (s == root) = false := beq_false_of_ne h
      simp [hasSelfLoop, hne, ih]

/-- 3. 无界定理：对任意分量大小 `len : Nat`，当无需自环检测（短路触发）时，输出恒为 `true` 与 `selfLoop` 无关。 -/
theorem shortCircuit_implies_emit_true (includeAcyclic : Bool) (len : Nat) (selfLoop : Bool)
    (hskip : needsSelfLoopCheck includeAcyclic len = false) :
    shouldEmitSccComponent includeAcyclic len selfLoop = true := by
  cases includeAcyclic
  · simp only [needsSelfLoopCheck, Bool.not_false, Bool.true_and, decide_eq_false_iff_not,
      Nat.not_le] at hskip
    simp [shouldEmitSccComponent, hskip]
  · simp [shouldEmitSccComponent]

/-- 4. 无界定理：对任意 `len : Nat` 与 `selfLoop : Bool`，`includeAcyclic = true` 严格包含全部循环分量。 -/
theorem emit_monotone_in_includeAcyclic (len : Nat) (selfLoop : Bool) :
    shouldEmitSccComponent false len selfLoop = true →
    shouldEmitSccComponent true len selfLoop = true := by
  intro _
  simp [shouldEmitSccComponent]

/-- 5. 无界定理：任意大小 `len ≥ 2` 的 SCC 恒作为循环分量输出，无论是否含自环。 -/
theorem multiNode_component_always_cyclic (len : Nat) (hge : 2 ≤ len) (selfLoop : Bool) :
    shouldEmitSccComponent false len selfLoop = true := by
  have hgt : 1 < len := Nat.lt_of_lt_of_le (by decide) hge
  simp [shouldEmitSccComponent, hgt]

/-- 6. 完整有限域定理：单节点分量（`len = 1`）在仅循环模式下输出当且仅当存在自环。 -/
theorem singleton_component_cyclic_iff_selfLoop (selfLoop : Bool) :
    shouldEmitSccComponent false 1 selfLoop = selfLoop := by
  cases selfLoop <;> decide

end F6ConstantGraph
