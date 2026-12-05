namespace F6CliProjectKoGuard

def entersDiscovery (isKo parentInsideRoot : Bool) : Bool :=
  isKo && parentInsideRoot

def isKoExt (s : String) : Bool :=
  s == "ko"

theorem koGuard_iff (isKo parentInsideRoot : Bool) :
    entersDiscovery isKo parentInsideRoot = true ↔ isKo = true ∧ parentInsideRoot = true := by
  cases isKo <;> cases parentInsideRoot <;> simp [entersDiscovery]

theorem koGuard_non_ko_false (parentInsideRoot : Bool) :
    entersDiscovery false parentInsideRoot = false := by
  rfl

theorem koGuard_outside_root_false (isKo : Bool) :
    entersDiscovery isKo false = false := by
  cases isKo <;> rfl

theorem koGuard_both_true :
    entersDiscovery true true = true := by
  rfl

theorem isKoExt_ko_true :
    isKoExt "ko" = true := by
  rfl

theorem isKoExt_empty_false :
    isKoExt "" = false := by
  rfl

end F6CliProjectKoGuard
