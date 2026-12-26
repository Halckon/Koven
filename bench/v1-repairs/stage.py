"""Build a fresh program checkout. Preserve SPEC-1416 as a separate input."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tarfile

SURVEY = "1acda016f2784af1ed9c27faf22a32bf3b045143"
HERE = Path(__file__).resolve().parent


def export_survey(destination, repository):
    destination.mkdir()
    with subprocess.Popen(["git", "archive", SURVEY, "bench/v1", "scripts"],
                          cwd=repository, stdout=subprocess.PIPE) as process:
        with tarfile.open(fileobj=process.stdout, mode="r|") as archive:
            archive.extractall(destination, filter="data")
        if process.wait():
            raise ValueError(f"missing survey commit {SURVEY}")
    return destination / "bench/v1"


def stage(destination, repository):
    target = export_survey(destination, repository)
    for path in sorted((HERE / "programs").rglob("*")):
        if path.is_file() and path.suffix in (".ko", ".py"):
            shutil.copyfile(path, target / path.relative_to(HERE / "programs"))
    return target


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--repository", type=Path, default=HERE.parents[1],
                        help="Git checkout containing the pinned validation commit")
    args = parser.parse_args()
    print(stage(args.destination.resolve(), args.repository))
