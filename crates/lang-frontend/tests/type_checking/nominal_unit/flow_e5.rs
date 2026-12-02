//! E5 控制流完成性传播与死操作数隔离的 Unit 双入口回归测试（SPEC-0392 §635+）。

use super::checked_entries;

#[test]
fn prefix_type_test_nothing_and_diverging_write_isolation_match_in_unit() {
    let ok = "class Boxed(val v: Int)
              fun fail(): Nothing = fail()
              fun pred(x: Int): Boolean = x > 0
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
               fun useInt(x: Int): Int = x
               fun clear(inout slot: Int?): Boolean {
                   slot = null
                   return true
               }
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
        assert_eq!(codes, ["L0085", "L0085", "L0106", "L0084", "L0084"]);
    }
}
