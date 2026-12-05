namespace F6CliLinkerDriverArgs

def driverPath (isLinux : Bool) : String :=
  if isLinux then "/usr/bin/cc" else "/usr/bin/clang"

def needsLibm (isLinux : Bool) : Bool :=
  isLinux

def argCount (isLinux : Bool) : Nat :=
  if needsLibm isLinux then 4 else 3

theorem driver_linux_cc :
    driverPath true = "/usr/bin/cc" := by
  rfl

theorem driver_darwin_clang :
    driverPath false = "/usr/bin/clang" := by
  rfl

theorem driver_paths_distinct :
    driverPath true ≠ driverPath false := by
  decide

theorem argCount_linux_four :
    argCount true = 4 := by
  rfl

theorem argCount_darwin_three :
    argCount false = 3 := by
  rfl

theorem argCount_bounds (isLinux : Bool) :
    3 <= argCount isLinux ∧ argCount isLinux <= 4 := by
  cases isLinux <;> decide

end F6CliLinkerDriverArgs
