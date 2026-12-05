//! E5 控制流完成性传播与死操作数隔离的 Unit 双入口回归测试（SPEC-0392 §635+）。

use lang_frontend::{
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    type_checking::{CompilationUnitTypes, check_compilation_unit_types, standard_environments},
};

use super::checked_entries;

fn checked_standard_entries(text: &str) -> [CompilationUnitTypes; 2] {
    let (sources, file) = crate::parse(text);
    let (environment, types) = standard_environments();
    [false, true].map(|rooted| {
        let input = if rooted {
            SourceUnitInput::new("root", "types.ko", file.source_id(), &file)
        } else {
            SourceUnitInput::memory_document(file.source_id(), &file)
        };
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).expect("unit index");
        assert!(index.diagnostics().is_empty(), "{:?}", index.diagnostics());
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .expect("unit names");
        assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
        let names = names.validate().expect("valid unit names");
        check_compilation_unit_types(&sources, &inputs, &names, &types).expect("raw unit types")
    })
}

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

#[test]
fn callable_boundary_lambda_suppression_and_when_diverging_versions_match_in_unit() {
    let ok = "fun useInt(x: Int): Int = x
              enum class Maybe {
                  None,
                  Some(value: Int);

                  fun first(): Int {
                      if (this !is Some) {
                          return 0
                      }
                      return value
                  }
              }
              fun lambdaInUnreachablePathTracksLocalLoopBreak(input: Int?): Int {
                  if (false) {
                      val f = {
                          var x = input
                          if (x != null) {
                              while (true) {
                                  break
                              }
                              val y = useInt(x)
                          }
                          0
                      }
                  }
                  return 1
              }
              fun outerWhenKeepsNarrowingWhenInnerWhenArmDiverges(flag: Boolean, input: Int?): Int {
                  var x = input
                  return when (x) {
                      when (flag) {
                          true -> {
                              x = null
                              return 0
                          }
                          false -> 1
                      } -> 0
                      null -> 0
                      else -> useInt(x)
                  }
              }
              fun compositeAlwaysTrueIfInPendingFlow(flag: Boolean, input: Int?): Int {
                  var x = input
                  if (x != null) {
                      val cond = flag && if (flag || true) {
                          return useInt(x)
                      } else {
                          x = null
                          true
                      }
                      return useInt(x)
                  }
                  return 0
              }";
    let (_, _, entries) = checked_entries(ok);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }

    let neg = "fun useInt(x: Int): Int = x
               enum class Maybe {
                   None,
                   Some(value: Int);

                   fun first(): Int {
                       if (this !is Some) {
                           return 0
                       }
                       return value
                   }

                   fun second(): Int {
                       return value
                   }
               }
               fun outerWhenInvalidatesWhenInnerWhenArmCompletes(flag: Boolean, input: Int?): Int {
                   var x = input
                   return when (x) {
                       when (flag) {
                           true -> {
                               x = null
                               1
                           }
                           false -> 2
                       } -> 0
                       null -> 0
                       else -> useInt(x)
                   }
               }";
    let (_, _, entries) = checked_entries(neg);
    for (_, _, typed) in entries {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect();
        assert_eq!(codes, ["L0113", "L0084"]);
    }
}

#[test]
fn type_test_lhs_non_short_circuit_when_group_null_and_map_for_match_in_unit() {
    let ok = "fun pred(x: Int): Boolean = x > 0
              fun useInt(x: Int): Int = x
              fun makeMap(x: Int): Map<Int, Int> = mapOf<Int, Int>()
              fun andNonShortCircuitLhsKeepsRhsFalseNarrowing(flag: Boolean, x: Int?): Int {
                  if ((flag || pred(return 0)) && x == null) {
                      return 1
                  } else {
                      return useInt(x)
                  }
              }
              fun andNonShortCircuitLhsWithoutElseKeepsNarrowing(flag: Boolean, x: Int?): Int {
                  if ((flag || pred(return 0)) && x == null) {
                      return 1
                  }
                  return useInt(x)
              }
              fun orNonShortCircuitLhsKeepsRhsTrueNarrowing(flag: Boolean, x: Int?): Int {
                  if ((flag && pred(return 0)) || x != null) {
                      return useInt(x)
                  } else {
                      return 1
                  }
              }
              fun combinedDivergingLhsAndRhsKeepsBothNarrowings(x: Int?, y: Int?): Int {
                  if (((x == null) && pred(return 0)) || y != null) {
                      return useInt(x) + useInt(y)
                  } else {
                      return 1
                  }
              }
              fun whenGroupedNullNarrowsElse(x: Int?): Int = when (x) {
                  (null) -> 0
                  else -> useInt(x)
              }
              fun mapForDivergingSourceDeadBreak(): Int {
                  loop {
                      for ((k, v) in makeMap(return 1)) {
                          break
                      }
                      break
                  }
              }";
    for typed in checked_standard_entries(ok) {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }

    let neg = "class Boxed(val v: Int)
               fun pred(x: Int): Boolean = x > 0
               fun useInt(x: Int): Int = x
               fun invalidTypeTestDoesNotCascadeMismatch(x: Int): Int {
                   if (x is Boxed) {
                       val y: Int = x
                       return y
                   }
                   return 0
               }
               fun andShortCircuitableLhsStillNeedsNullCheck(flag: Boolean, x: Int?): Int {
                   if ((flag || pred(1)) && x == null) {
                       return 1
                   } else {
                       return useInt(x)
                   }
               }
               fun orShortCircuitableLhsStillNeedsNullCheck(flag: Boolean, x: Int?): Int {
                   if ((flag && pred(1)) || x != null) {
                       return useInt(x)
                   } else {
                       return 1
                   }
               }
               fun invalidWhenTypeTestDoesNotNarrow(x: Int?): Int = when (x) {
                   is Boxed -> useInt(x)
                   else -> 0
               }
               fun mapForCompletingSourceBreak(m: Map<Int, Int>): Int {
                   loop {
                       for ((k, v) in m) {
                           break
                       }
                       break
                   }
               }";
    for typed in checked_standard_entries(neg) {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect();
        assert_eq!(
            codes,
            ["L0106", "L0084", "L0084", "L0106", "L0084", "L0088"]
        );
    }
}

#[test]
fn grouped_null_comparison_and_loop_prescan_dead_writes_match_in_unit() {
    let ok = "fun pred(x: Int): Boolean = x > 0
              fun useInt(x: Int): Int = x
              fun makeNullable(x: Int): Int? = x
              fun clear(inout slot: Int?): Boolean {
                  slot = null
                  return true
              }
              fun clearInt(inout slot: Int?): Int {
                  slot = null
                  return 1
              }
              fun groupedNullNotEqualNarrows(x: Int?): Int {
                  if (x != (null)) {
                      return useInt(x)
                  }
                  return 0
              }
              fun groupedNullLeftEqualNarrowsElse(x: Int?): Int {
                  if ((null) == x) {
                      return 0
                  } else {
                      return useInt(x)
                  }
              }
              fun whileDeadAfterEagerBinaryKeepsNarrowing(flag: Boolean, input: Int?): Int {
                  var x = input
                  if (x != null) {
                      while (flag) {
                          val b = (return x) == 0
                          x = null
                      }
                      return useInt(x)
                  }
                  return 0
              }
              fun whileDeadAfterRequiredLogicalRhsKeepsNarrowing(flag: Boolean, input: Int?): Int {
                  var x = input
                  if (x != null) {
                      while (flag) {
                          val b = (flag || true) && pred(return x)
                          x = null
                      }
                      return useInt(x)
                  }
                  return 0
              }
              fun whileDeadAfterIndexAndCastKeepsNarrowing(
                  flag: Boolean,
                  xs: List<Int>,
                  input: Int?
              ): Int {
                  var x = input
                  if (x != null) {
                      while (flag) {
                          val v = xs[return x]
                          x = null
                      }
                      while (flag) {
                          val n = (return x) as Int
                          x = null
                      }
                      return useInt(x)
                  }
                  return 0
              }
              fun whileDivergingAssignmentAndIndexWriteKeepNarrowing(
                  flag: Boolean,
                  arr: Array<Int>,
                  input: Int?
              ): Int {
                  var x = input
                  if (x != null) {
                      while (flag) {
                          x = (return x)
                      }
                      while (flag) {
                          arr[return x] = clearInt(&x)
                      }
                      return useInt(x)
                  }
                  return 0
              }
              fun whileDivergingShortCircuitLhsIsolatesDeadRhs(flag: Boolean, input: Int?): Int {
                  var x = input
                  if (x != null) {
                      while (flag) {
                          val b = pred(return x) && clear(&x)
                      }
                      while (flag) {
                          val v = makeNullable(return x) ?: clearInt(&x)
                      }
                      return useInt(x)
                  }
                  return 0
              }";
    for typed in checked_standard_entries(ok) {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }

    let neg = "fun useInt(x: Int): Int = x
               fun clear(inout slot: Int?): Boolean {
                   slot = null
                   return true
               }
               fun groupedNullEqualDoesNotNarrowThen(x: Int?): Int {
                   if (x == (null)) {
                       return useInt(x)
                   }
                   return 0
               }
               fun whileCompletingAssignmentInvalidates(flag: Boolean, input: Int?): Int {
                   var x = input
                   if (x != null) {
                       while (flag) {
                           x = null
                       }
                       return useInt(x)
                   }
                   return 0
               }
               fun whileCompletingLogicalLhsInvalidatesViaRhs(flag: Boolean, input: Int?): Int {
                   var x = input
                   if (x != null) {
                       while (flag) {
                           val b = flag && clear(&x)
                       }
                       return useInt(x)
                   }
                   return 0
               }";
    for typed in checked_standard_entries(neg) {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect();
        assert_eq!(codes, ["L0084", "L0084", "L0084"]);
    }
}
