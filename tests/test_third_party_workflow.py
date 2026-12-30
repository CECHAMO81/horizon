"""The fork's third-party sync, build and release workflow.

The YAML is checked for its triggers, permissions, gating and release assets, and its sync and
release shell steps are run against temporary git repositories and a fake `gh`.
"""
import hashlib
import os
import re
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timezone
from pathlib import Path

if __package__:
    from .environment import workflow_bash
else:
    from environment import workflow_bash

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/ci/vendor/pyyaml-6.0.3.zip"))
import yaml  # noqa: E402

WORKFLOW = ROOT / ".github/workflows/third-party.yml"
BASH = workflow_bash()
UPSTREAM_URL = "https://github.com/horizon-rust/horizon.git"
ASSETS = [
    "horizon-linux-x86_64.tar.gz",
    "horizon-launcher-linux-x86_64.AppImage",
    "horizon-windows-x64.zip",
    "horizon-launcher-setup-windows-x64.zip",
    "horizon-source.tar.gz",
    "SHA256SUMS",
]


def load_workflow():
    with WORKFLOW.open(encoding="utf-8") as f:
        return yaml.safe_load(f)


def job_run(workflow, job, name=None, step_id=None):
    for step in workflow["jobs"][job]["steps"]:
        if name is not None and step.get("name") == name:
            return step["run"]
        if step_id is not None and step.get("id") == step_id:
            return step["run"]
    raise AssertionError(f"no step {name or step_id!r} in job {job}")


def git_env(extra=None):
    env = os.environ.copy()
    env.update(
        {
            "GIT_AUTHOR_NAME": "test",
            "GIT_AUTHOR_EMAIL": "test@example.invalid",
            "GIT_COMMITTER_NAME": "test",
            "GIT_COMMITTER_EMAIL": "test@example.invalid",
            "GIT_TERMINAL_PROMPT": "0",
        }
    )
    if extra:
        env.update(extra)
    return env


def git(cwd, *args, check=True, env=None):
    result = subprocess.run(
        ["git", "-C", str(cwd), *args],
        text=True,
        capture_output=True,
        env=git_env(env),
    )
    if check and result.returncode != 0:
        raise AssertionError(
            f"git {' '.join(args)} failed ({result.returncode}):\n"
            f"{result.stdout}\n{result.stderr}"
        )
    return result


def run_bash(script, cwd, env, extra_env=None):
    full = os.environ.copy()
    full.update(env)
    if extra_env:
        full.update(extra_env)
    return subprocess.run(
        [BASH, "-c", script],
        cwd=cwd,
        text=True,
        capture_output=True,
        env=full,
    )


def read_outputs(path):
    values = {}
    if not path.exists():
        return values
    for line in path.read_text(encoding="utf-8").splitlines():
        if "=" in line:
            key, value = line.split("=", 1)
            values[key] = value
    return values


class WorkflowStructureTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.workflow = load_workflow()

    def test_triggers_and_permissions(self):
        on = self.workflow.get("on", self.workflow.get(True))
        self.assertIn("workflow_dispatch", on)
        self.assertEqual(on["schedule"], [{"cron": "0 12 * * 6"}])
        self.assertEqual(self.workflow["permissions"], {"contents": "write"})
        self.assertNotIn("issues", self.workflow["permissions"])

    def test_sync_rebases_and_pushes_without_issue_notifications(self):
        job = self.workflow["jobs"]["sync"]
        self.assertEqual(
            set(job["outputs"]), {"changed", "commit", "upstream", "tag"}
        )
        checkout = job["steps"][0]
        self.assertEqual(checkout["with"]["ref"], "third-party")
        self.assertEqual(checkout["with"]["fetch-depth"], 0)
        self.assertIs(checkout["with"]["persist-credentials"], False)
        script = job_run(self.workflow, "sync", step_id="sync")
        self.assertIn(UPSTREAM_URL, str(job["steps"][1]["env"]["UPSTREAM_URL"]))
        self.assertIn("git fetch", script)
        self.assertIn("git rebase", script)
        self.assertIn("git rebase --abort", script)
        self.assertIn("git diff --name-only --diff-filter=U", script)
        self.assertIn("paste -sd ' '", script)
        self.assertIn("GITHUB_STEP_SUMMARY", script)
        self.assertIn('changed=false', script)
        self.assertIn('EVENT_NAME', script)
        self.assertIn("date -u +%Y-%m-%d", script)
        self.assertIn("third-party-${date}-${commit:0:7}", script)
        self.assertIn("--force-with-lease", script)
        self.assertNotIn("gh issue", script)
        self.assertNotIn("issues", job)

    def test_downstream_jobs_are_gated_and_build_the_synced_commit(self):
        jobs = self.workflow["jobs"]
        for name in ["prepare", "wasm-std", "build", "dist", "release"]:
            job = jobs[name]
            self.assertEqual(job.get("if"), "needs.sync.outputs.changed == 'true'", name)
            needs = job["needs"]
            needs = [needs] if isinstance(needs, str) else needs
            self.assertIn("sync", needs, name)
        prepare_checkout = jobs["prepare"]["steps"][0]["with"]
        self.assertEqual(prepare_checkout["ref"], "${{ needs.sync.outputs.commit }}")
        wasm_checkout = jobs["wasm-std"]["steps"][0]["with"]
        self.assertEqual(wasm_checkout["ref"], "${{ needs.sync.outputs.commit }}")
        build_checkout = jobs["build"]["steps"][0]["with"]
        self.assertEqual(build_checkout["ref"], "${{ needs.sync.outputs.commit }}")

        prepare = job_run(self.workflow, "prepare", name="The corresponding source of this build")
        source_step = next(
            step for step in jobs["prepare"]["steps"]
            if step.get("name") == "The corresponding source of this build"
        )
        self.assertEqual(
            source_step["env"]["COMMIT"], "${{ needs.sync.outputs.commit }}"
        )
        self.assertIn('${COMMIT:0:7}', prepare)

        build_launcher = next(
            step for step in jobs["build"]["steps"] if step.get("name") == "Build the launcher"
        )
        self.assertEqual(
            build_launcher["env"]["HORIZON_FORK_TAG"], "${{ needs.sync.outputs.tag }}"
        )
        self.assertEqual(
            build_launcher["env"]["HORIZON_FORK_COMMIT"], "${{ needs.sync.outputs.commit }}"
        )
        self.assertEqual(
            build_launcher["env"]["HORIZON_FORK_UPSTREAM"], "${{ needs.sync.outputs.upstream }}"
        )

    def test_artifact_and_release_filenames_are_preserved(self):
        jobs = self.workflow["jobs"]
        include = jobs["build"]["strategy"]["matrix"]["include"]
        by_name = {entry["name"]: entry for entry in include}
        self.assertEqual(by_name["linux"]["asset"], "horizon-linux-x86_64.tar.gz")
        self.assertEqual(by_name["windows"]["asset"], "horizon-windows-x64.zip")
        self.assertEqual(
            by_name["windows"]["setup_asset"], "horizon-launcher-setup-windows-x64.zip"
        )
        upload_names = []
        for step in jobs["build"]["steps"]:
            if str(step.get("uses", "")).startswith("actions/upload-artifact@"):
                upload_names.append(step["with"]["name"])
        self.assertEqual(
            upload_names,
            [
                "${{ matrix.asset }}",
                "horizon-launcher-linux-x86_64.AppImage",
                "${{ matrix.asset }}",
                "${{ matrix.setup_asset }}",
            ],
        )
        dist = job_run(self.workflow, "dist", name="Checksums and the corresponding source")
        for asset in ASSETS[:5]:
            self.assertIn(asset, dist)
        self.assertEqual(
            jobs["dist"]["steps"][2]["with"]["name"], "third-party-dist"
        )
        self.assertEqual(jobs["release"]["steps"][0]["with"]["name"], "third-party-dist")
        release = job_run(self.workflow, "release", name="Publish the third-party GitHub Release")
        block = release[release.index("assets=("): release.index(")", release.index("assets=("))]
        listed = re.findall(r"[A-Za-z0-9_.-]+", block)
        self.assertEqual(listed[1:], ASSETS)
        self.assertIn("gh release create", release)
        self.assertIn("--target", release)
        self.assertIn("--latest", release)
        self.assertIn("gh release upload", release)
        self.assertIn("--clobber", release)
        self.assertIn("sha256sum -c SHA256SUMS", release)
        self.assertIn("Upstream base commit", release)
        self.assertIn("cat SHA256SUMS", release)


@unittest.skipUnless(
    sys.platform.startswith("linux") and BASH,
    "sync shell tests need Linux bash tools and git",
)
class SyncScriptTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.workflow = load_workflow()
        cls.script = job_run(cls.workflow, "sync", step_id="sync")

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.upstream = self.root / "upstream.git"
        self.fork_bare = self.root / "fork.git"
        self.seed = self.root / "seed"
        self.fork = self.root / "fork"
        git(self.root, "init", "--bare", "-b", "main", str(self.upstream))
        git(self.root, "init", "--bare", "-b", "third-party", str(self.fork_bare))
        self.seed.mkdir()
        git(self.seed, "init", "-b", "main")
        (self.seed / "shared.txt").write_text("base\n", encoding="utf-8")
        (self.seed / "upstream-only.txt").write_text("upstream base\n", encoding="utf-8")
        git(self.seed, "add", ".")
        git(self.seed, "commit", "-m", "base")
        git(self.seed, "remote", "add", "upstream", str(self.upstream))
        git(self.seed, "push", "upstream", "main")
        self.base = git(self.seed, "rev-parse", "HEAD").stdout.strip()

        git(self.root, "clone", str(self.upstream), str(self.fork))
        git(self.fork, "checkout", "-b", "third-party")
        git(self.fork, "config", "user.name", "test")
        git(self.fork, "config", "user.email", "test@example.invalid")
        (self.fork / "fork-only.txt").write_text("fork work\n", encoding="utf-8")
        git(self.fork, "add", "fork-only.txt")
        git(self.fork, "commit", "-m", "fork change")
        git(self.fork, "remote", "set-url", "origin", str(self.fork_bare))
        git(self.fork, "push", "origin", "third-party")
        self.fork_head = git(self.fork, "rev-parse", "HEAD").stdout.strip()

    def tearDown(self):
        self.tmp.cleanup()

    def output_paths(self):
        out = self.root / "github-output.txt"
        summary = self.root / "summary.md"
        out.write_text("", encoding="utf-8")
        summary.write_text("", encoding="utf-8")
        return out, summary

    def env_for(self, out, summary, event):
        return {
            "TOKEN": "test-token",
            "EVENT_NAME": event,
            "UPSTREAM_URL": UPSTREAM_URL,
            "GITHUB_OUTPUT": str(out),
            "GITHUB_STEP_SUMMARY": str(summary),
            "GIT_CONFIG_COUNT": "1",
            "GIT_CONFIG_KEY_0": f"url.file://{self.upstream}.insteadOf",
            "GIT_CONFIG_VALUE_0": UPSTREAM_URL,
        }

    def run_sync(self, event="schedule"):
        out, summary = self.output_paths()
        result = run_bash(self.script, self.fork, self.env_for(out, summary, event))
        return result, read_outputs(out), summary.read_text(encoding="utf-8")

    def test_scheduled_no_change_is_green_and_skips_builds(self):
        result, outputs, summary = self.run_sync("schedule")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(outputs["changed"], "false")
        self.assertEqual(outputs["commit"], self.fork_head)
        self.assertEqual(outputs["upstream"], self.base)
        self.assertEqual(outputs["tag"], "")
        self.assertNotIn("Nothing was pushed", summary)
        remote = git(self.fork_bare, "rev-parse", "refs/heads/third-party").stdout.strip()
        self.assertEqual(remote, self.fork_head)

    def test_manual_dispatch_rebuilds_even_without_new_upstream_commits(self):
        result, outputs, _ = self.run_sync("workflow_dispatch")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(outputs["changed"], "true")
        self.assertEqual(outputs["commit"], self.fork_head)
        tag = outputs["tag"]
        today = datetime.now(timezone.utc).strftime("%Y-%m-%d")
        self.assertEqual(tag, f"third-party-{today}-{self.fork_head[:7]}")

    def test_clean_rebase_is_pushed_and_tagged_with_the_new_commit(self):
        (self.seed / "upstream-only.txt").write_text("upstream moved\n", encoding="utf-8")
        git(self.seed, "commit", "-am", "upstream change")
        git(self.seed, "push", "upstream", "main")
        new_upstream = git(self.seed, "rev-parse", "HEAD").stdout.strip()

        result, outputs, _ = self.run_sync("schedule")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(outputs["changed"], "true")
        self.assertEqual(outputs["upstream"], new_upstream)
        commit = outputs["commit"]
        self.assertNotEqual(commit, self.fork_head)
        self.assertEqual(
            git(self.fork, "rev-parse", "HEAD").stdout.strip(), commit
        )
        self.assertEqual(
            git(self.fork, "rev-parse", "HEAD^").stdout.strip(), new_upstream
        )
        self.assertTrue((self.fork / "fork-only.txt").is_file())
        self.assertEqual(
            (self.fork / "upstream-only.txt").read_text(encoding="utf-8"),
            "upstream moved\n",
        )
        self.assertEqual(
            git(self.fork_bare, "rev-parse", "refs/heads/third-party").stdout.strip(),
            commit,
        )
        today = datetime.now(timezone.utc).strftime("%Y-%m-%d")
        self.assertEqual(outputs["tag"], f"third-party-{today}-{commit[:7]}")

    def test_conflict_aborts_without_pushing_and_lists_conflicting_files(self):
        (self.seed / "shared.txt").write_text("upstream change\n", encoding="utf-8")
        git(self.seed, "commit", "-am", "conflicting upstream change")
        git(self.seed, "push", "upstream", "main")
        new_upstream = git(self.seed, "rev-parse", "HEAD").stdout.strip()
        # The fork's own change touches the same line.
        (self.fork / "shared.txt").write_text("fork change\n", encoding="utf-8")
        git(self.fork, "commit", "-am", "conflicting fork change")
        before = git(self.fork, "rev-parse", "HEAD").stdout.strip()
        git(self.fork, "push", "--force", "origin", "third-party")

        result, outputs, summary = self.run_sync("schedule")
        self.assertNotEqual(result.returncode, 0)
        combined = result.stdout + result.stderr
        self.assertIn("Upstream sync conflicts", combined)
        self.assertIn("shared.txt", combined)
        self.assertIn("shared.txt", summary)
        self.assertIn("### Third-party sync conflicts", summary)
        self.assertIn(new_upstream, summary)
        self.assertNotIn("changed=", outputs.get("changed", ""))
        self.assertEqual(
            git(self.fork_bare, "rev-parse", "refs/heads/third-party").stdout.strip(),
            before,
        )
        self.assertEqual(git(self.fork, "rev-parse", "HEAD").stdout.strip(), before)
        self.assertFalse((self.fork / ".git/rebase-merge").exists())
        self.assertFalse((self.fork / ".git/rebase-apply").exists())
        status = git(self.fork, "status", "--porcelain").stdout.strip()
        self.assertEqual(status, "")


@unittest.skipUnless(
    sys.platform.startswith("linux") and BASH,
    "release script test needs Linux bash tools",
)
class ReleaseScriptTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.workflow = load_workflow()
        cls.script = job_run(
            cls.workflow, "release", name="Publish the third-party GitHub Release"
        )

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.dist = self.root / "dist"
        self.dist.mkdir()
        self.files = {
            "horizon-linux-x86_64.tar.gz": b"linux archive",
            "horizon-launcher-linux-x86_64.AppImage": b"appimage",
            "horizon-windows-x64.zip": b"windows archive",
            "horizon-launcher-setup-windows-x64.zip": b"windows setup",
            "horizon-source.tar.gz": b"source archive",
        }
        for name, content in self.files.items():
            (self.dist / name).write_bytes(content)
        lines = [
            f"{hashlib.sha256(content).hexdigest()}  {name}\n"
            for name, content in sorted(self.files.items())
        ]
        (self.dist / "SHA256SUMS").write_text("".join(lines), encoding="utf-8")
        self.sums_text = "".join(lines)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.gh_log = self.root / "gh.log"
        gh = self.bin / "gh"
        gh.write_text(
            "#!/usr/bin/env bash\n"
            'printf \'%s\\n\' "$*" >> "$GH_LOG"\n'
            'if [[ "$1 $2" == "release view" ]]; then\n'
            '  exit "${GH_VIEW_STATUS:-1}"\n'
            "fi\n"
            "exit 0\n",
            encoding="utf-8",
        )
        gh.chmod(0o755)
        self.runner_temp = self.root / "runner"
        self.runner_temp.mkdir()
        self.commit = "abcdef0123456789abcdef0123456789abcdef01"
        self.upstream = "1234567890abcdef1234567890abcdef12345678"
        self.tag = f"third-party-2026-12-29-{self.commit[:7]}"

    def tearDown(self):
        self.tmp.cleanup()

    def run_release(self, existing=False):
        env = {
            "PATH": f"{self.bin}{os.pathsep}{os.environ['PATH']}",
            "GH_TOKEN": "test-token",
            "REPOSITORY": "CECHAMO81/horizon",
            "TAG": self.tag,
            "COMMIT": self.commit,
            "UPSTREAM": self.upstream,
            "LAUNCHER_VERSION": "0.2.0",
            "GAME_VERSION": "0.1.0",
            "RUNNER_TEMP": str(self.runner_temp),
            "GH_LOG": str(self.gh_log),
            "GH_VIEW_STATUS": "0" if existing else "1",
        }
        result = run_bash(self.script, self.root, env)
        log = self.gh_log.read_text(encoding="utf-8") if self.gh_log.exists() else ""
        return result, log

    def test_new_release_carries_all_assets_checksums_and_upstream_base(self):
        result, log = self.run_release(existing=False)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        lines = log.splitlines()
        self.assertEqual(len(lines), 2, log)
        self.assertTrue(lines[0].startswith("release view"), lines)
        self.assertTrue(lines[1].startswith("release create"), lines)
        create = lines[1]
        self.assertIn(self.tag, create)
        self.assertIn(f"--target {self.commit}", create)
        self.assertIn("--latest", create)
        self.assertIn("--repo CECHAMO81/horizon", create)
        for asset in ASSETS:
            self.assertIn(asset, create)
        notes = (self.runner_temp / "third-party-release-notes.md").read_text(
            encoding="utf-8"
        )
        self.assertIn(f"- Fork commit: `{self.commit}`", notes)
        self.assertIn(
            f"- Upstream base commit: `{self.upstream}`", notes
        )
        self.assertIn(
            f"https://github.com/horizon-rust/horizon/commit/{self.upstream}", notes
        )
        for line in self.sums_text.splitlines():
            self.assertIn(line, notes)
        self.assertIn("horizon-source.tar.gz", notes)

    def test_existing_release_is_updated_and_assets_are_reuploaded(self):
        result, log = self.run_release(existing=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        lines = log.splitlines()
        self.assertEqual(len(lines), 3, log)
        self.assertTrue(lines[1].startswith("release edit"), lines)
        self.assertIn(self.tag, lines[1])
        self.assertIn("--notes-file", lines[1])
        self.assertIn("--latest", lines[1])
        self.assertTrue(lines[2].startswith("release upload"), lines)
        self.assertIn("--clobber", lines[2])
        for asset in ASSETS:
            self.assertIn(asset, lines[2])

    def test_bad_checksum_stops_before_gh(self):
        (self.dist / "horizon-windows-x64.zip").write_bytes(b"tampered")
        result, log = self.run_release(existing=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn("release create", log)
        self.assertNotIn("release edit", log)
        self.assertNotIn("release upload", log)

    def test_unknown_asset_in_dist_is_refused(self):
        (self.dist / "unexpected.bin").write_bytes(b"extra")
        result, log = self.run_release(existing=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn("release create", log)


if __name__ == "__main__":
    unittest.main()
