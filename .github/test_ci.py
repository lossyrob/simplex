import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from ci import ALL, LINUX, MACOS, WINDOWS, platforms


class CoverageTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(folder.name)
        self.git("init", "-q")
        self.base = self.commit({"README.md": "Intro", "src/store.rs": "fn store() {}"})

    def git(self, *args):
        return subprocess.check_output(["git", *args], text=True).strip()

    def commit(self, files):
        for name, content in files.items():
            path = Path(name)
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_text(content + "\n", encoding="utf-8")
        self.git("add", "-A")
        self.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                 "commit", "-q", "--no-gpg-sign", "-m", "fixture")
        return self.git("rev-parse", "HEAD")

    def pr(self, head, *labels):
        return platforms("pull_request", {"pull_request": {
            "base": {"sha": self.base}, "head": {"sha": head},
            "labels": [{"name": name} for name in labels],
        }})

    def test_docs_and_research_skip_native_unless_requested(self):
        head = self.commit({"README.md": "Install", "experiments/run.py": "sys.platform",
                            "docs/config.rs": "use std::os::windows;", "work.json": "{}"})
        self.assertEqual(self.pr(head, "documentation"), [])
        self.assertEqual(self.pr(head, "ci:macos"), [LINUX, MACOS])
        self.assertEqual(self.pr(head, "ci:full"), ALL)
        self.assertEqual(self.pr(self.commit({"SKILL.md": "Embedded"})), [LINUX])

    def test_only_changed_platform_lines_count_and_labels_are_additive(self):
        win = self.commit({"src/store.rs": "#[cfg(windows)]\nfn store() {}"})
        self.assertEqual(self.pr(win), [LINUX, WINDOWS])
        self.assertEqual(self.pr(win, "ci:macos"), ALL)
        self.base = win
        edit = self.commit({"src/store.rs": "#[cfg(windows)]\nfn store() { read(); }"})
        self.assertEqual(self.pr(edit), [LINUX])
        removed = self.commit({"src/store.rs": "fn store() { read(); }"})
        self.assertEqual(self.pr(removed), [LINUX, WINDOWS])
        self.base = removed
        mac = self.commit({"tests/check.py": "if sys.platform == 'darwin': pass"})
        self.assertEqual(self.pr(mac), [LINUX])
        self.assertEqual(self.pr(mac, "ci:windows"), [LINUX, WINDOWS])
        self.assertEqual(self.pr(mac, "ci:macos"), [LINUX, MACOS])
        self.assertEqual(self.pr(mac, "ci:windows", "CI:MACOS"), ALL)

    def test_unix_hints_keep_windows_and_leave_macos_opt_in(self):
        head = self.commit({"src/store.rs": "#[cfg(unix)]"})
        self.assertEqual(self.pr(head), [LINUX, WINDOWS])
        self.assertEqual(self.pr(head, "ci:full"), ALL)

    def test_sensitive_paths_and_moves_out_of_native_scope(self):
        for name in ("Cargo.lock", "src/install.rs", "src/config.rs", "tests/operations.py",
                     ".github/workflows/cli.yml", "build.rs", "rust-toolchain.toml"):
            with self.subTest(name=name):
                head = self.commit({name: "changed"})
                self.assertEqual(self.pr(head), [LINUX, WINDOWS])
                self.assertEqual(self.pr(head, "ci:windows"), [LINUX, WINDOWS])
                self.assertEqual(self.pr(head, "ci:macos"), ALL)
                self.assertEqual(self.pr(head, "ci:full"), ALL)
                self.base = head
        Path("docs").mkdir()
        Path("src/install.rs").rename("docs/installer.md")
        self.assertEqual(self.pr(self.commit({})), [LINUX, WINDOWS])

    def test_pr_uses_merge_base_but_push_and_queue_check_the_integrated_change(self):
        head = self.commit({"migrations/new.sql": "SELECT 1;"})
        self.git("checkout", "-q", "--detach", self.base)
        self.base = self.commit({"src/config.rs": "other branch"})
        self.assertEqual(self.pr(head), [LINUX])
        self.assertEqual(platforms("merge_group", {"merge_group": {
            "base_sha": self.base, "head_sha": head,
        }}), [LINUX, WINDOWS])
        docs = self.commit({"feedback/note.md": "report"})
        push = dict(before=self.base, after=docs, forced=False, created=False)
        self.assertEqual(platforms("push", push), [])
        self.assertEqual(platforms("push", dict(push, forced=True)), [LINUX, WINDOWS])
        self.assertEqual(platforms("push", dict(push, created=True)), [LINUX, WINDOWS])
        self.assertEqual(platforms("push", dict(push, after=head)), [LINUX, WINDOWS])
        self.assertEqual(platforms("workflow_dispatch", {}), ALL)
