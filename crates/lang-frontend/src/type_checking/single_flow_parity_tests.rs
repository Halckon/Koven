//! Crate-internal Single-oracle parity checks for control-flow and contextual construction fixes.

use crate::{
    lexer::lex,
    name_resolution::resolve_names,
    parser::parse_file,
    source::SourceMap,
    type_checking::{check_types, standard_environments},
};

#[path = "single_flow_parity_e5_tests.rs"]
mod e5;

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
fn ownership_primitives_range_elvis_recovery_and_map_pending_parity() {
    let primitives_ok = "fun divergingReplace(): Int {
                             var a = 1
                             replace(&a, return 1)
                         }
                         fun deadBreakReplace(): Int {
                             val xs = arrayOf<Int>(1)
                             loop { replace(&xs[return 2], break) }
                         }
                         fun deadBreakSwap(): Int {
                             val xs = arrayOf<Int>(1, 2)
                             loop { swap(&xs[return 3], &xs[break]) }
                         }";
    assert!(single_diagnostic_codes(primitives_ok).is_empty());

    let primitives_bad = "fun reachableBreakReplace(): Int {
                              var a = 1
                              loop { replace(&a, break) }
                          }
                          fun reachableBreakSwap(): Int {
                              val xs = arrayOf<Int>(1, 2)
                              loop { swap(&xs[0], &xs[break]) }
                          }";
    assert_eq!(single_diagnostic_codes(primitives_bad), ["L0088", "L0088"]);

    let elvis_dead = "fun divergingNonNullableElvis(): Int {
                          loop { val x = (return 1) ?: break }
                      }";
    assert_eq!(single_diagnostic_codes(elvis_dead), ["L0085"]);

    let elvis_reachable = "fun completingNonNullableElvis(): Int {
                               loop { val x = 1 ?: break }
                           }";
    assert_eq!(single_diagnostic_codes(elvis_reachable), ["L0085", "L0088"]);

    let map_nested = "fun sink(a: Int?, b: Int): Int = b
                      fun deadBreakAfterMapGet(m: Map<Int, Int>): Int {
                          loop { val n = sink(m.get(return 1), break) }
                      }
                      fun reachableBreakAfterMapGet(m: Map<Int, Int>): Int {
                          loop { val n = sink(m.get(1), break) }
                      }";
    assert_eq!(single_diagnostic_codes(map_nested), ["L0088"]);

    let mut sources = SourceMap::new();
    let range_text = "fun take(v: View<Int>, x: Int): Int = x
                      fun divergingRange(source: List<Int>): Int {
                          borrow val v = rangeView(source, return 1, 2)
                      }
                      fun deadBreakInRange(source: List<Int>): Int {
                          loop { rangeView(source, return 1, break) }
                      }
                      fun deadBreakAfterRange(source: List<Int>): Int {
                          loop { val n = take(rangeView(source, return 1, 2), break) }
                      }
                      fun reachableBreakInRange(source: List<Int>): Int {
                          loop { rangeView(source, 0, break) }
                      }";
    let source = sources
        .add_source("single_range_parity.ko", range_text)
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
    let codes: Vec<_> = typed
        .diagnostics()
        .iter()
        .map(|d| d.code().to_string())
        .collect();
    assert_eq!(codes, ["L0088"]);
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
fn container_pending_failed_call_and_builtin_member_recovery_parity() {
    let container_ok = "fun takeList(xs: List<Int>, n: Int): Int = n
                        fun takeInt(a: Int, b: Int): Int = b
                        fun deadBreakAfterListForm(): Int {
                            loop { val n = takeList(listOf(return 1, 2), break) }
                        }
                        fun deadBreakAfterRemoveAt(xs: MutableList<Int>): Int {
                            loop { val n = takeInt(xs.removeAt(return 1), break) }
                        }
                        fun deadBreakAfterRequireValue(m: Map<Int, Int>): Int {
                            loop { val n = takeInt(m.requireValue(return 1), break) }
                        }";
    assert!(single_diagnostic_codes(container_ok).is_empty());

    let container_bad = "fun takeList(xs: List<Int>, n: Int): Int = n
                         fun reachableBreakAfterListForm(): Int {
                             loop { val n = takeList(listOf(1, 2), break) }
                         }";
    assert_eq!(single_diagnostic_codes(container_bad), ["L0088"]);

    let failed_call = "fun sink(a: Int, b: Int): Int = a + b
                       fun badArgWithReturn(): Int {
                           val n = sink(\"bad\", return 1)
                       }
                       fun badArgCompleting(): Int {
                           val n = sink(\"bad\", 1)
                       }";
    assert_eq!(
        single_diagnostic_codes(failed_call),
        ["L0084", "L0084", "L0088"]
    );

    let builtin_recovery = "fun makeStr(x: Int): String = \"ok\"
                            fun makeInt(x: Int): Int = x
                            fun deadBreakStringClone(): Int {
                                loop { val s = makeStr(return 1).clone(break) }
                            }
                            fun deadBreakIntToLong(): Int {
                                loop { val n = makeInt(return 1).toLong(break) }
                            }
                            fun reachableStringCloneBreak(): Int {
                                loop { val s = \"ok\".clone(break) }
                            }
                            fun reachableIntToLongBreak(): Int {
                                loop { val n = 1.toLong(break) }
                            }";
    assert_eq!(
        single_diagnostic_codes(builtin_recovery),
        ["L0121", "L0121", "L0121", "L0088", "L0121", "L0088"]
    );
}

#[test]
fn rc_share_map_consume_and_mutable_list_recovery_parity() {
    let dead = "fun makeRc(x: Int): Rc<Int> = Rc(x)
                fun makeMap(x: Int): MutableMap<Int, Int> = mutableMapOf<Int, Int>()
                fun makeList(x: Int): MutableList<Int> = mutableListOf<Int>()
                fun takeInt(a: Int, b: Int): Int = b
                fun deadRcShare(): Int { loop { val r = makeRc(return 1).share(break) } }
                fun deadMapConsume(): Int { loop { val m = makeMap(return 2).consume(break) } }
                fun deadListClear(): Int { loop { makeList(return 3).clear(break) } }
                fun deadAfterRemoveLast(): Int {
                    loop { val n = takeInt(makeList(return 4).removeLast(), break) }
                }";
    assert_eq!(single_diagnostic_codes(dead), ["L0121", "L0121", "L0121"]);

    let reachable = "fun reachableRcShare(r: Rc<Int>): Int { loop { val x = r.share(break) } }
                     fun reachableMapConsume(m: MutableMap<Int, Int>): Int { loop { val x = m.consume(break) } }
                     fun reachableListClear(xs: MutableList<Int>): Int { loop { xs.clear(break) } }";
    assert_eq!(
        single_diagnostic_codes(reachable),
        ["L0121", "L0088", "L0121", "L0088", "L0121", "L0088"]
    );
}

/// SPEC-0923：旧单文件入口与 compilation-unit 入口一致，解构 `Nothing` 源类型报 L0172，
/// 全分支 return 的普通局部初始化不报 L0088。
#[test]
fn single_entry_rejects_nothing_destructuring_and_accepts_terminating_initializers() {
    assert_eq!(
        single_diagnostic_codes(
            "fun f(flag: Boolean): Int {\n    val (a, b) = if (flag) return 1 else return 2\n}\n"
        ),
        ["L0172"]
    );
    assert!(
        single_diagnostic_codes(
            "fun f(flag: Boolean): Int { val result = if (flag) return 1 else return 2 }\n"
        )
        .is_empty()
    );
}

/// SPEC-0924：旧单文件入口对内建标量、可空与函数类型的解构同样报 L0172。
#[test]
fn single_entry_rejects_componentless_destructuring_sources() {
    assert_eq!(
        single_diagnostic_codes(
            "fun f(n: Int, s: String?, g: () -> Int) {\n    val (a, b) = n\n    val (c, d) = s\n    val (e, h) = g\n}\n"
        ),
        ["L0172", "L0172", "L0172"]
    );
}

#[test]
fn single_entry_rejects_map_named_or_inout_args_and_swap_temporary_field_receivers() {
    assert_eq!(
        single_diagnostic_codes(
            "fun f(): Int? { val m: MutableMap<String, Int> = mutableMapOf(); return m.get(key = \"a\") }\n"
        ),
        ["L0120"]
    );
    assert_eq!(
        single_diagnostic_codes(
            "fun f(): Unit { var k = \"a\"; var m: MutableMap<String, Int> = mutableMapOf(); m.put(&k, 1) }\n"
        ),
        ["L0122"]
    );
    assert_eq!(
        single_diagnostic_codes(
            "class Cell(var value: Int)\nfun mk(): Cell = Cell(1)\nfun f() { var x = 2; swap(&mk().value, &x); swap(&x, &mk().value) }\n"
        ),
        ["L0122", "L0122"]
    );
}
