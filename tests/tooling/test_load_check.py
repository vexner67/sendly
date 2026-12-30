import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "load_check.py"


class LoadCheckContractTests(unittest.TestCase):
    def test_help_advertises_default_sendly_binary(self):
        result = subprocess.run(
            [sys.executable, str(SCRIPT), "--help"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("bin/sendly", result.stdout)

    def test_script_uses_sendly_protocol_contracts(self):
        source = SCRIPT.read_text(encoding="utf-8")
        expected = (
            "bin/sendly",
            "SENDLY_MASTER_KEY",
            "SENDLY_DATA_DIR",
            "SENDLY_ADDR",
            "SENDLY_PUBLIC_URL",
            "SENDLY_CONCURRENCY",
            "X-Sendly-Encryption",
            "SDENC001",
        )
        for fragment in expected:
            self.assertIn(fragment, source)


if __name__ == "__main__":
    unittest.main()
