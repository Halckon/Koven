//! E5 控制流完成性传播与死操作数隔离的 Unit 双入口回归测试（SPEC-0392 §635+）。

use super::checked_entries;

#[test]
fn prefix_type_test_nothing_and_diverging_write_isolation_match_in_unit() {
    let ok = "fun fail(): Nothing = fail()
              fun pred(x: Int): Boolean = x > 0
              fun useInt(x: Int): Int = x
              fun clear(inout slot: Int?): Boolean {
                  slot = null
                  return true
              }
              fun divergingLogicalLhsIsolatesDeadRhsWrite(input: Int?): Int {
                  var x = input
                  if (x != null) {
                      val b = pred(return x) && clear(&x)
                      return useInt(x)
                  }
                  return 0
              }
              fun divergingLogicalOrLhsIsolatesDeadRhsWrite(input: Int?): Int {
                  var x = input
                  if (x != null) {
                      val b = pred(return x) || clear(&x)
                      return useInt(x)
                  }
                  return 0
              }
              fun divergingAssignmentKeepsNarrowing(input: Int?): Int {
                  var x = input
                  if (x != null) {
                      x = (return x)
                      return useInt(x)
                  }
                  return 0
              }
              fun nothingAssignmentKeepsNarrowing(input: Int?): Int {
                  var x = input
                  if (x != null) {
                      x = fail()
                      return useInt(x)
                  }
                  return 0
              }";
    let (_, _, entries) = checked_entries(ok);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }

    let neg = "class Boxed(val v: Int)
               fun fail(): Nothing = fail()
               fun useInt(x: Int): Int = x
               fun clear(inout slot: Int?): Boolean {
                   slot = null
                   return true
               }
               fun prefixNotReturn(): Int { val b = !(return 1) }
               fun prefixMinusReturn(): Int { val n = -(return 2) }
               fun prefixPlusReturn(): Int { val n = +(return 3) }
               fun prefixNotNothing(): Int { val b = !fail() }
               fun prefixMinusLoop(flag: Boolean): Int { val n = -(if (flag) { loop {} } else { return 0 }) }
               fun typeTestReturn(): Int { val b = (return 4) is Boxed }
               fun typeTestNotNothing(): Int { val b = fail() !is Boxed }
               fun badPrefixNot(): Boolean = !1
               fun badPrefixMinus(): Int = -\"bad\"
               fun badTypeTest(): Boolean = 1 is Boxed
               fun reachableLogicalRhsInvalidates(flag: Boolean, input: Int?): Int {
                   var x = input
                   if (x != null) {
                       val b = flag && clear(&x)
                       return useInt(x)
                   }
                   return 0
               }
               fun reachableAssignmentInvalidates(input: Int?): Int {
                   var x = input
                   if (x != null) {
                       x = null
                       return useInt(x)
                   }
                   return 0
               }";
    let (_, _, entries) = checked_entries(neg);
    for (_, _, typed) in entries {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect();
        assert_eq!(
            codes,
            [
                "L0085", "L0085", "L0085", "L0085", "L0085", "L0106", "L0106", "L0085", "L0085",
                "L0106", "L0084", "L0084"
            ]
        );
    }
}

#[test]
fn binary_range_and_when_nothing_operands_match_in_unit() {
    let ok = "fun fail(): Nothing = fail()
              fun equalityLeftNothing(x: Int): Boolean = (return true) == x
              fun equalityRightFail(x: Int): Boolean = x != fail()
              fun equalityNullRightNothing(x: Int?): Boolean = x == fail()
              fun whenSubjectEqualityNothing(x: Int): Int = when (x) {
                  fail() -> 1
                  else -> 2
              }";
    let (_, _, entries) = checked_entries(ok);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }

    let neg = "class Boxed(val v: Int)
               fun fail(): Nothing = fail()
               fun logicalLeftNothing(flag: Boolean): Int { val b = (return 1) && flag }
               fun logicalRightNothing(flag: Boolean): Int {
                   val b = (flag || true) && (return 2)
               }
               fun logicalOrFail(flag: Boolean): Int {
                   val b = (flag && false) || fail()
               }
               fun arithmeticNothing(): Int { val n = (return 1) + 2 }
               fun arithmeticRightNothing(): Int { val n = 1 - (return 2) }
               fun bitwiseNothing(): Int { val n = (return 1) and 3 }
               fun compareNothing(): Int { val b = (return 1) < 2 }
               fun rangeLeftNothing(): Int { val r = (return 1)..5 }
               fun rangeRightNothing(): Int { val r = 1..<fail() }
               fun rangeContainsNothing(): Int { val b = (return 1) in 1..5 }
               fun whenSubjectlessNothing(): Int = when {
                   (return 1) -> 2
                   else -> 3
               }
               fun whenSubjectlessFail(): Int = when {
                   fail() -> 2
                   else -> 3
               }
               fun whenDivergingSubjectTypeTest(): Int = when (return 1) {
                   is Boxed -> 2
                   else -> 3
               }
               fun badLogicalWithNothing(): Int {
                   val b = 1 && (return 1)
                   return 0
               }
               fun badAddBoolNothing(): Int { val n = true + (return 1) }
               fun badSubStringNothing(): Int { val n = \"a\" - (return 1) }
               fun badRangeStringNothing(): Int { val r = \"a\"..(return 1) }
               fun badWhenSubjectlessInt(): Int = when {
                   1 -> 2
                   else -> 3
               }
               fun badWhenIntTypeTest(): Int = when (1) {
                   is Boxed -> 2
                   else -> 3
               }";
    let (_, _, entries) = checked_entries(neg);
    for (_, _, typed) in entries {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect();
        assert_eq!(
            codes,
            [
                "L0085", "L0085", "L0085", "L0085", "L0085", "L0085", "L0085", "L0085", "L0085",
                "L0085", "L0107", "L0107", "L0106", "L0085", "L0085", "L0085", "L0085", "L0107",
                "L0106"
            ]
        );
    }
}

#[test]
fn dead_write_scan_and_diverging_rhs_condition_narrowing_match_in_unit() {
    let ok = "fun pred(x: Int): Boolean = x > 0
              fun useInt(x: Int): Int = x
              fun clearInt(inout slot: Int?): Int {
                  slot = null
                  return 1
              }
              fun deadBinaryRhsWriteKeepsNarrowing(flag: Boolean, input: Int?): Int {
                  var x = input
                  if (x != null) {
                      if (flag && ((return x) == clearInt(&x))) {
                          return 0
                      }
                      return useInt(x)
                  }
                  return 0
              }
              fun deadBlockTailWriteKeepsNarrowing(flag: Boolean, input: Int?): Int {
                  var x = input
                  if (x != null) {
                      val cond = flag && if (true) {
                          return x
                          clearInt(&x)
                          true
                      } else {
                          false
                      }
                      return useInt(x)
                  }
                  return 0
              }
              fun deadForBodyWriteKeepsNarrowing(flag: Boolean, input: Int?): Int {
                  var x = input
                  if (x != null) {
                      val cond = flag && if (true) {
                          for (i in 1..3) {
                              return x
                              clearInt(&x)
                          }
                          true
                      } else {
                          false
                      }
                      return useInt(x)
                  }
                  return 0
              }
              fun andDivergingRhsKeepsFalseBypassNarrowing(x: Int?): Int {
                  if (x == null && pred(return 0)) {
                      return 1
                  } else {
                      return useInt(x)
                  }
              }
              fun andDivergingRhsWithoutElseKeepsNarrowing(x: Int?): Int {
                  if (x == null && pred(return 0)) {
                      return 1
                  }
                  return useInt(x)
              }
              fun orDivergingRhsKeepsTrueBypassNarrowing(x: Int?): Int {
                  if (x != null || pred(return 0)) {
                      return useInt(x)
                  } else {
                      return 1
                  }
              }";
    let (_, _, entries) = checked_entries(ok);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }

    let neg = "fun pred(x: Int): Boolean = x > 0
               fun useInt(x: Int): Int = x
               fun andCompletingRhsStillNeedsNullCheck(x: Int?): Int {
                   if (x == null && pred(1)) {
                       return 1
                   } else {
                       return useInt(x)
                   }
               }
               fun orCompletingRhsStillNeedsNullCheck(x: Int?): Int {
                   if (x != null || pred(1)) {
                       return useInt(x)
                   } else {
                       return 1
                   }
               }";
    let (_, _, entries) = checked_entries(neg);
    for (_, _, typed) in entries {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect();
        assert_eq!(codes, ["L0084", "L0084"]);
    }
}

#[test]
fn pending_unary_postfix_for_nothing_and_mismatched_lambda_boundary_match_in_unit() {
    let ok = "class Boxed(val v: Int)
              fun pendingWrappedOperands(c: Boolean): Int {
                  val a = (if (if (c) { true } else { return 1 }) { return 2 } else { Boxed(1) }).v
                  val b = (if (if (c) { true } else { return 3 }) { return 4 } else { 1 }) as Int
                  val d = (if (if (c) { true } else { return 5 }) { return 6 } else { Boxed(1) }) is Boxed
                  return a + b + (if (d) { 1 } else { 0 })
              }";
    let (_, _, entries) = checked_entries(ok);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }

    let neg = "fun fail(): Nothing = fail()
               fun forReturnSource(): Int {
                   for (x in (return 1)) { val y = x }
               }
               fun forNothingSource(): Int {
                   for (x in fail()) { val y = x }
               }
               fun forDeadBreak(): Int {
                   loop {
                       for (x in (return 1)) { break }
                       break
                   }
               }
               fun take(f: () -> Int): Int = f()
               fun badReturnInMismatchedLambda(): Int = take({ x -> return 1 })
               fun badBreakInMismatchedLambda(): Int {
                   loop {
                       take({ x -> break })
                   }
                   return 0
               }
               fun reachableForBreak(): Int {
                   loop {
                       for (x in 1..3) {
                           val y = x
                       }
                       break
                   }
               }";
    let (_, _, entries) = checked_entries(neg);
    for (_, _, typed) in entries {
        assert_eq!(
            crate::codes(typed.diagnostics()),
            [
                "L0159", "L0159", "L0159", "L0084", "L0084", "L0142", "L0088"
            ]
        );
    }
}

#[test]
fn composite_boolean_required_rhs_and_diverging_value_branch_join_match_in_unit() {
    let ok = "fun pred(x: Int): Boolean = x > 0
              fun makeInt(x: Int): Int = x
              fun alwaysTrueAndReturn(flag: Boolean): Int {
                  val b = (flag || true) && pred(return 1)
              }
              fun alwaysFalseOrReturn(flag: Boolean): Int {
                  val b = (flag && false) || pred(return 2)
              }
              fun negatedFalseAndReturn(flag: Boolean): Int {
                  val b = !(flag && false) && pred(return 3)
              }
              fun ifDivergingCallJoinsString(flag: Boolean): String =
                  if (flag) { makeInt(return \"early\") } else { \"ok\" }
              fun ifInfiniteLoopJoinsString(flag: Boolean): String =
                  if (flag) { loop {} } else { \"ok\" }
              fun whenDivergingCallJoinsString(flag: Boolean): String = when (flag) {
                  true -> makeInt(return \"early\")
                  false -> \"ok\"
              }";
    let (_, _, entries) = checked_entries(ok);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }

    let neg = "fun pred(x: Int): Boolean = x > 0
               fun makeInt(x: Int): Int = x
               fun optionalRhsStillNeedsReturn(flag: Boolean): Int {
                   val b = (flag || false) && pred(return 1)
               }
               fun ifCompletingIntMismatch(flag: Boolean): String {
                   val s = if (flag) { makeInt(1) } else { \"ok\" }
                   return s
               }";
    let (_, _, entries) = checked_entries(neg);
    for (_, _, typed) in entries {
        assert_eq!(crate::codes(typed.diagnostics()), ["L0088", "L0089"]);
    }
}
