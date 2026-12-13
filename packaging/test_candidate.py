import gzip
import hashlib
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("candidate_verifier", Path(__file__).with_name("verify-candidate.py"))
candidate = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(candidate)


class CandidateTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.commit, self.tree, self.recipe = "a" * 40, "b" * 40, "c" * 64
        self.snapshot, self.builder = "d" * 64, "f" * 64
        prefix = b"\x7fELF\x02\x01\x01\x00AI\x02" + b"\x00" * 7 + b"\x3e\x00"
        self.runtime = hashlib.sha256(prefix).hexdigest()
        image = prefix + b"hsqsfixture"
        symbols = gzip.compress(b"test-only matching symbols")
        self.image = self.directory / "Nexus-0.6.0-x86_64.AppImage"
        self.symbols = self.directory / "Nexus-0.6.0-x86_64.symbols.gz"
        self.receipt = self.image.with_suffix(".AppImage.candidate.json")
        self.sidecar = self.image.with_suffix(".AppImage.sha512sum")
        self.image.write_bytes(image)
        self.symbols.write_bytes(symbols)
        sha512 = hashlib.sha512(image).hexdigest()
        self.record = {"schema": 1, "kind": "nexus-appimage-build", "version": "0.6.0",
                       "target": "linux-x86_64", "glibcBaseline": "2.36",
                       "sourceCommit": self.commit, "sourceTree": self.tree,
                       "builderRecipeSha256": self.recipe, "sourceSnapshotSha256": self.snapshot,
                       "builderImageId": self.builder, "type2RuntimeSha256": self.runtime,
                       "type2RuntimeSize": len(prefix),
                       "appimage": {"name": self.image.name, "size": len(image), "sha512": sha512,
                                    "sha256": hashlib.sha256(image).hexdigest()},
                       "symbols": {"name": self.symbols.name, "size": len(symbols),
                                    "sha256": hashlib.sha256(symbols).hexdigest()}}
        self.write_receipt()
        self.sidecar.write_text(f"{sha512}  {self.image.name}\n", encoding="ascii")

    def write_receipt(self):
        self.receipt.write_text(json.dumps(self.record), encoding="utf-8")

    def verify(self):
        return candidate.verify(self.directory, "0.6.0", self.commit, self.tree, self.recipe,
                                self.snapshot, self.runtime, self.builder)

    def test_exact_candidate(self):
        self.assertEqual(self.verify(), self.record)

    def test_rejects_uncommitted_source(self):
        self.record["sourceCommit"] = None
        self.write_receipt()
        with self.assertRaisesRegex(ValueError, "reviewed source"):
            self.verify()

    def test_rejects_a_different_tree(self):
        self.record["sourceTree"] = "0" * 40
        self.write_receipt()
        with self.assertRaisesRegex(ValueError, "reviewed source"):
            self.verify()

    def test_rejects_well_formed_but_different_build_inputs(self):
        for field in ("sourceSnapshotSha256", "type2RuntimeSha256", "builderImageId"):
            with self.subTest(field=field):
                original = self.record[field]
                self.record[field] = "0" * 64
                self.write_receipt()
                with self.assertRaisesRegex(ValueError, "reviewed source"):
                    self.verify()
                self.record[field] = original

    def test_rejects_a_modified_bundled_runtime(self):
        data = bytearray(self.image.read_bytes())
        data[12] = 1
        self.image.write_bytes(data)
        with self.assertRaisesRegex(ValueError, "pinned Type 2 runtime prefix"):
            self.verify()

    def test_rejects_changed_image_bytes(self):
        self.image.write_bytes(self.image.read_bytes()[:-1] + b"!")
        with self.assertRaisesRegex(ValueError, "sidecar mismatch"):
            self.verify()

    def test_rejects_a_redirected_checksum(self):
        self.sidecar.write_text(f"{self.record['appimage']['sha512']}  /another/file\n")
        with self.assertRaisesRegex(ValueError, "sidecar mismatch"):
            self.verify()

    def test_rejects_wrong_symbols(self):
        self.symbols.write_bytes(gzip.compress(b"wrong symbols"))
        with self.assertRaisesRegex(ValueError, "Symbols do not match"):
            self.verify()

    def test_rejects_extra_files(self):
        (self.directory / "other.txt").touch()
        with self.assertRaisesRegex(ValueError, "Unexpected candidate file set"):
            self.verify()


if __name__ == "__main__":
    unittest.main()
