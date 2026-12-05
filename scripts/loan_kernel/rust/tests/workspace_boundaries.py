"""只检查两个离线 workspace 的直接声明。生产成员及依赖由根工作区门禁维护。"""

import json
from pathlib import Path
import subprocess
import unittest


CORE = Path(__file__).resolve().parents[1]
HOST = CORE.parent / "phase2_replay"
FRONTEND = CORE.parents[2] / "crates" / "lang-frontend"


class OfflineWorkspaces(unittest.TestCase):
    def private_package(self, directory, name):
        output = subprocess.check_output(
            ["cargo", "metadata", "--locked", "--offline", "--no-deps", "--format-version", "1"],
            cwd=directory,
        )
        metadata = json.loads(output)
        self.assertEqual(Path(metadata["workspace_root"]).resolve(), directory)
        self.assertEqual(len(metadata["packages"]), 1)
        package = metadata["packages"][0]
        self.assertEqual(metadata["workspace_members"], [package["id"]])
        self.assertEqual(Path(package["manifest_path"]).resolve(), directory / "Cargo.toml")
        self.assertEqual(package["name"], name)
        self.assertEqual(package["publish"], [])
        return package["dependencies"]

    def test_core_has_no_package_dependencies(self):
        self.assertEqual(self.private_package(CORE, "koven-offline-kernel"), [])

    def test_only_the_replay_host_joins_the_kernel_and_frontend(self):
        deps = self.private_package(HOST, "koven-offline-phase2-replay")
        self.assertCountEqual(
            [
                (d["name"], d["kind"], d["target"], Path(d["path"]).resolve() if d.get("path") else None)
                for d in deps
            ],
            [
                ("koven-offline-kernel", "dev", None, CORE),
                ("lang-frontend", "dev", None, FRONTEND),
            ],
        )


if __name__ == "__main__":
    unittest.main()
