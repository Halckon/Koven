//! Crate-internal Single-oracle parity checks for control-flow and contextual construction fixes.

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
        .add_source("single_parity.ko", text)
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
fn box_rc_empty_branch_reports_mismatch_without_panicking() {
    let text = "value class Boxed(val v: Int)
                fun boxEmptyIf(flag: Boolean): Box<Boxed> =
                    Box(if (flag) {} else { Boxed(1) })
                fun rcEmptyIf(flag: Boolean): Rc<Int> =
                    Rc(if (flag) {} else { 1 })";
    assert_eq!(single_diagnostic_codes(text), ["L0084", "L0084"]);
}

#[test]
fn when_diverging_alternative_and_boolean_subject_edges_suppress_dead_breaks() {
    let text = "fun pred(x: Int): Boolean = x > 0
                fun whenDivergingAlt(flag: Boolean): Int {
                    when (flag) {
                        pred(return 7), true -> 3
                    }
                }
                fun whenBooleanSubjectDeadBreak(flag: Boolean): Int {
                    loop {
                        when (flag && pred(return 1)) {
                            true -> break
                            false -> return 2
                        }
                    }
                }";
    assert!(single_diagnostic_codes(text).is_empty());
}

#[test]
fn overload_generic_call_and_construction_isolate_dead_breaks() {
    let text = "class P<T>(val tag: T, val a: Int, val b: Int)
                fun id(x: Int): Int = x
                fun sink(a: Int, b: Int): Int = a + b
                fun sink(a: Int, b: String): Int = a
                fun <T> wrap(tag: T, a: Int, b: Int): Int = a
                fun overloadDeadBreak(): Int {
                    loop {
                        val x = sink(return 1, id(break))
                    }
                }
                fun genericCallDeadBreak(): Int {
                    loop {
                        val x = wrap(1, return 1, id(break))
                    }
                }
                fun genericConstructionDeadBreak(): Int {
                    loop {
                        val p = P(1, return 1, id(break))
                    }
                }";
    assert!(single_diagnostic_codes(text).is_empty());
}

#[test]
fn if_while_nested_short_circuit_and_unreachable_assignment_narrowing_match() {
    let text = "fun pred(x: Int): Boolean = x > 0
                fun ifAndDeadBreak(flag: Boolean): Int {
                    loop {
                        if (flag && ((return 7) == 0)) { break }
                    }
                }
                fun whileOrDeadBreak(flag: Boolean): Int {
                    loop {
                        while (flag || ((return 7) == 0)) {}
                        break
                    }
                }
                fun nestedShortCircuitAndDeadBreak(flag: Boolean): Int {
                    loop {
                        val b = (flag && pred(return 1)) && pred(break)
                    }
                }
                fun nestedShortCircuitOrDeadBreak(flag: Boolean): Int {
                    loop {
                        val b = (flag || pred(return 1)) || pred(break)
                    }
                }
                fun unreachableIfAssignKeepsNarrowing(input: Int?, flag: Boolean): Int {
                    var x = input
                    val y = x ?: return 0
                    if (flag && pred(return 1)) {
                        x = null
                    }
                    return x
                }";
    assert!(single_diagnostic_codes(text).is_empty());
}

#[test]
fn reachable_breaks_and_completing_branches_still_report_missing_return() {
    let text = "fun ifAndReachableElseBreak(flag: Boolean): Int {
                    loop {
                        if (flag && ((return 7) == 0)) { 0 } else { break }
                    }
                }
                fun whileOrReachableBodyBreak(flag: Boolean): Int {
                    loop {
                        while (flag || ((return 7) == 0)) { break }
                        break
                    }
                }
                fun completingWhenArm(flag: Boolean): Int {
                    when (flag) {
                        true -> return 1
                        false -> 2
                    }
                }";
    assert_eq!(single_diagnostic_codes(text), ["L0088", "L0088", "L0088"]);
}

#[test]
fn elvis_and_container_method_control_flow_parity() {
    let ok = "fun fail(): Nothing = fail()
              fun makeMap(x: Int): MutableMap<Int, Int> = mutableMapOf<Int, Int>()
              fun makeList(x: Int): MutableList<Int> = mutableListOf<Int>()
              fun earlyReturn(x: Int?): Int {
                  val y = x ?: return 0
                  return x + y
              }
              fun nothingFallback(x: Int?): Int {
                  val y = x ?: fail()
                  return x + y
              }
              fun deadBreakInMapPut(m: MutableMap<Int, Int>): Int {
                  loop { m.put(return 1, break) }
              }
              fun deadBreakInMapReceiverGet(): Int {
                  loop { val v = makeMap(return 2).get(break) }
              }
              fun deadBreakInListReceiverAdd(): Int {
                  loop { makeList(return 3).add(break) }
              }";
    assert!(single_diagnostic_codes(ok).is_empty());

    let bad = "fun completingFallback(x: Int?): Int {
                   val y = x ?: 0
                   return x
               }
               fun reachableBreakInMapPut(m: MutableMap<Int, Int>): Int {
                   loop { m.put(1, break) }
               }
               fun reachableBreakInListInsertAt(xs: MutableList<Int>): Int {
                   loop { xs.insertAt(0, break) }
               }";
    assert_eq!(single_diagnostic_codes(bad), ["L0084", "L0088", "L0088"]);
}

#[test]
fn map_require_with_and_failed_construction_parity() {
    let ok = "fun makeMap(x: Int): MutableMap<Int, Int> = mutableMapOf<Int, Int>()
              fun makeHandler(x: Int): (borrow Int) -> Unit = { v -> }
              fun requireDeadBreak(): Int {
                  loop {
                      val v = makeMap(return 1).requireValue(break)
                  }
              }
              fun withValueReceiverDeadBreak(): Int {
                  loop {
                      val ok = makeMap(return 2).withValue(break, { v -> })
                  }
              }
              fun withValueKeyDeadBreak(m: Map<Int, Int>): Int {
                  loop {
                      val ok = m.withValue(return 3, makeHandler(break))
                  }
              }
              fun withValueReachableKeyBreak(m: Map<Int, Int>): Int {
                  loop {
                      val ok = m.withValue(break, { v -> })
                  }
              }";
    assert_eq!(single_diagnostic_codes(ok), ["L0088"]);

    let failed_constructions = "class P(val a: Int, val b: Int)
                                fun invalidListDoesNotCascadeMissingReturn(): Int {
                                    val xs: List<Int> = listOf(1, \"bad\", return 0)
                                }
                                fun invalidArrayDoesNotCascadeMissingReturn(): Int {
                                    val arr: Array<Int> = Array<Int>(return 0, \"bad\")
                                }
                                fun invalidNominalDoesNotCascadeMissingReturn(): Int {
                                    val p = P(\"bad\", return 0)
                                }";
    assert_eq!(
        single_diagnostic_codes(failed_constructions),
        ["L0084", "L0084", "L0084"]
    );
}

#[test]
fn contextual_box_rc_loop_construction_and_assignment_parity() {
    let text = "enum class Maybe { Some(v: Int), None }
                fun contextualBox(): Box<Maybe> = Box(Maybe.None)
                fun contextualNullableRc(): Rc<Maybe>? = Rc(Maybe.None)
                fun spinNothing(): Nothing { loop {} }
                fun spinContinue(): Int { loop { continue } }
                fun listDiverging(): Int {
                    val xs: List<Int> = listOf(1, return 0)
                }
                fun interpAndIndexAssign(): Int {
                    val s = \"head ${return 1}\"
                }
                fun deadBreakInIndexAssign(): Int {
                    val xs: Array<Int> = Array<Int>(1, { i -> i })
                    loop { xs[return 2] = break }
                }
                fun deadBreakInListConstruction(): Int {
                    loop { val xs: List<Int> = listOf(return 3, break) }
                }";
    assert!(single_diagnostic_codes(text).is_empty());
}

#[test]
fn construction_recovery_bottom_non_null_assert_and_text_primitive_recovery_parity() {
    let ok = "value class Point(val x: Int)
              fun takePoint(p: Point, n: Int): Int = n
              fun takeInt(a: Int, b: Int): Int = b
              fun deadBreakAfterNominal(): Int {
                  loop { val n = takePoint(Point(return 1), break) }
              }
              fun deadBreakAfterBottomAssert(): Int {
                  val x: Nothing? = null
                  loop { val n = takeInt(x!!, break) }
              }
              fun bottomAssertDiverges(): Int {
                  val x: Nothing? = null
                  val v = x!!
              }";
    assert!(single_diagnostic_codes(ok).is_empty());

    let recovery = "fun invalidBoxDiverging(): Int {
                        val b = Box(return 1)
                    }
                    fun invalidRcDiverging(): Int {
                        val r = Rc(return 2)
                    }
                    fun invalidBoxCompleting(): Int {
                        val b = Box(1)
                    }";
    assert_eq!(
        single_diagnostic_codes(recovery),
        ["L0117", "L0125", "L0117", "L0088"]
    );

    let mut sources = SourceMap::new();
    let text_prim = "fun deadBreakArity(): Int {
                         loop { val n = textByteLength(return 1, break) }
                     }
                     fun deadBreakTypeArgs(): Int {
                         loop { val n = textByteLength<Int>(return 2) }
                     }
                     fun reachableBreakArity(): Int {
                         loop { val n = textByteLength(\"ok\", break) }
                     }";
    let source = sources
        .add_source("single_text_prim.ko", text_prim)
        .expect("source");
    let lexed = lex(&sources, source).expect("lex");
    let parsed = parse_file(&sources, &lexed).expect("parse");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let (name_env, mut type_env) = standard_environments();
    type_env
        .authorize_text_source(&sources, source)
        .expect("authorize");
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("resolve");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let typed = check_types(&sources, &parsed, &resolution, &type_env).expect("check_types");
    let codes: Vec<_> = typed
        .diagnostics()
        .iter()
        .map(|d| d.code().to_string())
        .collect();
    assert_eq!(codes, ["L0121", "L0091", "L0121", "L0088"]);
}

#[test]
fn failed_calls_constructions_and_map_factory_recovery_parity() {
    let diverging = "value class Point(val x: Int)
                     fun one(a: Int): Int = a
                     fun over(a: Int, b: Int): Int = a + b
                     fun over(a: String, b: String): Int = 0
                     fun <T> id(x: T): T = x
                     fun badCallee(): Int {
                         val x = 1
                         x(return 1)
                     }
                     fun badArity(): Int {
                         one(return 1, 2)
                     }
                     fun badOverload(): Int {
                         over(return 1, true)
                     }
                     fun badGenericArity(): Int {
                         id<Int, Int>(return 1)
                     }
                     fun badCtorTarget(): Int {
                         Int(return 1)
                     }
                     fun badCtorArity(): Int {
                         Point(return 1, 2)
                     }
                     fun badMapArgs(): Int {
                         val m = mapOf<Int, Int>(return 1)
                     }";
    let diag_codes = single_diagnostic_codes(diverging);
    assert!(
        !diag_codes.iter().any(|c| c == "L0088"),
        "diverging error recovery must not cascade L0088: {diag_codes:?}"
    );
    assert_eq!(diag_codes.len(), 7, "{diag_codes:?}");

    let completing = "value class Point(val x: Int)
                      fun one(a: Int): Int = a
                      fun badArityCompleting(): Int {
                          one(1, 2)
                      }
                      fun badCtorArityCompleting(): Int {
                          Point(1, 2)
                      }
                      fun badMapArgsCompleting(): Int {
                          val m = mapOf<Int, Int>(1)
                      }";
    assert_eq!(
        single_diagnostic_codes(completing),
        ["L0121", "L0088", "L0121", "L0088", "L0121", "L0088"]
    );
}

#[test]
fn box_rc_map_method_and_container_construction_recovery_parity() {
    let diverging = "fun makeMap(x: Int): MutableMap<Int, Int> = mutableMapOf<Int, Int>()
                     fun makeRo(x: Int): Map<Int, Int> = mapOf<Int, Int>()
                     fun boxDeadBreak(): Int {
                         loop { val b = Box(return 1, break) }
                     }
                     fun rcBadTypeArgs(): Int {
                         val r = Rc<Int, Int>(return 2)
                     }
                     fun mapDeadGetArity(): Int {
                         loop { val v = makeMap(return 3).get(break, 2) }
                     }
                     fun mapDeadReadOnlyPut(): Int {
                         loop { makeRo(return 4).put(break, 1) }
                     }
                     fun mapDeadTypeArgs(): Int {
                         loop { val v = makeMap(return 5).get<Int>(break) }
                     }
                     fun mapDeadRequireArity(): Int {
                         loop { val v = makeMap(return 6).requireValue(break, 1) }
                     }
                     fun mapDeadWithArity(): Int {
                         loop { val ok = makeMap(return 7).withValue(break) }
                     }
                     fun listDeadBreak(): Int {
                         loop { val xs = listOf<Int, Int>(return 8, break) }
                     }
                     fun mutableListDeadBreak(): Int {
                         loop { val xs = MutableList<Int>(return 9, break) }
                     }";
    let diag_codes = single_diagnostic_codes(diverging);
    assert!(
        !diag_codes.iter().any(|c| c == "L0088"),
        "diverging recovery must not cascade L0088: {diag_codes:?}"
    );
    assert_eq!(diag_codes.len(), 9, "{diag_codes:?}");

    let completing = "fun boxBadArityCompleting(): Int {
                          val b = Box(1, 2)
                      }
                      fun mapReachableGetArityBreak(m: Map<Int, Int>): Int {
                          loop { val v = m.get(1, break) }
                      }
                      fun mutableListReachableBreak(): Int {
                          loop { val xs = MutableList<Int>(1, break) }
                      }";
    let comp_codes = single_diagnostic_codes(completing);
    assert_eq!(
        comp_codes.iter().filter(|c| c.as_str() == "L0088").count(),
        3,
        "{comp_codes:?}"
    );
}

#[test]
fn range_view_ownership_primitives_consume_and_mutable_list_recovery_parity() {
    let diverging = "fun makeMap(x: Int): MutableMap<Int, Int> = mutableMapOf<Int, Int>()
                     fun makeRo(x: Int): Map<Int, Int> = mapOf<Int, Int>()
                     fun makeList(x: Int): MutableList<Int> = mutableListOf<Int>()
                     fun makeRoList(x: Int): List<Int> = listOf<Int>()
                     fun replaceNormalDiv(): Int {
                         var x = 1
                         replace(&x, return 1)
                     }
                     fun replaceBadModeDiv(): Int {
                         var x = 1
                         replace(x, return 2)
                     }
                     fun swapBadArityDiv(): Int {
                         swap(return 3)
                     }
                     fun replaceDeadBreak(): Int {
                         loop { replace(return 4, break, 0) }
                     }
                     fun deadConsumeRo(): Int {
                         loop { val m = makeRo(return 5).consume(break) }
                     }
                     fun deadConsumeArity(): Int {
                         loop { val m = makeMap(return 6).consume(break) }
                     }
                     fun deadAddRo(): Int {
                         loop { makeRoList(return 7).add(break) }
                     }
                     fun deadAddArity(): Int {
                         loop { makeList(return 8).add(break, 2) }
                     }
                     fun deadRemoveLastArity(): Int {
                         loop { val x = makeList(return 9).removeLast(break) }
                     }";
    let diag_codes = single_diagnostic_codes(diverging);
    assert!(
        !diag_codes.iter().any(|c| c == "L0088"),
        "diverging primitive/consume/MutableList must not cascade L0088: {diag_codes:?}"
    );

    let completing = "fun replaceBadArityCompleting(): Int {
                          replace(1)
                      }
                      fun reachableConsumeBreak(m: MutableMap<Int, Int>): Int {
                          loop { val r = m.consume(break) }
                      }
                      fun reachableAddArityBreak(xs: MutableList<Int>): Int {
                          loop { xs.add(1, break) }
                      }";
    let comp_codes = single_diagnostic_codes(completing);
    assert_eq!(
        comp_codes.iter().filter(|c| c.as_str() == "L0088").count(),
        3,
        "{comp_codes:?}"
    );

    let mut sources = SourceMap::new();
    let range_text = "fun rangeNormalDiv(xs: List<Int>): Int {
                          val v = rangeView(xs, return 1, 2)
                      }
                      fun rangeBadArityDiv(): Int {
                          val v = rangeView(return 2)
                      }
                      fun rangeBadSourceDiv(): Int {
                          val v = rangeView(return 3, 0, 1)
                      }
                      fun rangeDeadBreak(): Int {
                          loop { val v = rangeView(return 4, break) }
                      }
                      fun rangeBadArityCompleting(): Int {
                          val v = rangeView(1)
                      }
                      fun rangeReachableBreak(): Int {
                          loop { val v = rangeView(1, break) }
                      }";
    let source = sources
        .add_source("single_range_recovery.ko", range_text)
        .expect("source");
    let lexed = lex(&sources, source).expect("lex");
    let parsed = parse_file(&sources, &lexed).expect("parse");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let (name_env, mut type_env) = standard_environments();
    type_env
        .authorize_range_source(&sources, source)
        .expect("authorize");
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("resolve");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let typed = check_types(&sources, &parsed, &resolution, &type_env).expect("check_types");
    let range_codes: Vec<_> = typed
        .diagnostics()
        .iter()
        .map(|d| d.code().to_string())
        .collect();
    assert_eq!(
        range_codes.iter().filter(|c| c.as_str() == "L0088").count(),
        2,
        "{range_codes:?}"
    );
}

#[test]
fn for_nothing_source_and_mismatched_lambda_boundary_parity() {
    let ok = "class Boxed(val v: Int)
              fun pendingWrappedOperands(c: Boolean): Int {
                  val a = (if (if (c) { true } else { return 1 }) { return 2 } else { Boxed(1) }).v
                  val b = (if (if (c) { true } else { return 3 }) { return 4 } else { 1 }) as Int
                  val d = (if (if (c) { true } else { return 5 }) { return 6 } else { Boxed(1) }) is Boxed
                  return a + b + (if (d) { 1 } else { 0 })
              }";
    assert!(single_diagnostic_codes(ok).is_empty());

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
    assert_eq!(
        single_diagnostic_codes(neg),
        [
            "L0159", "L0159", "L0159", "L0084", "L0084", "L0142", "L0088"
        ]
    );
}

#[test]
fn composite_boolean_required_rhs_and_diverging_value_branch_join_parity() {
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
    assert!(single_diagnostic_codes(ok).is_empty());

    let neg = "fun pred(x: Int): Boolean = x > 0
               fun makeInt(x: Int): Int = x
               fun optionalRhsStillNeedsReturn(flag: Boolean): Int {
                   val b = (flag || false) && pred(return 1)
               }
               fun ifCompletingIntMismatch(flag: Boolean): String {
                   val s = if (flag) { makeInt(1) } else { \"ok\" }
                   return s
               }";
    assert_eq!(single_diagnostic_codes(neg), ["L0088", "L0089"]);
}

#[test]
fn prefix_type_test_nothing_and_diverging_write_isolation_parity() {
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
    assert!(single_diagnostic_codes(ok).is_empty());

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
    assert_eq!(
        single_diagnostic_codes(neg),
        [
            "L0085", "L0085", "L0085", "L0085", "L0085", "L0106", "L0106", "L0085", "L0085",
            "L0106", "L0084", "L0084"
        ]
    );
}

#[test]
fn binary_range_and_when_nothing_operands_parity() {
    let ok = "fun fail(): Nothing = fail()
              fun equalityLeftNothing(x: Int): Boolean = (return true) == x
              fun equalityRightFail(x: Int): Boolean = x != fail()
              fun equalityNullRightNothing(x: Int?): Boolean = x == fail()
              fun whenSubjectEqualityNothing(x: Int): Int = when (x) {
                  fail() -> 1
                  else -> 2
              }";
    assert!(single_diagnostic_codes(ok).is_empty());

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
    assert_eq!(
        single_diagnostic_codes(neg),
        [
            "L0085", "L0085", "L0085", "L0085", "L0085", "L0085", "L0085", "L0085", "L0085",
            "L0085", "L0107", "L0107", "L0106", "L0085", "L0085", "L0085", "L0085", "L0107",
            "L0106"
        ]
    );
}

#[test]
fn dead_write_scan_and_diverging_rhs_condition_narrowing_parity() {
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
    assert!(single_diagnostic_codes(ok).is_empty());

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
    assert_eq!(single_diagnostic_codes(neg), ["L0084", "L0084"]);
}

#[test]
fn callable_boundary_lambda_suppression_and_when_diverging_versions_parity() {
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
    assert!(single_diagnostic_codes(ok).is_empty());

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
    assert_eq!(single_diagnostic_codes(neg), ["L0113", "L0084"]);
}
