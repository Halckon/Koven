"""只检查两个离线 workspace 的直接声明：它们都只经路径依赖生产内核 `lang-frontend-kernel`。生产成员及依赖由根工作区门禁维护。"""

import json
from pathlib import Path
import subprocess
import unittest


REPLAY = Path(__file__).resolve().parents[1]
HOST = REPLAY.parent / "phase2_replay"
KERNEL = REPLAY.parents[2] / "crates" / "lang-frontend-kernel"
FRONTEND = REPLAY.parents[2] / "crates" / "lang-frontend"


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

    @staticmethod
    def declared(deps):
        return [
            (d["name"], d["kind"], d["target"], Path(d["path"]).resolve() if d.get("path") else None)
            for d in deps
        ]

    def test_kernel_replay_only_joins_the_kernel(self):
        deps = self.private_package(REPLAY, "koven-offline-kernel-replay")
        self.assertCountEqual(self.declared(deps), [("lang-frontend-kernel", "dev", None, KERNEL)])

    def test_only_the_replay_host_joins_the_kernel_and_frontend(self):
        deps = self.private_package(HOST, "koven-offline-phase2-replay")
        self.assertCountEqual(
            self.declared(deps),
            [
                ("lang-frontend-kernel", "dev", None, KERNEL),
                ("lang-frontend", "dev", None, FRONTEND),
            ],
        )


if __name__ == "__main__":
    unittest.main()
