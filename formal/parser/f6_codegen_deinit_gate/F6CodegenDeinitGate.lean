namespace F6CodegenDeinitGate

def checkDeinitSig (isHeap recvShared : Bool) (retCount : Nat) (neverRet : Bool) : Bool :=
  isHeap && recvShared && (retCount == 0) && (!neverRet)

def checkDeinitContract (isHeap recvShared : Bool) (retCount : Nat)
    (neverRet entryParamOk : Bool) : Bool :=
  checkDeinitSig isHeap recvShared retCount neverRet && entryParamOk

theorem deinitContract_iff_all_five (isHeap recvShared : Bool) (retCount : Nat)
    (neverRet entryParamOk : Bool) :
    checkDeinitContract isHeap recvShared retCount neverRet entryParamOk = true ↔
      isHeap = true ∧ recvShared = true ∧ retCount = 0 ∧ neverRet = false ∧ entryParamOk = true := by
  simp [checkDeinitContract, checkDeinitSig, Bool.and_eq_true, and_assoc]

theorem deinitContract_nonHeap_false (recvShared : Bool) (retCount : Nat)
    (neverRet entryParamOk : Bool) :
    checkDeinitContract false recvShared retCount neverRet entryParamOk = false := by
  simp [checkDeinitContract, checkDeinitSig]

theorem deinitContract_nonShared_false (isHeap : Bool) (retCount : Nat)
    (neverRet entryParamOk : Bool) :
    checkDeinitContract isHeap false retCount neverRet entryParamOk = false := by
  simp [checkDeinitContract, checkDeinitSig]

theorem deinitContract_nonEmptyReturn_false (isHeap recvShared : Bool) (retCount : Nat)
    (neverRet entryParamOk : Bool) (h : retCount > 0) :
    checkDeinitContract isHeap recvShared retCount neverRet entryParamOk = false := by
  have hne : (retCount == 0) = false := beq_false_of_ne (Nat.ne_of_gt h)
  simp [checkDeinitContract, checkDeinitSig, hne]

theorem deinitContract_neverReturns_false (isHeap recvShared : Bool) (retCount : Nat)
    (entryParamOk : Bool) :
    checkDeinitContract isHeap recvShared retCount true entryParamOk = false := by
  simp [checkDeinitContract, checkDeinitSig]

theorem deinitContract_paramMismatch_false (isHeap recvShared : Bool) (retCount : Nat)
    (neverRet : Bool) :
    checkDeinitContract isHeap recvShared retCount neverRet false = false := by
  simp [checkDeinitContract]

end F6CodegenDeinitGate
