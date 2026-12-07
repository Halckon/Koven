/-!
# F6 Codegen Closure Escape Gate — Machine-Checked Proofs (SPEC-0675)
-/

namespace F6CodegenClosureEscapeGate

def escapeWriteNextState (prev repl wholeRoot exactOwner : Bool) : Bool :=
  if wholeRoot && exactOwner then repl else prev || repl

def escapeResultState (typeMayContain proofKnown proofMayCapture : Bool) : Bool :=
  typeMayContain && (!proofKnown || proofMayCapture)

def mutatePlaceEscapes (isProjected valueMayCapture : Bool) : Bool :=
  isProjected && valueMayCapture

def entryPlaceIsProjected (hasIncoming selfOverlaps : Bool) : Bool :=
  !hasIncoming || !selfOverlaps

theorem escapeWrite_exact_wholeRoot_overwrites (prev repl : Bool) :
    escapeWriteNextState prev repl true true = repl := rfl

theorem escapeWrite_nonExact_monotone (repl wholeRoot : Bool) :
    escapeWriteNextState true repl wholeRoot false = true := by
  cases wholeRoot <;> cases repl <;> rfl

theorem escapeResult_cleanType_always_false (k v : Bool) :
    escapeResultState false k v = false := rfl

theorem escapeResult_unknownProof_equals_type (t v : Bool) :
    escapeResultState t false v = t := by
  cases t <;> rfl

theorem mutatePlaceEscapes_localRoot_false (v : Bool) :
    mutatePlaceEscapes false v = false := rfl

theorem entryPlaceProjected_noIncoming_true (s : Bool) :
    entryPlaceIsProjected false s = true := rfl

end F6CodegenClosureEscapeGate
