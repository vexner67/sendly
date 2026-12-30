"""Heavy local evaluation harness for Sendly.

Runs build, fast checks, Rust backend/frontend coverage, browser E2E, and the loopback load
check, then writes an honest Markdown report without deploying or touching production.
"""
from __future__ import annotations

import argparse
import datetime as dt
import json
import platform
import re
import shlex
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

SCENARIO_REQUIRED_CHECKS = {
    "S1": ("check-worker", "frontend-coverage"),
    "S2": ("frontend-coverage", "e2e"),
    "S3": ("frontend-coverage",),
    "S4": ("check-worker", "frontend-coverage"),
    "S5": ("check-worker", "e2e"),
    "S6": ("check-worker",),
    "S7": ("check-worker", "e2e"),
    "S8": ("check-worker",),
    "S9": ("check-worker",),
    "S10": ("frontend-coverage", "e2e"),
    "S11": ("check-worker", "load-check"),
    "S12": ("load-check",),
    "S13": ("check-worker", "e2e"),
}

LIMITATIONS = (
    "Measurements come from one local loopback run; no TLS, external network, slow clients, "
    "multi-process operation, production volumes, or deployment were exercised.",
    "The load-check client sends synthetic pre-encrypted payloads and does not benchmark "
    "browser Rust crypto or password prompts.",
    "Browser E2E requires Playwright Chromium; if Chromium is unavailable the E2E step fails "
    "and scenarios depending on it are reported as FAIL.",
    "Rust backend coverage uses cargo llvm-cov --summary-only when cargo-llvm-cov is available; "
    "branch coverage is reported only when the installed toolchain provides it. Frontend coverage "
    "is measured by native cargo tests in frontend; the native DOM UI and Wasm core are exercised by browser E2E.",
    "Known project-wide 100% line/branch coverage baseline gap remains a separate blocker; "
    "this report does not claim the coverage gate passed.",
    "Temporary load-check artifacts are written to a temporary directory; E2E writes only to "
    "the git-ignored work/ directory.",
)


@dataclass(frozen=True)
class CommandSpec:
    name: str
    argv: tuple[str, ...]
    timeout_seconds: float = 600

    def display(self) -> str:
        return shlex.join(self.argv)


@dataclass(frozen=True)
class CommandResult:
    name: str
    argv: tuple[str, ...]
    exit_code: int
    duration_seconds: float
    output: str
    timed_out: bool = False

    @property
    def passed(self) -> bool:
        return self.exit_code == 0 and not self.timed_out

    @property
    def display(self) -> str:
        return shlex.join(self.argv)


@dataclass(frozen=True)
class CoverageSummary:
    line_percent: float
    branch_percent: float | None = None
    function_percent: float | None = None


@dataclass(frozen=True)
class Scenario:
    identifier: str
    name: str
    metric: str


@dataclass(frozen=True)
class LoadMeasurement:
    size_bytes: int
    concurrency: int
    transfers: int
    roundtrip_mib_per_second: float
    upload_p50_ms: float
    upload_p95_ms: float
    download_p50_ms: float
    download_p95_ms: float
    sampled_peak_rss_kib: int


@dataclass(frozen=True)
class ReportData:
    date: str
    command: str
    environment: dict[str, str]
    commands: tuple[CommandResult, ...]
    scenarios: tuple[Scenario, ...]
    measurements: tuple[LoadMeasurement, ...]


def run_command(spec: CommandSpec, cwd: Path) -> CommandResult:
    start = time.monotonic()
    try:
        completed = subprocess.run(
            spec.argv,
            cwd=cwd,
            capture_output=True,
            text=True,
            timeout=spec.timeout_seconds,
            check=False,
        )
        return _completed_result(spec, completed, time.monotonic() - start)
    except subprocess.TimeoutExpired as exc:
        output = _timeout_output(exc)
        return CommandResult(spec.name, spec.argv, 124, time.monotonic() - start, output, True)
    except OSError as exc:
        return CommandResult(spec.name, spec.argv, 127, time.monotonic() - start, str(exc))


def _completed_result(
    spec: CommandSpec,
    completed: subprocess.CompletedProcess[str],
    duration: float,
) -> CommandResult:
    output = (completed.stdout or "") + (completed.stderr or "")
    return CommandResult(spec.name, spec.argv, completed.returncode, duration, output)


def _timeout_output(exc: subprocess.TimeoutExpired) -> str:
    parts = (exc.stdout, exc.stderr)
    texts = [part.decode(errors="replace") if isinstance(part, bytes) else (part or "") for part in parts]
    return "".join(texts) + "\ncommand timed out"


def parse_rust_coverage(text: str) -> CoverageSummary | None:
    total = _rust_total_row(text)
    if total is None:
        return None
    fields = total.split()
    if len(fields) < 10:
        return None
    line_percent = _parse_percent(fields[9])
    if line_percent is None:
        return None
    function_percent = _parse_percent(fields[6])
    branch_percent = _parse_percent(fields[12]) if len(fields) >= 13 else None
    return CoverageSummary(line_percent, branch_percent, function_percent)


def _rust_total_row(text: str) -> str | None:
    rows = [line.strip() for line in text.splitlines() if line.strip().startswith("TOTAL ")]
    return rows[-1] if rows else None


def _parse_percent(token: str) -> float | None:
    if not token.endswith("%"):
        return None
    try:
        return float(token[:-1])
    except ValueError:
        return None


def parse_node_coverage(text: str) -> CoverageSummary | None:
    match = re.search(
        r"all files\s*\|\s*([0-9.]+)\s*\|\s*([0-9.]+)\s*\|\s*([0-9.]+)",
        text,
    )
    if match is None:
        return None
    return CoverageSummary(float(match.group(1)), float(match.group(2)), float(match.group(3)))


def parse_scenario_catalog(markdown: str) -> tuple[Scenario, ...]:
    rows = (_parse_scenario_row(line) for line in markdown.splitlines())
    return tuple(row for row in rows if row is not None)


def _parse_scenario_row(line: str) -> Scenario | None:
    cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
    if len(cells) < 5 or not re.fullmatch(r"S\d+", cells[0]):
        return None
    return Scenario(cells[0], cells[1], cells[4])


def parse_load_results(text: str) -> tuple[LoadMeasurement, ...]:
    data = json.loads(text)
    return tuple(_measurement(entry) for entry in data.get("results", []))


def _measurement(entry: dict) -> LoadMeasurement:
    return LoadMeasurement(
        size_bytes=entry["size_bytes"],
        concurrency=entry["concurrency"],
        transfers=entry["transfers"],
        roundtrip_mib_per_second=entry["roundtrip_mib_per_second"],
        upload_p50_ms=entry["upload_p50_ms"],
        upload_p95_ms=entry["upload_p95_ms"],
        download_p50_ms=entry["download_p50_ms"],
        download_p95_ms=entry["download_p95_ms"],
        sampled_peak_rss_kib=entry["sampled_peak_rss_kib"],
    )


def default_report_path(today: dt.date) -> Path:
    return ROOT / "docs" / "performance" / f"evaluation-{today.isoformat()}.md"


def scenario_status(scenario: Scenario, results: dict[str, CommandResult]) -> str:
    required = SCENARIO_REQUIRED_CHECKS.get(scenario.identifier, ())
    if not required:
        return "UNMAPPED"
    states = [_result_state(results.get(name)) for name in required]
    if "FAIL" in states:
        return "FAIL"
    if "NOT RUN" in states:
        return "NOT RUN"
    return "PASS"


def _result_state(result: CommandResult | None) -> str:
    if result is None:
        return "NOT RUN"
    return "PASS" if result.passed else "FAIL"


def coverage_gate_status(
    rust_summary: CoverageSummary | None,
    node_summary: CoverageSummary | None,
) -> str:
    if rust_summary is None or node_summary is None:
        return "NOT VERIFIED — coverage measurement unavailable"
    if _below_hundred(rust_summary, node_summary):
        return "NOT MET — known baseline gap"
    if rust_summary.branch_percent is None or node_summary.branch_percent is None:
        return "NOT VERIFIED — branch coverage unavailable"
    return "NOT VERIFIED — native DOM UI state is exercised only by browser E2E"


def _below_hundred(rust_summary: CoverageSummary, node_summary: CoverageSummary) -> bool:
    branches = (rust_summary.branch_percent, node_summary.branch_percent)
    return (
        rust_summary.line_percent < 100.0
        or node_summary.line_percent < 100.0
        or any(branch is not None and branch < 100.0 for branch in branches)
    )


def build_report(data: ReportData) -> str:
    sections = [
        _report_header(data),
        _environment_section(data.environment),
        _commands_section(data.commands),
        _coverage_section(
            _rust_coverage(data.commands),
            _node_coverage(data.commands),
        ),
        _scenarios_section(data.scenarios, data.commands),
        _load_section(data.measurements),
        _limitations_section(),
    ]
    return "\n\n".join(sections).rstrip() + "\n"


def _report_header(data: ReportData) -> str:
    return "\n".join(
        [
            f"# Sendly evaluation report — {data.date}",
            "",
            f"Command: `{data.command}`",
            "",
            "This report records measured values for the heavy evaluation workflow. "
            "It does not deploy anything and does not touch production.",
        ]
    )


def _environment_section(environment: dict[str, str]) -> str:
    lines = ["## Environment", "", "| Key | Value |", "| --- | --- |"]
    lines.extend(f"| {key} | {_escape_cell(value)} |" for key, value in sorted(environment.items()))
    return "\n".join(lines)


def _commands_section(commands: tuple[CommandResult, ...]) -> str:
    lines = [
        "## Command results",
        "",
        "| Step | Command | Status | Exit | Duration (s) |",
        "| --- | --- | --- | --- | --- |",
    ]
    lines.extend(_command_row(result) for result in commands)
    lines.extend(["", "### Output excerpts", ""])
    lines.extend(_command_excerpt(result) for result in commands)
    return "\n".join(lines)


def _command_row(result: CommandResult) -> str:
    status = "PASS" if result.passed else "FAIL"
    exit_code = "timeout" if result.timed_out else str(result.exit_code)
    return (
        f"| {result.name} | `{result.display}` | {status} | {exit_code} | "
        f"{result.duration_seconds:.2f} |"
    )


def _command_excerpt(result: CommandResult) -> str:
    excerpt = _tail(result.output, 8)
    if not excerpt:
        return f"**{result.name}**: no output"
    return f"**{result.name}** ({_result_label(result)}):\n\n```text\n{excerpt}\n```"


def _result_label(result: CommandResult) -> str:
    return "PASS" if result.passed else "FAIL"


def _tail(text: str, max_lines: int) -> str:
    lines = [line.rstrip() for line in text.splitlines() if line.strip()]
    return "\n".join(lines[-max_lines:])


def _rust_coverage(commands: tuple[CommandResult, ...]) -> CoverageSummary | None:
    result = _find_result(commands, "backend-coverage")
    if result is None or not result.passed:
        return None
    return parse_rust_coverage(result.output)


def _node_coverage(commands: tuple[CommandResult, ...]) -> CoverageSummary | None:
    result = _find_result(commands, "frontend-coverage")
    if result is None or not result.passed:
        return None
    return parse_node_coverage(result.output)


def _find_result(commands: tuple[CommandResult, ...], name: str) -> CommandResult | None:
    return next((result for result in commands if result.name == name), None)


def _coverage_section(
    rust_summary: CoverageSummary | None,
    node_summary: CoverageSummary | None,
) -> str:
    status = coverage_gate_status(rust_summary, node_summary)
    lines = [
        "## Coverage",
        "",
        f"Project-wide 100% line/branch coverage gate: **{status}**.",
        "This report does not claim the coverage gate passed.",
        "",
        _rust_coverage_line(rust_summary),
        _node_coverage_line(node_summary),
    ]
    return "\n".join(lines)


def _rust_coverage_line(rust_summary: CoverageSummary | None) -> str:
    if rust_summary is None:
        return "- Rust backend coverage: unavailable (measurement command failed or cargo-llvm-cov missing)."
    return (
        f"- Rust backend coverage: {_format_percent(rust_summary.line_percent)} line, "
        f"{_format_percent(rust_summary.branch_percent)} branch, "
        f"{_format_percent(rust_summary.function_percent)} functions "
        "(cargo llvm-cov --summary-only)."
    )


def _node_coverage_line(node_summary: CoverageSummary | None) -> str:
    if node_summary is None:
        return "- Frontend coverage: unavailable (measurement command failed)."
    return (
        f"- Frontend coverage: {_format_percent(node_summary.line_percent)} line, "
        f"{_format_percent(node_summary.branch_percent)} branch, "
        f"{_format_percent(node_summary.function_percent)} functions "
        "(native cargo test run; native DOM UI is exercised by browser E2E)."
    )


def _format_percent(value: float | None) -> str:
    return "unavailable" if value is None else f"{value:.2f}%"


def _scenarios_section(
    scenarios: tuple[Scenario, ...],
    commands: tuple[CommandResult, ...],
) -> str:
    results = {result.name: result for result in commands}
    lines = [
        "## Scenario catalog status",
        "",
        "| ID | Scenario | Catalog metric / threshold | Status |",
        "| --- | --- | --- | --- |",
    ]
    lines.extend(_scenario_row(scenario, results) for scenario in scenarios)
    return "\n".join(lines)


def _scenario_row(scenario: Scenario, results: dict[str, CommandResult]) -> str:
    return (
        f"| {scenario.identifier} | {_escape_cell(scenario.name)} | "
        f"{_escape_cell(scenario.metric)} | {scenario_status(scenario, results)} |"
    )


def _load_section(measurements: tuple[LoadMeasurement, ...]) -> str:
    threshold = (
        "Threshold: complete exact-byte 1/8 MiB loopback transfers at concurrency 1/4 "
        "without error; record throughput and latency for manual comparison with the "
        "checked-in baseline in docs/performance/summary.json. Short local runs vary, so "
        "no hard percentage regression gate is applied automatically."
    )
    lines = ["## Loopback load check", "", threshold, ""]
    if not measurements:
        lines.append("No load measurements were recorded (load-check failed or did not run).")
        return "\n".join(lines)
    header = (
        "| Size (MiB) | Concurrency | Transfers | Roundtrip MiB/s | "
        "Upload p50/p95 ms | Download p50/p95 ms | Peak RSS KiB |"
    )
    lines.extend([header, "| --- | --- | --- | --- | --- | --- | --- |"])
    lines.extend(_load_row(item) for item in measurements)
    return "\n".join(lines)


def _load_row(item: LoadMeasurement) -> str:
    size_mib = item.size_bytes / (1 << 20)
    return (
        f"| {size_mib:.0f} | {item.concurrency} | {item.transfers} | "
        f"{item.roundtrip_mib_per_second:.2f} | "
        f"{item.upload_p50_ms:.2f} / {item.upload_p95_ms:.2f} | "
        f"{item.download_p50_ms:.2f} / {item.download_p95_ms:.2f} | "
        f"{item.sampled_peak_rss_kib} |"
    )


def _limitations_section() -> str:
    lines = ["## Limitations", ""]
    lines.extend(f"- {item}" for item in LIMITATIONS)
    return "\n".join(lines)


def _escape_cell(value: str) -> str:
    return " ".join(str(value).split()).replace("|", "\\|")


def collect_environment(cwd: Path) -> dict[str, str]:
    return {
        "platform": platform.platform(),
        "machine": platform.machine(),
        "python": platform.python_version(),
        "rustc": _tool_version(("rustc", "--version"), cwd),
        "node": _tool_version(("node", "--version"), cwd),
        "commit": _tool_version(("git", "rev-parse", "--short", "HEAD"), cwd),
    }


def _tool_version(argv: tuple[str, ...], cwd: Path) -> str:
    result = run_command(CommandSpec("version", argv, 15), cwd)
    if not result.passed or not result.output.strip():
        return "unavailable"
    return result.output.strip().splitlines()[0]


def execute_commands(cwd: Path, temp_dir: Path) -> tuple[CommandResult, ...]:
    load_output = temp_dir / "load.json"
    return tuple(run_command(spec, cwd) for spec in _command_specs(load_output))


def _command_specs(load_output: Path) -> tuple[CommandSpec, ...]:
    return (
        CommandSpec("build", ("make", "build"), 300),
        CommandSpec("check-worker", ("make", "check-worker"), 900),
        _rust_coverage_spec(),
        _frontend_coverage_spec(),
        CommandSpec("e2e", ("npm", "run", "test:e2e"), 1200),
        _load_check_spec(load_output),
    )


def _rust_coverage_spec() -> CommandSpec:
    argv = (
        "cargo",
        "llvm-cov",
        "--manifest-path",
        "backend/Cargo.toml",
        "--summary-only",
    )
    return CommandSpec("backend-coverage", argv, 900)


def _frontend_coverage_spec() -> CommandSpec:
    argv = ("cargo", "test", "--manifest-path", "frontend/Cargo.toml")
    return CommandSpec("frontend-coverage", argv, 600)


def _load_check_spec(load_output: Path) -> CommandSpec:
    argv = (
        sys.executable,
        "scripts/load_check.py",
        "--binary",
        "bin/sendly",
        "--output",
        str(load_output),
    )
    return CommandSpec("load-check", argv, 600)


def _read_load_measurements(path: Path) -> tuple[LoadMeasurement, ...]:
    if not path.is_file():
        return ()
    return parse_load_results(path.read_text(encoding="utf-8"))


def run_evaluation(cwd: Path, output_path: Path) -> int:
    scenarios = parse_scenario_catalog((cwd / "docs" / "SCENARIOS.md").read_text(encoding="utf-8"))
    environment = collect_environment(cwd)
    with tempfile.TemporaryDirectory(prefix="sendly-evaluate-") as temporary:
        temp_dir = Path(temporary)
        commands = execute_commands(cwd, temp_dir)
        measurements = _read_load_measurements(temp_dir / "load.json")
    data = ReportData(
        date=dt.date.today().isoformat(),
        command="make evaluate",
        environment=environment,
        commands=commands,
        scenarios=scenarios,
        measurements=measurements,
    )
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(build_report(data), encoding="utf-8")
    print(f"wrote {output_path}")
    return 0 if all(command.passed for command in commands) else 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=None)
    args = parser.parse_args(argv)
    output_path = args.output or default_report_path(dt.date.today())
    return run_evaluation(ROOT, output_path)


if __name__ == "__main__":
    raise SystemExit(main())
