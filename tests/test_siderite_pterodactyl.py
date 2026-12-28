"""Import and launch contracts for the Siderite Pterodactyl egg."""
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
PANEL = ROOT / "packaging/server"
EGG = json.loads((PANEL / "siderite-egg.json").read_text())
BASH = shutil.which("bash")


class EggImportTests(unittest.TestCase):
    def test_import_contract(self):
        self.assertEqual(EGG["meta"]["version"], "PTDL_v2")
        self.assertTrue(EGG["name"] and EGG["author"] and EGG["description"])
        self.assertTrue(EGG["docker_images"])
        for key in ("files", "startup", "logs"):
            self.assertIsInstance(json.loads(EGG["config"][key]), dict)
        self.assertEqual(EGG["config"]["stop"], "stop")
        self.assertEqual(EGG["startup"], "bash ./siderite-start.sh")
        self.assertTrue(EGG["scripts"]["installation"]["container"])
        self.assertEqual(EGG["scripts"]["installation"]["entrypoint"], "bash")
        variables = {var["env_variable"]: var for var in EGG["variables"]}
        self.assertEqual(len(variables), len(EGG["variables"]))
        self.assertNotIn("SERVER_PORT", variables)  # owned by Wings
        self.assertEqual(variables["HORIZON_EULA"]["default_value"], "false")
        self.assertEqual(variables["HORIZON_ONLINE"]["default_value"], "true")

    @unittest.skipUnless(BASH and os.name == "posix", "requires a POSIX Bash")
    def test_shell_syntax(self):
        subprocess.run([BASH, "-n", str(ROOT / "install.sh")], check=True)
        subprocess.run([BASH, "-n", str(PANEL / "siderite-panel-start.sh")], check=True)
        subprocess.run(
            [BASH, "-n"], input=EGG["scripts"]["installation"]["script"],
            text=True, check=True,
        )


@unittest.skipUnless(BASH and os.name == "posix", "requires a POSIX Bash")
class EggStartupTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = Path(self.tmp.name)
        shutil.copy(PANEL / "siderite-panel-start.sh", self.dir / "siderite-start.sh")
        (self.dir / "bin").mkdir()
        (self.dir / "resources").mkdir()
        (self.dir / "resources/registries.json").write_text("{}")
        engine = self.dir / "bin/horizon-engine"
        engine.touch(mode=0o755)
        server = self.dir / "bin/horizon-server"
        # Test the panel wrapper, not the native server. The stub implements the
        # CLI's observable exit status, config creation and argument recording.
        server.write_text(
            "#!/bin/bash\n"
            "set -eu\n"
            'printf "%s\\n" "$*" >> calls\n'
            'case "$1" in\n'
            '  init) [[ "$HORIZON_EULA" == true ]] || exit 42; '
            'printf "original config\\n" > server.toml ;;\n'
            '  config) [[ "${FAIL_CONFIG:-}" != true ]] || exit 43 ;;\n'
            '  run) read -r command; printf "%s\\n" "$command" >> calls ;;\n'
            '  *) exit 99 ;;\n'
            'esac\n'
        )
        server.chmod(0o755)

    def start(self, port, eula="true", **extra):
        env = os.environ | {"SERVER_PORT": port, "HORIZON_EULA": eula} | extra
        return subprocess.run(
            [BASH, str(self.dir / "siderite-start.sh")], cwd=self.dir.parent,
            env=env, input="stop\n", text=True, capture_output=True,
        )

    def calls(self):
        path = self.dir / "calls"
        return path.read_text().splitlines() if path.exists() else []

    def test_first_start_and_console_stop(self):
        result = self.start("25571")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls(), ["init --yes --port 25571", "run", "stop"])
        self.assertTrue((self.dir / "server.toml").exists())

    def test_eula_refusal_never_runs_server(self):
        result = self.start("25571", eula="false")
        self.assertEqual(result.returncode, 42)
        self.assertEqual(self.calls(), ["init --yes --port 25571"])
        self.assertFalse((self.dir / "server.toml").exists())

    def test_subsequent_start_updates_only_port(self):
        config = self.dir / "server.toml"
        config.write_text("custom configuration")
        result = self.start("25572", eula="false")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls(), ["config set server.port=25572", "run", "stop"])
        self.assertEqual(config.read_text(), "custom configuration")

    def test_bad_allocation_never_calls_server(self):
        for port in ("", "0", "65536", "999999999999", "1; touch unexpected", "-1"):
            with self.subTest(port=port):
                result = self.start(port)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(self.calls(), [])

    def test_failed_config_update_never_runs_server(self):
        (self.dir / "server.toml").write_text("existing")
        self.assertEqual(self.start("25572", FAIL_CONFIG="true").returncode, 43)
        self.assertEqual(self.calls(), ["config set server.port=25572"])

    def test_missing_payload_never_calls_server(self):
        (self.dir / "bin/horizon-engine").unlink()
        self.assertNotEqual(self.start("25571").returncode, 0)
        self.assertEqual(self.calls(), [])


@unittest.skipUnless(BASH and os.name == "posix", "requires a POSIX Bash")
class PanelInstallerTests(unittest.TestCase):
    def test_missing_destination_is_rejected(self):
        env = os.environ.copy()
        env.pop("PREFIX", None)
        result = subprocess.run(
            [BASH, str(ROOT / "install.sh"), "--panel-install"],
            capture_output=True, text=True, env=env,
        )
        self.assertEqual(result.returncode, 2)

    @unittest.skipUnless(os.name == "posix" and os.uname().sysname == "Linux", "requires Linux")
    def test_symlink_bin_is_refused_before_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            srv = root / "server"
            outside = root / "outside"
            srv.mkdir()
            outside.mkdir()
            (outside / "sentinel").write_text("keep")
            (srv / "bin").symlink_to(outside, target_is_directory=True)
            env = os.environ.copy()
            env.pop("PREFIX", None)
            result = subprocess.run(
                [BASH, str(ROOT / "install.sh"), "--panel-install", str(srv)],
                capture_output=True, text=True, env=env,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("bin/ must not be a symlink", result.stderr)
            self.assertEqual(list(outside.iterdir()), [outside / "sentinel"])


if __name__ == "__main__":
    unittest.main()
