namespace F6FinalAdmission

inductive OwnershipEntryIdentity where
  | valid
  | mismatchedNameSource
  | mismatchedTypedSource
  | mismatchedAnalysisIdentity
  deriving DecidableEq, Repr

def completeFileIdentityValid (s1 s2 s3 s4 : Bool) : Bool :=
  s1 && s2 && s3 && s4

def hasBlockingError : List Bool → Bool
  | [] => false
  | b :: rest => b || hasBlockingError rest

def classifyOwnershipEntryIdentity (nameOk typedOk compatOk : Bool) : OwnershipEntryIdentity :=
  if !nameOk then .mismatchedNameSource
  else if !typedOk then .mismatchedTypedSource
  else if !compatOk then .mismatchedAnalysisIdentity
  else .valid

/-- 定理 1（complete finite domain）：单文件最终类型准入身份门为真当且仅当全部 4 项条件成立。 -/
theorem completeFileIdentityValid_exact (s1 s2 s3 s4 : Bool) :
    completeFileIdentityValid s1 s2 s3 s4 = true ↔
      s1 = true ∧ s2 = true ∧ s3 = true ∧ s4 = true := by
  cases s1 <;> cases s2 <;> cases s3 <;> cases s4 <;> simp [completeFileIdentityValid]

/-- 定理 2（unbounded）：对任意长度诊断列表，`hasBlockingError` 为真当且仅当存在 `true` 元素。 -/
theorem hasBlockingError_iff_mem_true (xs : List Bool) :
    hasBlockingError xs = true ↔ true ∈ xs := by
  induction xs with
  | nil => simp [hasBlockingError]
  | cons b rest ih =>
    cases b <;> simp [hasBlockingError, ih]

/-- 定理 3（unbounded）：`hasBlockingError` 在任意列表拼接上满足布尔或同态律。 -/
theorem hasBlockingError_append (xs ys : List Bool) :
    hasBlockingError (xs ++ ys) = (hasBlockingError xs || hasBlockingError ys) := by
  induction xs with
  | nil => simp [hasBlockingError]
  | cons b rest ih =>
    cases b <;> simp [hasBlockingError, ih]

/-- 定理 4（complete finite domain）：名称源码失配具有最高优先级，与后两项无关。 -/
theorem ownershipEntryIdentity_nameMismatch_precedence (typedOk compatOk : Bool) :
    classifyOwnershipEntryIdentity false typedOk compatOk = .mismatchedNameSource := by
  rfl

/-- 定理 5（complete finite domain）：仅当全部 3 项条件均成立时返回 `valid`。 -/
theorem ownershipEntryIdentity_valid_iff_all_three (nameOk typedOk compatOk : Bool) :
    classifyOwnershipEntryIdentity nameOk typedOk compatOk = .valid ↔
      nameOk = true ∧ typedOk = true ∧ compatOk = true := by
  cases nameOk <;> cases typedOk <;> cases compatOk <;> simp [classifyOwnershipEntryIdentity]

/-- 定理 6（complete finite domain）：类型源码失配严格优先于分析身份不兼容。 -/
theorem ownershipEntryIdentity_typedMismatch_precedence (compatOk : Bool) :
    classifyOwnershipEntryIdentity true false compatOk = .mismatchedTypedSource := by
  rfl

end F6FinalAdmission
