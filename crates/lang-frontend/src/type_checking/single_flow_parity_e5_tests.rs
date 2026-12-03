//! Crate-internal Single-oracle parity checks for E5 control-flow batches (SPEC-0392 §647+).

use crate::{
    lexer::lex,
    name_resolution::resolve_names,
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_types, standard_environments},
};

fn single_diagnostic_codes(text: &str) -> Vec<String> {
    let mut sources = SourceMap::new();
    let source = sources
        .add_source("single_parity_e5.ko", text)
        .expect("source");
    let lexed = lex(&sources, source).expect("lex");
    let parsed = parse_file(&sources, &lexed).expect("parse");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let (name_env, type_env) = standard_environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("resolve");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let typed = check_types(&sources, &parsed, &resolution, &type_env).expect("check_types");
    typed
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.code().to_string())
        .collect()
}

#[test]
fn type_test_lhs_non_short_circuit_when_group_null_and_map_for_parity() {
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
    assert!(single_diagnostic_codes(ok).is_empty());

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
    assert_eq!(
        single_diagnostic_codes(neg),
        ["L0106", "L0084", "L0084", "L0106", "L0084", "L0088"]
    );
}

#[test]
fn grouped_null_comparison_and_loop_prescan_dead_writes_parity() {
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
    assert!(single_diagnostic_codes(ok).is_empty());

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
    assert_eq!(single_diagnostic_codes(neg), ["L0084", "L0084", "L0084"]);
}
