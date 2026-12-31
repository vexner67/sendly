import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def read_text(relative_path):
    return (ROOT / relative_path).read_text(encoding="utf-8")


class DockerfileContractTests(unittest.TestCase):
    def test_runtime_image_installs_and_runs_sendly(self):
        dockerfile = read_text("Dockerfile")
        self.assertIn(
            "COPY --from=build /src/backend/target/release/sendly /usr/local/bin/sendly",
            dockerfile,
        )
        self.assertIn('ENTRYPOINT ["/usr/local/bin/sendly"]', dockerfile)
        self.assertIn("ENV SENDLY_ADDR=0.0.0.0:8080 SENDLY_DATA_DIR=/data", dockerfile)

    def test_runtime_image_healthcheck_tool_is_installed(self):
        dockerfile = read_text("Dockerfile")
        self.assertIn("apt-get install -y --no-install-recommends ca-certificates wget", dockerfile)


class ComposeContractTests(unittest.TestCase):
    def test_compose_service_and_volume_use_sendly_names(self):
        compose = read_text("compose.yaml")
        self.assertIn("\n  sendly:\n", compose)
        self.assertIn("sendly-data:/data", compose)
        self.assertIn("\n  sendly-data:\n", compose)

    def test_compose_environment_uses_sendly_variables(self):
        compose = read_text("compose.yaml")
        expected = (
            "SENDLY_MASTER_KEY: ${SENDLY_MASTER_KEY:-}",
            "SENDLY_PUBLIC_URL: ${SENDLY_PUBLIC_URL:-http://localhost:8080}",
            "SENDLY_TRUSTED_PROXIES: ${SENDLY_TRUSTED_PROXIES:-}",
            "127.0.0.1:${SENDLY_PORT:-8080}:8080",
        )
        for fragment in expected:
            self.assertIn(fragment, compose)

    def test_compose_uses_runtime_target_and_ready_healthcheck(self):
        compose = read_text("compose.yaml")
        self.assertIn("target: runtime", compose)
        self.assertIn("http://127.0.0.1:8080/readyz", compose)


class PackageContractTests(unittest.TestCase):
    def test_package_and_lockfile_share_sendly_name(self):
        package = json.loads(read_text("package.json"))
        lockfile = json.loads(read_text("package-lock.json"))
        self.assertEqual(package["name"], "sendly-browser-checks")
        self.assertEqual(lockfile["name"], "sendly-browser-checks")
        self.assertEqual(lockfile["packages"][""]["name"], "sendly-browser-checks")

class WebBuildContractTests(unittest.TestCase):
    def test_build_script_emits_native_dom_and_rune_desktop_bundles(self):
        script = read_text("scripts/build_web.sh")
        self.assertIn("wasm-bindgen", script)
        self.assertIn("ui.js", script)
        self.assertIn("app.css", script)
        self.assertIn("frontend/rune", script)
        self.assertIn("patch_web_bridge", script)
        self.assertTrue((ROOT / "scripts" / "patch_web_bridge.py").exists())


if __name__ == "__main__":
    unittest.main()
