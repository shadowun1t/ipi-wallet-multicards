import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import reproduce_wasm as release


class ReleaseChecks(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.stage = self.root / "stage"
        self.stage.mkdir()

    def test_stages_current_sources_and_profile_without_workspace_or_outputs(self):
        with patch.object(release, "metadata") as metadata:
            release.prepare(release.ROOT, self.stage)
        self.assertEqual(metadata.call_args_list[0].args, (release.ROOT, "--locked"))
        self.assertFalse((self.stage / "Cargo.toml").exists())
        self.assertEqual(list((self.stage / "artifacts").iterdir()), [])
        workspace = release.read_toml(release.ROOT / "Cargo.toml")
        for member in release.CONTRACTS:
            package = self.stage / member
            metadata.assert_any_call(package, "--offline")
            staged = release.read_toml(package / "Cargo.toml")
            self.assertEqual(staged["profile"], workspace["profile"])
            self.assertNotIn("workspace", staged)
            for name in ("Cargo.lock", "src/contract.rs"):
                base = release.ROOT if name == "Cargo.lock" else release.ROOT / member
                self.assertEqual((package / name).read_bytes(), (base / name).read_bytes())

    def test_lock_allows_pruning_but_rejects_re_resolution(self):
        original = {
            "name": "example", "version": "1.0", "checksum": "abc",
            "source": "registry", "dependencies": ["runtime", "test"],
        }
        workspace = release.locked_packages(
            {"package": [original, {"name": "extra", "version": "1"}]}
        )

        def verify(**changes):
            lock = release.locked_packages({"package": [original | changes]})
            release.verify_lock("example", workspace, lock)

        verify(dependencies=["runtime"])
        for change in (
            {"checksum": "def"}, {"version": "2.0"}, {"source": "git"},
            {"name": "unlocked"}, {"dependencies": ["extra"]},
        ):
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, "changed locked"):
                verify(**change)

    def test_rejects_missing_empty_or_changed_output_even_if_old_build_exists(self):
        (self.stage / "artifacts").mkdir()
        (self.root / "artifacts").mkdir()
        for path in release.CONTRACTS.values():
            (self.root / path).parent.mkdir(parents=True)
            (self.root / path).write_bytes(b"released")
            (self.root / "artifacts" / path.name).write_bytes(b"released")
            (self.stage / "artifacts" / path.name).write_bytes(b"released")
        for path in release.CONTRACTS.values():
            built = self.stage / "artifacts" / path.name
            built.unlink()
            for data in (None, b"", b"modified"):
                if data is not None:
                    built.write_bytes(data)
                with self.subTest(contract=path, output=data), self.assertRaisesRegex(
                    ValueError, path.name
                ):
                    release.compare(self.root, self.stage)
            built.unlink()
            built.symlink_to(self.root / path)
            with self.assertRaisesRegex(ValueError, path.name):
                release.compare(self.root, self.stage)
            built.unlink()
            built.write_bytes(b"released")
        self.assertEqual(len(release.compare(self.root, self.stage)), 2)


if __name__ == "__main__":
    unittest.main()
