//! 原 nullable adaptation、bare case 与 expected construction 消费者。
use super::super::codes;
use super::checked_entries;
use lang_frontend::type_checking::UnitConstructionTarget;

#[test]
fn nominal_box_and_rc_values_adapt_to_their_nullable_types() {
    let text = "class Node {}\n\
                value class Token(val item: Int)\n\
                fun accepted(): Unit {\n\
                    val node: Node? = Node()\n\
                    val boxed: Box<Token>? = Box(Token(1))\n\
                    val owner: Rc<Int>? = Rc(2)\n\
                }";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 4);
    }
}

#[test]
fn bare_enum_cases_publish_zero_operand_construction_facts() {
    let text = "enum class Flag { On, Off }
                enum class Maybe<T> { Some(item: T), None }
                fun flag(): Flag = Flag.On
                fun none(): Maybe<Int> = Maybe.None";
    let (_, _, entries) = checked_entries(text);
    for (source, names, typed) in entries {
        let [local_names] = names.names().source_units() else {
            panic!("one original source");
        };
        assert_eq!(local_names.source_unit(), source);

        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 2);
        assert_eq!(typed.constructions()[0].arguments(), []);
        assert_eq!(typed.constructions()[1].arguments(), []);
        let UnitConstructionTarget::EnumCase(target) = typed.constructions()[0].target() else {
            panic!("first construction must retain the first source enum case");
        };
        assert_eq!(target.source_unit(), source);
        assert_eq!(
            target.symbol(),
            local_names.resolution().enum_cases()[0].value_symbol()
        );
        assert_eq!(
            typed.constructions()[1].instance().type_arguments().len(),
            1
        );
        assert!(typed.calls().is_empty());
    }
}

#[test]
fn generic_bare_enum_case_requires_an_independent_expected_root() {
    let text = "enum class Maybe<T> { Some(item: T), None }
                fun invalid(): Unit { val result = Maybe.None }";
    let (sources, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0144"]);
        assert_eq!(
            sources
                .slice(typed.diagnostics()[0].primary_span())
                .expect("constructor span"),
            "None"
        );
        assert!(typed.constructions().is_empty());
    }
}

#[test]
fn expected_result_and_intrinsic_box_complete_construction_instances() {
    let text = "class Marker<T> {}
                value class Point(val x: Int)
                fun marker(): Marker<Int> = Marker()
                fun boxed(): Box<Point> = Box(Point(1))
                fun explicit(): Box<Point> = Box<Point>(Point(2))";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 5);
        assert!(matches!(
            typed.constructions()[2].target(),
            UnitConstructionTarget::IntrinsicBox
        ));
        assert!(typed.calls().is_empty());
    }
}

#[test]
fn nullable_expected_types_drive_constructors_containers_and_integer_literals_in_both_unit_entries()
{
    let text = "enum class Maybe<T> { Some(item: T), None }
                class Marker<T> {}
                fun bareEnum(): Maybe<Int>? = Maybe.None
                fun branchEnum(flag: Boolean): Maybe<Int>? = if (flag) null else Maybe.None
                fun emptyCtor(): Marker<Int>? = Marker()
                fun emptyList(): List<Int>? = listOf()
                fun emptyArray(): Array<Int>? = arrayOf()
                fun contextualBytes(): List<Byte>? = listOf(1)
                fun signedByte(): Byte? = 1
                fun minByte(): Byte? = -128
                fun unsignedByte(): UByte? = 255u";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 3);
        assert_eq!(typed.container_constructions().len(), 3);
        assert!(typed.validate().is_ok());
    }
}

#[test]
fn nullable_expected_integer_overflow_still_reports_range_error_in_both_unit_entries() {
    let text = "fun overflow(): Byte? = 128";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0090"]);
    }
}

#[test]
fn expected_type_seeds_generic_constructor_arguments_in_both_unit_entries() {
    let text = "enum class Maybe<T> { Some(item: T), None }
                value class Holder<T>(val item: T)
                fun someList(): Maybe<List<Int>> = Maybe.Some(listOf())
                fun someNull(): Maybe<Int?> = Maybe.Some(null)
                fun someByte(): Maybe<Byte> = Maybe.Some(1)
                fun nullableSomeList(): Maybe<List<Int>?>? = Maybe.Some(listOf())
                fun holderList(): Holder<List<Int>> = Holder(listOf())
                fun holderNull(): Holder<Int?> = Holder(null)
                fun holderByte(): Holder<Byte> = Holder(1)";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 7);
        assert_eq!(typed.container_constructions().len(), 3);
        assert!(typed.validate().is_ok());
    }
}

#[test]
fn expected_type_seeded_generic_constructor_rejects_bad_arguments_in_both_unit_entries() {
    let text = "value class Holder<T>(val item: T)
                fun wrongType(): Holder<Int> = Holder(\"hi\")
                fun overflowByte(): Holder<Byte> = Holder(128)";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0084", "L0090"]);
    }
}

#[test]
fn nested_same_nominal_generics_pass_layout_and_capability_checks_in_both_unit_entries() {
    let text = "enum class Maybe<T> { Some(item: T), None }
                value class Holder<T>(val item: T)
                value class PairOfMaybe(val x: Maybe<Maybe<Int>>)
                value class CopyOnly<T: Copyable>(val item: T)
                value class SendOnly<T: Transferable>(val item: T)
                class Node<T>(val next: Node<T>?, val item: T)
                fun pair(): PairOfMaybe = PairOfMaybe(Maybe.Some(Maybe.None))
                fun copyMaybe(): CopyOnly<Maybe<Maybe<Int>>> = CopyOnly(Maybe.Some(Maybe.Some(1)))
                fun copyHolder(): CopyOnly<Holder<Holder<Int>>> = CopyOnly(Holder(Holder(1)))
                fun sendMaybe(x: SendOnly<Maybe<Maybe<Int>>>): SendOnly<Maybe<Maybe<Int>>> = x
                fun sendNode(x: SendOnly<Node<Node<Int>>>): SendOnly<Node<Node<Int>>> = x";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
}

#[test]
fn nested_same_nominal_generics_still_reject_invalid_bounds_and_cycles_in_both_unit_entries() {
    let text = "enum class Maybe<T> { Some(item: T), None }
                value class Wrap<T>(val item: T)
                value class Bad(val w: Wrap<Wrap<Bad>>)
                value class CopyOnly<T: Copyable>(val item: T)
                class Node<T>(val next: Node<T>?, val item: T)
                fun <T: Transferable> send(x: T) {}
                fun badCopy(x: CopyOnly<Maybe<Maybe<String>>>) {}
                fun badSendMaybe(v: Maybe<Maybe<Rc<Int>>>) { send(v) }
                fun badSendNode(v: Node<Node<Rc<Int>>>) { send(v) }";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(
            codes(typed.diagnostics()),
            ["L0116", "L0115", "L0141", "L0141"]
        );
    }
}

#[test]
fn expected_type_seeds_intrinsic_box_and_rc_constructions_in_both_unit_entries() {
    let text = "enum class Maybe<T> { Some(item: T), None }
                value class Holder<T>(val item: T)
                fun boxNone(): Box<Maybe<Int>> = Box(Maybe.None)
                fun nullableBoxNone(): Box<Maybe<Int>>? = Box(Maybe.None)
                fun boxHolderByte(): Box<Holder<Byte>> = Box(Holder(1))
                fun rcEmptyList(): Rc<List<Int>> = Rc(listOf())
                fun rcNull(): Rc<Int?> = Rc(null)
                fun rcByte(): Rc<Byte> = Rc(1)
                fun nullableRcByte(): Rc<Byte>? = Rc(1)";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 10);
        assert_eq!(typed.container_constructions().len(), 1);
        assert!(typed.validate().is_ok());
    }
}

#[test]
fn expected_type_seeded_intrinsic_rc_rejects_bad_arguments_in_both_unit_entries() {
    let text = "fun wrongType(): Rc<Int> = Rc(\"hi\")
                fun overflowByte(): Rc<Byte> = Rc(128)";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0084", "L0090"]);
    }
}

#[test]
fn diverging_arguments_propagate_completion_through_container_and_intrinsic_constructions_in_both_unit_entries()
 {
    let text = "value class Point(val x: Int)
                enum class Maybe<T> { Some(item: T), None }
                fun listDiv(): Int {
                    val xs: List<Int> = listOf(1, return 0)
                }
                fun arrayDiv(): Int {
                    val xs: Array<Int> = Array<Int>(return 0, { i -> i })
                }
                fun forListDiv(): Int {
                    for (item in listOf<Int>(return 1)) { val ignored = item }
                }
                fun nominalDiv(): Int {
                    val p = Point(return 2)
                }
                fun enumDiv(): Int {
                    val m: Maybe<Int> = Maybe.Some(return 3)
                }
                fun boxDiv(): Int {
                    val b: Box<Point> = Box(return 4)
                }
                fun rcDiv(): Int {
                    val r: Rc<Int> = Rc(return 5)
                }
                fun deadBreakInList(): Int {
                    loop {
                        val xs: List<Int> = listOf(return 6, break)
                    }
                }";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
}

#[test]
fn completing_container_and_intrinsic_constructions_still_report_missing_return_in_both_unit_entries()
 {
    let text = "fun listMissing(): Int {
                    val xs: List<Int> = listOf(1)
                }
                fun rcMissing(): Int {
                    val r: Rc<Int> = Rc(1)
                }";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0088", "L0088"]);
    }
}

#[test]
fn construction_pending_box_rc_recovery_and_bottom_non_null_assert_match_in_both_unit_entries() {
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
    let (_, _, entries) = checked_entries(ok);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }

    let box_rc_recovery = "fun invalidBoxDiverging(): Int {
                               val b = Box(return 1)
                           }
                           fun invalidRcDiverging(): Int {
                               val r = Rc(return 2)
                           }
                           fun invalidBoxCompleting(): Int {
                               val b = Box(1)
                           }";
    let (_, _, entries) = checked_entries(box_rc_recovery);
    for (_, _, typed) in entries {
        let diag_codes = codes(typed.diagnostics());
        assert_eq!(diag_codes, ["L0117", "L0125", "L0117", "L0088"]);
    }
}

#[test]
fn failed_calls_constructions_and_map_factory_propagate_completion_in_both_unit_entries() {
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
                     }";
    let (_, _, entries) = checked_entries(diverging);
    for (_, _, typed) in entries {
        let diag_codes = codes(typed.diagnostics());
        assert!(
            !diag_codes.iter().any(|c| c == "L0088"),
            "diverging error recovery must not cascade L0088: {diag_codes:?}"
        );
        assert_eq!(diag_codes.len(), 6, "{diag_codes:?}");
    }

    let completing = "value class Point(val x: Int)
                      fun one(a: Int): Int = a
                      fun badArityCompleting(): Int {
                          one(1, 2)
                      }
                      fun badCtorArityCompleting(): Int {
                          Point(1, 2)
                      }";
    let (_, _, entries) = checked_entries(completing);
    for (_, _, typed) in entries {
        assert_eq!(
            codes(typed.diagnostics()),
            ["L0121", "L0088", "L0121", "L0088"]
        );
    }
}

#[test]
fn intrinsic_and_container_construction_arity_recovery_propagates_completion_in_both_unit_entries()
{
    let diverging = "fun boxBadArity(): Int {
                         val b = Box(return 1, 2)
                     }
                     fun rcBadTypeArgs(): Int {
                         val r = Rc<Int, Int>(return 2)
                     }
                     fun boxDeadBreak(): Int {
                         loop { val b = Box(return 3, break) }
                     }
                     fun listBadTypeArgs(): Int {
                         val xs = listOf<Int, Int>(return 4)
                     }
                     fun arrayBadTypeArgs(): Int {
                         val xs = Array<Int, Int>(return 5)
                     }
                     fun arrayBadArity(): Int {
                         val xs = Array<Int>(return 6)
                     }
                     fun listDeadBreak(): Int {
                         loop { val xs = listOf<Int, Int>(return 7, break) }
                     }
                     fun mutableListDeadBreak(): Int {
                         loop { val xs = MutableList<Int>(return 8, break) }
                     }";
    let (_, _, entries) = checked_entries(diverging);
    for (_, _, typed) in entries {
        let diag_codes = codes(typed.diagnostics());
        assert!(
            !diag_codes.iter().any(|c| c == "L0088"),
            "diverging construction recovery must not cascade L0088: {diag_codes:?}"
        );
        assert_eq!(diag_codes.len(), 8, "{diag_codes:?}");
    }

    let completing = "fun boxBadArityCompleting(): Int {
                          val b = Box(1, 2)
                      }
                      fun rcBadTypeArgsCompleting(): Int {
                          val r = Rc<Int, Int>(1)
                      }
                      fun listBadTypeArgsCompleting(): Int {
                          val xs = listOf<Int, Int>(1)
                      }
                      fun arrayBadArityCompleting(): Int {
                          val xs = Array<Int>(1)
                      }
                      fun mutableListReachableBreak(): Int {
                          loop { val xs = MutableList<Int>(1, break) }
                      }";
    let (_, _, entries) = checked_entries(completing);
    for (_, _, typed) in entries {
        let diag_codes = codes(typed.diagnostics());
        assert_eq!(
            diag_codes.iter().filter(|c| c.as_str() == "L0088").count(),
            5,
            "{diag_codes:?}"
        );
    }
}

#[test]
fn ownership_primitive_recovery_propagates_completion_and_isolates_dead_breaks_in_both_unit_entries()
 {
    let diverging = "fun replaceBadArity(): Int {
                         replace(return 1)
                     }
                     fun swapBadArity(): Int {
                         swap(return 2)
                     }
                     fun replaceBadMode(): Int {
                         var x = 1
                         replace(x, return 3)
                     }
                     fun swapBadPlace(): Int {
                         var y = 1
                         swap(&(return 4), &y)
                     }
                     fun replaceDeadBreak(): Int {
                         loop { replace(return 5, break, 0) }
                     }";
    let (_, _, entries) = checked_entries(diverging);
    for (_, _, typed) in entries {
        let diag_codes = codes(typed.diagnostics());
        assert!(
            !diag_codes.iter().any(|c| c == "L0088"),
            "diverging ownership primitive recovery must not cascade L0088: {diag_codes:?}"
        );
    }

    let completing = "fun replaceBadArityCompleting(): Int {
                          replace(1)
                      }
                      fun swapBadModeCompleting(): Int {
                          var x = 1
                          var y = 2
                          swap(x, &y)
                      }
                      fun replaceReachableBreak(): Int {
                          loop { replace(1, break, 0) }
                      }";
    let (_, _, entries) = checked_entries(completing);
    for (_, _, typed) in entries {
        let diag_codes = codes(typed.diagnostics());
        assert_eq!(
            diag_codes.iter().filter(|c| c.as_str() == "L0088").count(),
            3,
            "{diag_codes:?}"
        );
    }
}
