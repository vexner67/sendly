import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def dry_run(target):
    return subprocess.run(
        ["make", "-n", target],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )


class MakefileContractTests(unittest.TestCase):
    def assertNoGoCommands(self, output):
        for pattern in (r"\bgofmt\b", r"\bgovulncheck\b", r"\bgo (vet|test|build|run)\b"):
            self.assertIsNone(re.search(pattern, output), f"unexpected Go command matching {pattern}")

    def test_web_target_runs_build_script(self):
        result = dry_run("web")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("scripts/build_web.sh", result.stdout + result.stderr)

    def test_check_worker_runs_fast_checks_and_cargo_gates(self):
        result = dry_run("check-worker")
        self.assertEqual(result.returncode, 0, result.stderr)
        output = result.stdout + result.stderr
        expected = [
            "scripts/build_web.sh",
            "cargo fmt --manifest-path backend/Cargo.toml --check",
            "cargo fmt --manifest-path frontend/Cargo.toml --check",
            "cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings",
            "cargo test --manifest-path backend/Cargo.toml",
            "cargo test --manifest-path frontend/Cargo.toml",
            "python3 -m unittest discover -s tests/tooling",
        ]
        for fragment in expected:
            self.assertIn(fragment, output)
        self.assertNoGoCommands(output)
        self.assertNotIn("npm test", output)
        self.assertNotIn("npm run format:check", output)

    def test_check_delegates_to_check_worker_with_rust_checks(self):
        result = dry_run("check")
        self.assertEqual(result.returncode, 0, result.stderr)
        output = result.stdout + result.stderr
        self.assertIn("scripts/build_web.sh", output)
        self.assertIn("cargo fmt --manifest-path backend/Cargo.toml --check", output)
        self.assertIn("cargo clippy --manifest-path backend/Cargo.toml --all-targets -- -D warnings", output)
        self.assertIn("cargo test --manifest-path backend/Cargo.toml", output)
        self.assertNoGoCommands(output)

    def test_test_target_builds_web_and_runs_backend_tests(self):
        result = dry_run("test")
        self.assertEqual(result.returncode, 0, result.stderr)
        output = result.stdout + result.stderr
        self.assertIn("scripts/build_web.sh", output)
        self.assertIn("cargo test --manifest-path backend/Cargo.toml", output)
        self.assertNoGoCommands(output)

    def test_build_target_builds_locked_release_binary_into_bin(self):
        result = dry_run("build")
        self.assertEqual(result.returncode, 0, result.stderr)
        output = result.stdout + result.stderr
        self.assertIn("scripts/build_web.sh", output)
        self.assertIn("mkdir -p bin", output)
        self.assertIn("cargo build --manifest-path backend/Cargo.toml --release --locked", output)
        self.assertIn("cp backend/target/release/sendly bin/sendly", output)
        self.assertLess(output.index("scripts/build_web.sh"), output.index("cargo build --manifest-path backend/Cargo.toml"))
        self.assertNoGoCommands(output)

    def test_bench_target_runs_rust_backend_benchmarks(self):
        result = dry_run("bench")
        self.assertEqual(result.returncode, 0, result.stderr)
        output = result.stdout + result.stderr
        self.assertIn("cargo bench --manifest-path backend/Cargo.toml", output)
        self.assertNoGoCommands(output)

    def test_load_check_target_builds_binary_and_runs_script(self):
        result = dry_run("load-check")
        self.assertEqual(result.returncode, 0, result.stderr)
        output = result.stdout + result.stderr
        self.assertIn("cp backend/target/release/sendly bin/sendly", output)
        self.assertIn("python3 scripts/load_check.py --output work/optimization/current-load.json", output)

    def test_evaluate_target_invokes_harness_and_saves_report(self):
        result = dry_run("evaluate")
        self.assertEqual(result.returncode, 0, result.stderr)
        output = result.stdout + result.stderr
        self.assertIn("scripts/evaluate.py", output)
        self.assertIn("docs/performance/evaluation-", output)


if __name__ == "__main__":
    unittest.main()
