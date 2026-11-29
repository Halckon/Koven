namespace F6ExtensionBinding

inductive TextExtensionKind where
  | byteLength
  | toBytes
  | sliceBytes
  | checkedPlus
  deriving DecidableEq, Repr

inductive TextSignatureType where
  | int
  | string
  | bytes
  | nullableString
  | textResult
  | other
  deriving DecidableEq, Repr

def canBindRangeExtension (authorized isBorrow isReceiver elemOk spansOk : Bool) : Bool :=
  authorized && isBorrow && isReceiver && elemOk && spansOk

def canBindTextExtension (authorized spanOk : Bool) : Bool :=
  authorized && spanOk

def textExtensionSignatureMatches (kind : TextExtensionKind)
    (params : List TextSignatureType) (result : TextSignatureType) : Bool :=
  match kind with
  | .byteLength => params.isEmpty && (result == .int)
  | .toBytes => params.isEmpty && (result == .bytes)
  | .sliceBytes => (params == [.int, .int]) && (result == .textResult)
  | .checkedPlus => (params == [.string]) && (result == .nullableString)

/-- 定理 1（complete finite domain）：范围扩展绑定成功当且仅当全部 5 项条件成立。 -/
theorem canBindRangeExtension_exact (a b r e s : Bool) :
    canBindRangeExtension a b r e s = true ↔
      a = true ∧ b = true ∧ r = true ∧ e = true ∧ s = true := by
  cases a <;> cases b <;> cases r <;> cases e <;> cases s <;> simp [canBindRangeExtension]

/-- 定理 2（complete finite domain）：未授权时范围扩展与文本扩展均恒拒绝。 -/
theorem unauthorized_always_rejects (b r e s ts : Bool) :
    canBindRangeExtension false b r e s = false ∧
    canBindTextExtension false ts = false := by
  simp [canBindRangeExtension, canBindTextExtension]

/-- 定理 3（complete finite domain）：文本扩展绑定成功当且仅当已授权且来源一致。 -/
theorem canBindTextExtension_exact (a s : Bool) :
    canBindTextExtension a s = true ↔ a = true ∧ s = true := by
  cases a <;> cases s <;> simp [canBindTextExtension]

/-- 定理 4（unbounded）：任意参数列表下，返回类型为 `other` 时绝不匹配任何标准文本扩展签名。 -/
theorem textExtensionSignature_rejects_other_result (kind : TextExtensionKind)
    (params : List TextSignatureType) :
    textExtensionSignatureMatches kind params .other = false := by
  cases kind <;> simp [textExtensionSignatureMatches]

/-- 定理 5（unbounded）：任意长度 ≥ 3 的参数列表绝不匹配任何标准文本扩展签名。 -/
theorem textExtensionSignature_rejects_arity_ge_3 (kind : TextExtensionKind)
    (t1 t2 t3 : TextSignatureType) (rest : List TextSignatureType) (result : TextSignatureType) :
    textExtensionSignatureMatches kind (t1 :: t2 :: t3 :: rest) result = false := by
  cases kind <;> simp [textExtensionSignatureMatches]

/-- 定理 6（complete finite domain）：四类标准文本扩展的返回类型两两互斥。 -/
theorem textExtensionSignature_distinct_results (k1 k2 : TextExtensionKind)
    (p1 p2 : List TextSignatureType) (r : TextSignatureType)
    (h1 : textExtensionSignatureMatches k1 p1 r = true)
    (h2 : textExtensionSignatureMatches k2 p2 r = true) :
    k1 = k2 := by
  cases k1 <;> cases k2 <;> cases r <;> simp [textExtensionSignatureMatches] at h1 h2 ⊢

end F6ExtensionBinding
