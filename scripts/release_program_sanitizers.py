"""Verify the V1 fixed program layouts in a Linux sanitizer artifact."""

from collections import Counter
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import tempfile
import zipfile
from zlib import error as DeflateError

from check_native_sanitizers import (
    CONFORMANCE_EXPORT_COMMAND, CONFORMANCE_EXPORT_TEST, CONFORMANCE_PROGRAMS, assert_export_ran, assert_lsan_entry,
    conformance_witnesses, function_body,
)
from check_preview_install import load_json, sha256
from conformance_catalogs import PROGRAM_GUIDE_CHAPTERS
from conformance_expectations import load_expectations, sha256_bytes
from conformance_runner import build_project_source


LSAN_WORKER_SOURCE = "scripts/native_lsan_entry.c"
LSAN_WORKER_ARTIFACT = "lsan-entry.c"
LOCAL_VALUE = r'%(?:[-A-Za-z0-9_.$]+|"(?:[^"\\]|\\[0-9A-Fa-f]{2})+")'
DIRECT_INSTRUCTION = rf"^[ \t]+(?:{LOCAL_VALUE} = )?"
DIRECT_CALL = DIRECT_INSTRUCTION + r"(?:(?:tail|musttail|notail) )?call [^\n@]*@"
MEMORY_INTRINSIC = re.compile(DIRECT_CALL + r"llvm\.(memcpy|memmove|memset)\.[.\w]+\(", re.M)
ASAN_MEMORY_CALL = re.compile(DIRECT_CALL + r"__asan_(memcpy|memmove|memset)\(", re.M)
ASAN_REPORT_CALL = re.compile(DIRECT_CALL + r"__asan_report_(?:load|store)(?:\d+|_n)\(", re.M)


class ProgramSanitizerGap(ValueError):
    """Valid program evidence is missing required layouts."""


def read_command(case, name, digests, sanitizer_options=None):
    status_file = f"{name}.result.json"
    command_file = f"{name}.command.json"
    status_data = (case / status_file).read_bytes()
    command_data = (case / command_file).read_bytes()
    status, command = load_json(status_data), load_json(command_data)
    if (not isinstance(status, dict) or type(status.get("exit")) is not int
            or status["exit"] != 0 or status.get("timed_out") is not False
            or "signal" not in status or status["signal"] is not None):
        raise ValueError(f"{case.name}: {name} did not finish cleanly")
    argv = command.get("argv") if isinstance(command, dict) else None
    if not isinstance(argv, list) or not argv or any(not isinstance(arg, str) for arg in argv):
        raise ValueError(f"{case.name}: {name} is missing argv")
    if sanitizer_options:
        variable, required = sanitizer_options
        env = command.get("env")
        value = env.get(variable) if isinstance(env, dict) else None
        options = value.split(":") if isinstance(value, str) else []
        for option in required:
            key = option.split("=", 1)[0]
            values = [item for item in options if item.split("=", 1)[0] == key]
            if values != [option]:
                raise ValueError(f"{case.name}: {name} does not record {variable} {option}")
    digests[status_file] = sha256_bytes(status_data)
    digests[command_file] = sha256_bytes(command_data)
    return command


def rooted_entry(llvm, entry):
    # Match the source entry selected by the no-argument C wrapper, not an unused definition.
    assert_lsan_entry(llvm)
    names = re.findall(r'\bcall void @"?(f[0-9]+\.koven\.[^"(\s]+)"?\(\)', function_body(llvm, "main"))
    if len(names) != 1 or not re.fullmatch(rf"f[0-9]+\.koven\.{re.escape(entry)}\.d[0-9]+", names[0]):
        raise ValueError(f"LLVM wrapper does not invoke the expected {entry} entry")
    function_body(llvm, names[0])
    return names[0]


def canonical_linux_path(value):
    return (isinstance(value, str) and value.startswith("/") and not value.startswith("//")
            and ".." not in PurePosixPath(value).parts and PurePosixPath(value).as_posix() == value)


def verify_program_run(case, witness, expected, raw, entry, entry_symbol, digests, recorded_export):
    label = case.name
    content = (case / "asan.instrumented.ll").read_bytes()
    instrumented = content.decode("utf-8")
    if rooted_entry(instrumented, entry) != entry_symbol:
        raise ValueError(f"{label}: instrumented IR entry differs from the raw IR")
    body = function_body(instrumented, witness)
    raw_body = function_body(raw, witness)
    intrinsics = Counter(ASAN_MEMORY_CALL.findall(body))
    checked_intrinsic = (intrinsics and not intrinsics - Counter(MEMORY_INTRINSIC.findall(raw_body))
                         and not ASAN_MEMORY_CALL.search(raw_body))
    if not (ASAN_REPORT_CALL.search(body) or checked_intrinsic):
        raise ValueError(f"{label}: ASan did not instrument the reported witness")
    digests["asan.instrumented.ll"] = sha256_bytes(content)
    instrument = read_command(case, "instrument-asan", digests)["argv"]
    assembler = read_command(case, "build-asan-object", digests)["argv"]
    if assembler[0] != instrument[0]:
        raise ValueError(f"{label}: ASan compiler differs between instrumentation and assembly")
    object_data = (case / "asan.o").read_bytes()
    if not object_data:
        raise ValueError(f"{label}: ASan object is empty")
    digests["asan.o"] = sha256_bytes(object_data)

    # Work with recorded Linux paths as data. Never access the runner's paths.
    for kind, flag, llvm_input in (("asan", "address", "asan.o"), ("lsan", "leak", "raw.ll")):
        binary = f"{label}-{kind}"
        build = read_command(case, f"build-{binary}", digests)["argv"]
        if kind == "asan" and build[0] != instrument[0]:
            raise ValueError(f"{label}: ASan compiler differs between instrumentation and linking")
        command = f"run-{binary}"
        options = (
            ("ASAN_OPTIONS", ("detect_leaks=0", "halt_on_error=1", "exitcode=86")) if kind == "asan"
            else ("LSAN_OPTIONS", ("detect_leaks=1", "exitcode=87"))
        )
        argv = read_command(case, command, digests, sanitizer_options=options)["argv"]
        target = PurePosixPath(argv[0])
        if len(argv) != 1 or target != recorded_export / label / binary or not canonical_linux_path(argv[0]):
            raise ValueError(f"{label}: {kind} run names the wrong binary")
        checked_ir = str(target.with_name("asan.instrumented.ll"))
        if (f"-fsanitize={flag}" not in build
                or str(target.with_name(llvm_input)) not in build
                or build[-2:] != ["-o", str(target)]):
            raise ValueError(f"{label}: {kind} build does not match the run")
        if kind == "asan" and (
                "-fsanitize=address" not in instrument or "-emit-llvm" not in instrument
                or str(target.with_name("asan.ll")) not in instrument
                or instrument[-2:] != ["-o", checked_ir]
                or checked_ir not in assembler or "-c" not in assembler
                or assembler[-2:] != ["-o", str(target.with_name("asan.o"))]):
            raise ValueError(f"{label}: ASan build did not consume the checked IR")
        if kind == "lsan" and build != [
            instrument[0], "-O0", "-g", "-fno-omit-frame-pointer", "-fsanitize=leak", "-pthread",
            "-Wl,--wrap=main", str(target.with_name(llvm_input)), str(recorded_export.parent / LSAN_WORKER_ARTIFACT),
            "-o", str(target),
        ]:
            raise ValueError(f"{label}: LSan link command does not match the original IR and worker entry adapter")
        for stream, oracle in (("stdout", expected), ("stderr", b"")):
            path = f"{command}.{stream}"
            data = (case / path).read_bytes()
            if data != oracle:
                raise ValueError(f"{label}: {kind} {stream} differs from the oracle")
            digests[path] = sha256_bytes(data)
        data = (case / binary).read_bytes()
        if not data:
            raise ValueError(f"{label}: {kind} binary is empty")
        digests[binary] = sha256_bytes(data)


def verify_program_layout(case, row, name, mode, spec, corpus, recorded_export):
    fixture = f"programs/{name}"
    original = (corpus / fixture / "main.ko").read_bytes()
    expected_file = f"{fixture}/expected.txt"
    expected = (corpus / expected_file).read_bytes()
    if spec.get("expected_file") != expected_file or sha256_bytes(expected) != spec.get("expected_sha256"):
        raise ValueError(f"{case.name}: candidate does not declare the exact program stdout oracle")
    if spec["kind"] != "run_ok" or sha256_bytes(original) != spec["source_sha256"]:
        raise ValueError(f"{case.name}: candidate does not declare this case's exact run_ok oracle")
    source, transform = original, None
    if mode == "project":
        source, transform = build_project_source(original)
        del transform["project_toml_sha256"]
    entry = "app.main" if mode == "project" else "main"
    if (row.get("fixture") != f"conformance/{fixture}" or row.get("mode") != mode
            or row.get("entry") != entry
            or row.get("input_kind") != "rooted Unit" or row.get("project_transform") != transform):
        raise ValueError(f"{case.name}: layout identity differs from the candidate")
    files = {
        filename: (case / filename).read_bytes()
        for filename in ("main.ko", "expected.txt", "raw.ll", "asan.ll", "functions.txt")
    }
    for filename, oracle in (("main.ko", source), ("expected.txt", expected)):
        if files[filename] != oracle:
            raise ValueError(f"{case.name}: {filename} differs from the candidate case")
    digests = {filename: sha256_bytes(data) for filename, data in files.items()}
    if row.get("files") != digests:
        raise ValueError(f"{case.name}: export hashes differ from the recorded layout")
    witness = row.get("asan_witness")
    definitions = files["functions.txt"].decode("utf-8").splitlines()
    if not isinstance(witness, str) or not re.fullmatch(r"f\d+\..+", witness) or definitions.count(witness) != 1:
        raise ValueError(f"{case.name}: invalid ASan witness")
    method = CONFORMANCE_PROGRAMS.get(name)
    if method is not None and conformance_witnesses(definitions, method, mode) != [witness]:
        raise ValueError(f"{case.name}: ASan witness must be the unique registered {method} definition")
    raw = files["raw.ll"].decode("utf-8")
    marked = files["asan.ll"].decode("utf-8")
    entry_symbol = rooted_entry(raw, entry)
    if rooted_entry(marked, entry) != entry_symbol:
        raise ValueError(f"{case.name}: ASan export entry differs from the raw IR")
    for llvm in (raw, marked):
        function_body(llvm, witness)
    verify_program_run(case, witness, expected, raw, entry, entry_symbol, digests, recorded_export)
    return digests


def verify_v1_program_sanitizers(directory, corpus):
    programs = load_expectations(corpus / "expectations.json")["programs"]
    expected_programs = PROGRAM_GUIDE_CHAPTERS.keys()
    if programs.keys() != expected_programs:
        missing = sorted(expected_programs - programs.keys())
        extra = sorted(programs.keys() - expected_programs)
        raise ValueError(f"candidate differs from the V1 program catalog; missing={missing}, extra={extra}")
    required = {f"{name}-{mode}": (name, mode) for name in programs for mode in ("single", "project")}
    metadata = (directory / "conformance-identities.json").read_bytes()
    rows = load_json(metadata)
    if not isinstance(rows, list):
        raise ValueError("expected sanitizer conformance identities to be a list")
    export_digests = {}
    export = read_command(directory, "export-conformance", export_digests)
    if export["argv"] != list(CONFORMANCE_EXPORT_COMMAND):
        raise ValueError("V1 conformance exporter command differs from the required test invocation")
    checkout_path = directory / "compiler-sha.command.json"
    checkout_data = checkout_path.read_bytes()
    checkout = load_json(checkout_data)
    if not isinstance(checkout, dict) or checkout.get("argv") != ["git", "rev-parse", "HEAD"]:
        raise ValueError("V1 sanitizer checkout evidence does not record git rev-parse HEAD")
    cwd = export.get("cwd")
    if not canonical_linux_path(cwd) or checkout.get("cwd") != cwd:
        raise ValueError("V1 sanitizer exporter cwd differs from the checkout command")
    export_digests[checkout_path.name] = sha256_bytes(checkout_data)
    env = export.get("env")
    recorded = env.get("KOVEN_SANITIZER_CONFORMANCE_ARTIFACTS") if isinstance(env, dict) else None
    if not canonical_linux_path(recorded) or PurePosixPath(recorded).name != "conformance-fixtures":
        raise ValueError("V1 sanitizer exporter does not record the fixture directory")
    recorded_export = PurePosixPath(recorded)
    exporter_stdout = (directory / "export-conformance.stdout").read_bytes()
    assert_export_ran(exporter_stdout.decode("utf-8"), CONFORMANCE_EXPORT_TEST)
    export_digests["export-conformance.stdout"] = sha256_bytes(exporter_stdout)
    fixtures = directory / "conformance-fixtures"
    verified = {}
    for row in rows:
        label = row.get("case") if isinstance(row, dict) else None
        if not isinstance(label, str):
            raise ValueError("sanitizer conformance identity is missing a case")
        if label not in required:
            fixture = row.get("fixture")
            if isinstance(fixture, str) and fixture.startswith("conformance/programs/"):
                raise ValueError(f"{label}: sanitizer claims an unknown V1 program layout")
            continue
        if label in verified:
            raise ValueError(f"{label}: duplicate V1 program layout")
        name, mode = required[label]
        verified[label] = verify_program_layout(
            fixtures / label, row, name, mode, programs[name], corpus, recorded_export,
        )
    if {path.name for path in fixtures.iterdir()} & required.keys() != verified.keys():
        raise ValueError("V1 program fixture directories and reported layout identities differ")
    report = {
        "programs_total": len(programs),
        "programs_passed": sum(f"{name}-single" in verified and f"{name}-project" in verified for name in programs),
        "layouts_total": len(required),
        "layouts_passed": len(verified),
        "missing_layouts": sorted(required.keys() - verified.keys()),
        "identities_sha256": sha256_bytes(metadata),
        "exporter_sha256": export_digests,
        "artifacts_sha256": verified,
    }
    if verified:
        worker = (directory / LSAN_WORKER_ARTIFACT).read_bytes()
        if worker != (corpus.parent / LSAN_WORKER_SOURCE).read_bytes():
            raise ValueError(f"{LSAN_WORKER_ARTIFACT} differs from the candidate worker source")
        report["lsan_worker_sha256"] = sha256_bytes(worker)
    return report


def bind_program_sanitizer_zip(archive, expected_sha256, identity_digests, report):
    digests = {
        **identity_digests,
        "conformance-identities.json": report["identities_sha256"],
        **report["exporter_sha256"],
    }
    if "lsan_worker_sha256" in report:
        digests[LSAN_WORKER_ARTIFACT] = report["lsan_worker_sha256"]
    for layout, files in report["artifacts_sha256"].items():
        digests.update({f"conformance-fixtures/{layout}/{name}": digest for name, digest in files.items()})

    bind_sanitizer_zip_members(archive, expected_sha256, digests)
    report["artifact_zip_sha256"] = expected_sha256
    if report["missing_layouts"]:
        raise ProgramSanitizerGap(
            f"programs_passed={report['programs_passed']}/{report['programs_total']} "
            f"layouts_passed={report['layouts_passed']}/{report['layouts_total']}; "
            f"missing {', '.join(report['missing_layouts'])}"
        )


def bind_sanitizer_zip_members(archive, expected_sha256, digests, *, exact_subdirectory=None):
    prefix = f"{exact_subdirectory}/" if exact_subdirectory is not None else None
    allowed_directories = {
        f"{parent}/" for name in digests if prefix is not None and name.startswith(prefix)
        for parent in PurePosixPath(name).parents if parent.parts[:1] == (exact_subdirectory,)
    }
    # Verify and inspect the same snapshot, independent of the caller's archive path.
    with tempfile.TemporaryDirectory(prefix="koven-sanitizer-zip-") as directory:
        snapshot = Path(directory) / "artifact.zip"
        shutil.copyfile(archive, snapshot)
        if sha256(snapshot) != expected_sha256:
            raise ValueError("sanitizer artifact ZIP differs from the supplied SHA-256")
        try:
            with zipfile.ZipFile(snapshot) as artifact:
                members = {}
                for member in artifact.infolist():
                    name = member.filename
                    in_exact_scope = prefix is not None and (name == exact_subdirectory or name.startswith(prefix))
                    if name not in digests and not in_exact_scope:
                        continue
                    kind = stat.S_IFMT(member.external_attr >> 16)
                    expected_kind = stat.S_IFDIR if in_exact_scope and member.is_dir() else stat.S_IFREG
                    if member.orig_filename != name or kind not in (0, expected_kind):
                        raise ValueError(f"invalid sanitizer ZIP member: {member.orig_filename!r}")
                    if in_exact_scope and member.is_dir() and name in allowed_directories:
                        allowed_directories.remove(name)
                        continue
                    if name not in digests or (in_exact_scope and member.is_dir()):
                        raise ValueError(f"unexpected sanitizer ZIP member: {name}")
                    if name in members or member.is_dir():
                        raise ValueError(f"ambiguous sanitizer ZIP member: {name}")
                    members[name] = member
                for name, digest in sorted(digests.items()):
                    member = members.get(name)
                    if member is None:
                        raise ValueError(f"sanitizer ZIP member missing: {name}")
                    try:
                        content = artifact.read(member)
                    except (EOFError, RuntimeError, DeflateError) as error:
                        raise ValueError(f"unreadable sanitizer ZIP member: {name}: {error}") from error
                    if sha256_bytes(content) != digest:
                        raise ValueError(f"sanitizer ZIP member differs from verified evidence: {name}")
        except zipfile.BadZipFile as error:
            raise ValueError(f"invalid sanitizer artifact ZIP: {error}") from error
