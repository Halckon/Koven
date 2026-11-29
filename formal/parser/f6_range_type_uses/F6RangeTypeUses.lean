namespace F6RangeTypeUses

inductive ParamMode where
  | implicitBorrow
  | explicitBorrow
  | own
  | inout
  deriving DecidableEq, Repr

inductive VarKind where
  | val
  | var
  | borrowVal
  deriving DecidableEq, Repr

def isForbiddenParamMode : ParamMode → Bool
  | .own => true
  | .inout => true
  | .implicitBorrow => false
  | .explicitBorrow => false

def rangeParamForbidden (mode : ParamMode) (hasRange : Bool) : Bool :=
  isForbiddenParamMode mode && hasRange

def rangeLocalRequiresBorrowVal (kind : VarKind) (tyHas initHas : Bool) : Bool :=
  (kind != .borrowVal) && (tyHas || initHas)

def rangeConstantForbidden (tyHas initHas : Bool) : Bool :=
  tyHas || initHas

def rangeExplicitResultMissingSource (hasSource retHasRange : Bool) : Bool :=
  !hasSource && retHasRange

/-- 定理 1（complete finite domain）：隐式或显式 `borrow` 参数恒被允许，与参数是否含 range 无关。 -/
theorem rangeParam_borrow_always_allowed (hasRange : Bool) :
    rangeParamForbidden .implicitBorrow hasRange = false ∧
    rangeParamForbidden .explicitBorrow hasRange = false := by
  cases hasRange <;> simp [rangeParamForbidden, isForbiddenParamMode]

/-- 定理 2（complete finite domain）：参数被拒当且仅当模式为 `own`/`inout` 且类型含 range。 -/
theorem rangeParam_own_inout_exact (mode : ParamMode) (hasRange : Bool) :
    rangeParamForbidden mode hasRange = true ↔
      (mode = .own ∨ mode = .inout) ∧ hasRange = true := by
  cases mode <;> cases hasRange <;> simp [rangeParamForbidden, isForbiddenParamMode]

/-- 定理 3（complete finite domain）：`borrow val` 局部变量恒不触发局部逃逸报错。 -/
theorem rangeLocal_borrowVal_always_allowed (tyHas initHas : Bool) :
    rangeLocalRequiresBorrowVal .borrowVal tyHas initHas = false := by
  cases tyHas <;> cases initHas <;> rfl

/-- 定理 4（complete finite domain）：非 `borrow val` 局部变量被拒当且仅当标注或初值含 range。 -/
theorem rangeLocal_nonBorrowVal_exact (kind : VarKind) (tyHas initHas : Bool) :
    rangeLocalRequiresBorrowVal kind tyHas initHas = true ↔
      kind ≠ .borrowVal ∧ (tyHas = true ∨ initHas = true) := by
  cases kind <;> cases tyHas <;> cases initHas <;> simp [rangeLocalRequiresBorrowVal]

/-- 定理 5（complete finite domain）：常量禁用门关于类型标注与初值查询对称且精确。 -/
theorem rangeConstant_comm_and_exact (tyHas initHas : Bool) :
    rangeConstantForbidden tyHas initHas = rangeConstantForbidden initHas tyHas ∧
    (rangeConstantForbidden tyHas initHas = true ↔ tyHas = true ∨ initHas = true) := by
  cases tyHas <;> cases initHas <;> simp [rangeConstantForbidden]

/-- 定理 6（complete finite domain）：显式函数返回缺失 `from` 来源当且仅当无 `result_source` 且返回类型含 range。 -/
theorem rangeExplicitResult_missingSource_exact (hasSource retHasRange : Bool) :
    rangeExplicitResultMissingSource hasSource retHasRange = true ↔
      hasSource = false ∧ retHasRange = true := by
  cases hasSource <;> cases retHasRange <;> simp [rangeExplicitResultMissingSource]

end F6RangeTypeUses
