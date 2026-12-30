import datetime as dt
import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "evaluate.py"


def load_evaluate_module():
    spec = importlib.util.spec_from_file_location("sendly_evaluate", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


EVALUATE = load_evaluate_module()

RUST_COVERAGE_TEXT = """Filename                      Regions    Missed Regions     Cover   Functions  Missed Functions  Executed       Lines      Missed Lines     Cover    Branches   Missed Branches     Cover
-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
backend/src/lib.rs                  120                10    91.67%          15                 2    86.67%         300                20    93.33%          40                 4    90.00%
-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------
TOTAL                              120                10    91.67%          15                 2    86.67%         300                20    93.33%          40                 4    90.00%
"""

RUST_COVERAGE_NO_BRANCHES_TEXT = """Filename                      Regions    Missed Regions     Cover   Functions  Missed Functions  Executed       Lines      Missed Lines     Cover
----------------------------------------------------------------------------------------------------------------------------------------------------------------
backend/src/lib.rs                  120                10    91.67%          15                 2    86.67%         300                20    93.33%
----------------------------------------------------------------------------------------------------------------------------------------------------------------
TOTAL                              120                10    91.67%          15                 2    86.67%         300                20    93.33%
"""

RUST_COVERAGE_UNKNOWN_BRANCHES_TEXT = """TOTAL                              120                10    91.67%          15                 2    86.67%         300                20    93.33%           0                 0         -
"""

NODE_COVERAGE_TEXT = """\u2139 tests 15
\u2139 all files      |  99.28 |    89.47 |  100.00 |
"""

CATALOG_TEXT = """| ID | Scenario | Inputs | Reference expectation | Metric / threshold |
| --- | --- | --- | --- | --- |
| S1 | Single-file roundtrip | Payload | Exact bytes | Rust backend + frontend tests pass |
| S12 | Performance smoke | Loopback | Recorded | Report saved by evaluate |
"""

LOAD_TEXT = json.dumps(
    {
        "parameters": {"sizes_mib": [1, 8]},
        "results": [
            {
                "size_bytes": 1048576,
                "concurrency": 1,
                "transfers": 2,
                "elapsed_seconds": 0.5,
                "roundtrip_mib_per_second": 80.5,
                "upload_p50_ms": 12.5,
                "upload_p95_ms": 14.0,
                "download_p50_ms": 1.5,
                "download_p95_ms": 1.8,
                "sampled_peak_rss_kib": 17000,
            }
        ],
    }
)


def passing_result(name, output="ok"):
    return EVALUATE.CommandResult(
        name=name,
        argv=("cmd", name),
        exit_code=0,
        duration_seconds=0.1,
        output=output,
    )


def failing_result(name, output="boom"):
    return EVALUATE.CommandResult(
        name=name,
        argv=("cmd", name),
        exit_code=1,
        duration_seconds=0.1,
        output=output,
    )


class CoverageParsingTests(unittest.TestCase):
    def test_parse_rust_coverage_total(self):
        summary = EVALUATE.parse_rust_coverage(RUST_COVERAGE_TEXT)
        self.assertEqual(summary.line_percent, 93.33)
        self.assertEqual(summary.branch_percent, 90.0)
        self.assertEqual(summary.function_percent, 86.67)

    def test_parse_rust_coverage_total_without_branches(self):
        summary = EVALUATE.parse_rust_coverage(RUST_COVERAGE_NO_BRANCHES_TEXT)
        self.assertEqual(summary.line_percent, 93.33)
        self.assertIsNone(summary.branch_percent)
        self.assertEqual(summary.function_percent, 86.67)

    def test_parse_rust_coverage_unknown_branch_percent(self):
        summary = EVALUATE.parse_rust_coverage(RUST_COVERAGE_UNKNOWN_BRANCHES_TEXT)
        self.assertEqual(summary.line_percent, 93.33)
        self.assertIsNone(summary.branch_percent)
        self.assertEqual(summary.function_percent, 86.67)

    def test_parse_rust_coverage_missing_returns_none(self):
        self.assertIsNone(EVALUATE.parse_rust_coverage("no coverage here"))

    def test_parse_rust_coverage_malformed_percent_returns_none(self):
        self.assertIsNone(
            EVALUATE.parse_rust_coverage(
                "TOTAL 120 10 91.67% 15 2 86.67% 300 20 nope% 40 4 90.00%\n"
            )
        )

    def test_parse_rust_coverage_short_row_returns_none(self):
        self.assertIsNone(EVALUATE.parse_rust_coverage("TOTAL 120 10 91.67%\n"))

    def test_parse_node_coverage_all_files_row(self):
        summary = EVALUATE.parse_node_coverage(NODE_COVERAGE_TEXT)
        self.assertEqual(summary.line_percent, 99.28)
        self.assertEqual(summary.branch_percent, 89.47)
        self.assertEqual(summary.function_percent, 100.0)

    def test_parse_node_coverage_missing_returns_none(self):
        self.assertIsNone(EVALUATE.parse_node_coverage("no table"))


class CatalogAndLoadParsingTests(unittest.TestCase):
    def test_parse_scenario_catalog_extracts_ids_names_metrics(self):
        scenarios = EVALUATE.parse_scenario_catalog(CATALOG_TEXT)
        self.assertEqual([item.identifier for item in scenarios], ["S1", "S12"])
        self.assertEqual(scenarios[0].metric, "Rust backend + frontend tests pass")

    def test_parse_load_results_extracts_measurements(self):
        measurements = EVALUATE.parse_load_results(LOAD_TEXT)
        self.assertEqual(len(measurements), 1)
        self.assertEqual(measurements[0].size_bytes, 1048576)
        self.assertEqual(measurements[0].roundtrip_mib_per_second, 80.5)
        self.assertEqual(measurements[0].sampled_peak_rss_kib, 17000)

    def test_parse_load_results_empty_results(self):
        self.assertEqual(EVALUATE.parse_load_results('{"results": []}'), ())


class CommandExecutionTests(unittest.TestCase):
    def test_run_command_captures_success(self):
        spec = EVALUATE.CommandSpec("echo", (sys.executable, "-c", "print('hello')"))
        result = EVALUATE.run_command(spec, ROOT)
        self.assertTrue(result.passed)
        self.assertEqual(result.exit_code, 0)
        self.assertIn("hello", result.output)

    def test_run_command_captures_nonzero_exit_as_failure(self):
        spec = EVALUATE.CommandSpec("fail", (sys.executable, "-c", "raise SystemExit(3)"))
        result = EVALUATE.run_command(spec, ROOT)
        self.assertFalse(result.passed)
        self.assertEqual(result.exit_code, 3)

    def test_run_command_captures_missing_executable(self):
        spec = EVALUATE.CommandSpec("missing", ("definitely-not-a-command-xyz",))
        result = EVALUATE.run_command(spec, ROOT)
        self.assertFalse(result.passed)
        self.assertEqual(result.exit_code, 127)
        self.assertIn("definitely-not-a-command-xyz", result.output)

    def test_run_command_captures_timeout(self):
        code = "import time; time.sleep(2)"
        spec = EVALUATE.CommandSpec("slow", (sys.executable, "-c", code), 0.1)
        result = EVALUATE.run_command(spec, ROOT)
        self.assertFalse(result.passed)
        self.assertTrue(result.timed_out)
        self.assertEqual(result.exit_code, 124)

    def test_command_display_quotes_arguments(self):
        spec = EVALUATE.CommandSpec("show", ("cargo", "test", "a b"))
        self.assertEqual(spec.display(), "cargo test 'a b'")


class CommandPlanTests(unittest.TestCase):
    def test_command_sequence_uses_rust_tools(self):
        specs = EVALUATE._command_specs(Path("/tmp/load.json"))
        self.assertEqual(
            tuple(spec.name for spec in specs),
            (
                "build",
                "check-worker",
                "backend-coverage",
                "frontend-coverage",
                "e2e",
                "load-check",
            ),
        )
        backend_coverage = next(spec for spec in specs if spec.name == "backend-coverage")
        self.assertEqual(
            backend_coverage.argv,
            (
                "cargo",
                "llvm-cov",
                "--manifest-path",
                "backend/Cargo.toml",
                "--summary-only",
            ),
        )
        self.assertNotIn("go", {spec.argv[0] for spec in specs})

    def test_load_check_spec_targets_sendly_binary(self):
        specs = EVALUATE._command_specs(Path("/tmp/load.json"))
        load_check = next(spec for spec in specs if spec.name == "load-check")
        self.assertEqual(
            load_check.argv,
            (
                sys.executable,
                "scripts/load_check.py",
                "--binary",
                "bin/sendly",
                "--output",
                "/tmp/load.json",
            ),
        )


class EnvironmentTests(unittest.TestCase):
    def test_collect_environment_reports_rust_version_instead_of_go(self):
        environment = EVALUATE.collect_environment(ROOT)
        self.assertIn("rustc", environment)
        self.assertNotIn("go", environment)


class ScenarioStatusTests(unittest.TestCase):
    def test_scenario_passes_when_required_checks_pass(self):
        scenario = EVALUATE.Scenario("S1", "roundtrip", "tests pass")
        results = {
            "check-worker": passing_result("check-worker"),
            "frontend-coverage": passing_result("frontend-coverage"),
        }
        self.assertEqual(EVALUATE.scenario_status(scenario, results), "PASS")

    def test_scenario_fails_when_any_required_check_fails(self):
        scenario = EVALUATE.Scenario("S2", "recovery", "E2E pass")
        results = {
            "frontend-coverage": passing_result("frontend-coverage"),
            "e2e": failing_result("e2e"),
        }
        self.assertEqual(EVALUATE.scenario_status(scenario, results), "FAIL")

    def test_scenario_not_run_when_required_check_missing(self):
        scenario = EVALUATE.Scenario("S12", "performance", "report saved")
        self.assertEqual(EVALUATE.scenario_status(scenario, {}), "NOT RUN")


class CoverageGateTests(unittest.TestCase):
    def test_gate_not_met_with_baseline_values(self):
        rust = EVALUATE.CoverageSummary(93.33, 90.0, 86.67)
        node = EVALUATE.CoverageSummary(99.28, 89.47, 100.0)
        status = EVALUATE.coverage_gate_status(rust, node)
        self.assertIn("NOT MET", status)
        self.assertIn("known baseline gap", status)

    def test_gate_not_met_when_rust_line_below_hundred(self):
        rust = EVALUATE.CoverageSummary(99.0, 100.0, 100.0)
        node = EVALUATE.CoverageSummary(100.0, 100.0, 100.0)
        self.assertIn("NOT MET", EVALUATE.coverage_gate_status(rust, node))

    def test_gate_not_met_when_frontend_branch_below_hundred(self):
        rust = EVALUATE.CoverageSummary(100.0, 100.0, 100.0)
        node = EVALUATE.CoverageSummary(100.0, 99.0, 100.0)
        self.assertIn("NOT MET", EVALUATE.coverage_gate_status(rust, node))

    def test_gate_not_verified_when_measurement_unavailable(self):
        status = EVALUATE.coverage_gate_status(None, None)
        self.assertIn("NOT VERIFIED", status)

    def test_gate_not_verified_when_branch_unavailable(self):
        rust = EVALUATE.CoverageSummary(100.0, None, 100.0)
        node = EVALUATE.CoverageSummary(100.0, 100.0, 100.0)
        status = EVALUATE.coverage_gate_status(rust, node)
        self.assertIn("NOT VERIFIED", status)
        self.assertIn("branch coverage unavailable", status)

    def test_gate_not_verified_even_at_hundred_percent(self):
        rust = EVALUATE.CoverageSummary(100.0, 100.0, 100.0)
        node = EVALUATE.CoverageSummary(100.0, 100.0, 100.0)
        status = EVALUATE.coverage_gate_status(rust, node)
        self.assertIn("NOT VERIFIED", status)


class ReportAssemblyTests(unittest.TestCase):
    def make_data(self, commands=None):
        commands = commands or (
            passing_result("check-worker"),
            passing_result("backend-coverage", RUST_COVERAGE_TEXT),
            passing_result("frontend-coverage", NODE_COVERAGE_TEXT),
            passing_result("e2e", "e2e ok"),
            passing_result("load-check", "load ok"),
        )
        return EVALUATE.ReportData(
            date="2026-12-28",
            command="make evaluate",
            environment={"platform": "test-os", "node": "v26.15.0"},
            commands=commands,
            scenarios=EVALUATE.parse_scenario_catalog(CATALOG_TEXT),
            measurements=EVALUATE.parse_load_results(LOAD_TEXT),
        )

    def test_report_contains_command_environment_and_statuses(self):
        report = EVALUATE.build_report(self.make_data())
        self.assertIn("# Sendly evaluation report — 2026-12-28", report)
        self.assertIn("`make evaluate`", report)
        self.assertIn("test-os", report)
        self.assertIn("v26.15.0", report)
        self.assertIn("| check-worker |", report)
        self.assertIn("PASS", report)

    def test_report_records_failed_command_with_excerpt(self):
        commands = (failing_result("e2e", "browser missing"),)
        report = EVALUATE.build_report(self.make_data(commands))
        self.assertIn("| e2e |", report)
        self.assertIn("FAIL", report)
        self.assertIn("browser missing", report)

    def test_report_includes_detailed_coverage_sections(self):
        report = EVALUATE.build_report(self.make_data())
        self.assertIn("Rust backend coverage: 93.33% line", report)
        self.assertIn("90.00% branch", report)
        self.assertIn("86.67% functions", report)
        self.assertIn("cargo llvm-cov --summary-only", report)
        self.assertIn("99.28% line", report)
        self.assertIn("89.47% branch", report)
        self.assertNotIn("Go statement coverage", report)

    def test_report_states_coverage_gate_gap_explicitly(self):
        report = EVALUATE.build_report(self.make_data())
        self.assertIn("NOT MET — known baseline gap", report)
        self.assertIn("does not claim the coverage gate passed", report)

    def test_report_includes_scenario_catalog_status(self):
        report = EVALUATE.build_report(self.make_data())
        self.assertIn("## Scenario catalog status", report)
        self.assertIn("| S1 |", report)
        self.assertIn("| S12 |", report)
        self.assertIn("Rust backend + frontend tests pass", report)

    def test_report_includes_load_metrics_and_thresholds(self):
        report = EVALUATE.build_report(self.make_data())
        self.assertIn("## Loopback load check", report)
        self.assertIn("Threshold:", report)
        self.assertIn("80.50", report)
        self.assertIn("17000", report)

    def test_report_includes_limitations(self):
        report = EVALUATE.build_report(self.make_data())
        self.assertIn("## Limitations", report)
        self.assertIn("no tls", report.lower())
        self.assertIn("Playwright Chromium", report)
        self.assertIn("cargo llvm-cov", report)

    def test_report_renders_unavailable_coverage_honestly(self):
        commands = (failing_result("backend-coverage"),)
        report = EVALUATE.build_report(self.make_data(commands))
        self.assertIn("Rust backend coverage: unavailable", report)
        self.assertIn("Frontend coverage: unavailable", report)

    def test_report_renders_optional_coverage_fields_as_unavailable(self):
        commands = (
            passing_result("backend-coverage", RUST_COVERAGE_NO_BRANCHES_TEXT),
            passing_result("frontend-coverage", NODE_COVERAGE_TEXT),
        )
        report = EVALUATE.build_report(self.make_data(commands))
        self.assertIn("93.33% line, unavailable branch, 86.67% functions", report)
        self.assertIn("99.28% line, 89.47% branch, 100.00% functions", report)

    def test_report_has_no_trailing_whitespace(self):
        commands = (passing_result("noisy", "first line   \nsecond line\t\n"),)
        report = EVALUATE.build_report(self.make_data(commands))
        self.assertFalse(any(line != line.rstrip() for line in report.splitlines()))


class ReportPathTests(unittest.TestCase):
    def test_default_report_path_uses_date(self):
        path = EVALUATE.default_report_path(dt.date(2026, 12, 28))
        self.assertTrue(str(path).endswith("docs/performance/evaluation-2026-12-28.md"))


if __name__ == "__main__":
    unittest.main()
