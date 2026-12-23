#!/usr/bin/env python3
"""Unit tests for .agents/scripts/ai_code_review.py."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from collections.abc import Callable
from pathlib import Path
from typing import Any
from unittest import mock

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR))

import ai_code_review as hook  # noqa: E402


def _init_git_repo(repo_dir: Path) -> None:
    subprocess.run(["git", "init"], cwd=repo_dir, check=True, capture_output=True)
    subprocess.run(
        ["git", "config", "user.email", "test@example.com"],
        cwd=repo_dir,
        check=True,
        capture_output=True,
    )
    subprocess.run(
        ["git", "config", "user.name", "Test User"],
        cwd=repo_dir,
        check=True,
        capture_output=True,
    )
    (repo_dir / "src").mkdir(exist_ok=True)
    (repo_dir / "src" / "main.rs").write_text("fn main() {}\n", encoding="utf-8")
    subprocess.run(["git", "add", "."], cwd=repo_dir, check=True, capture_output=True)
    subprocess.run(
        ["git", "commit", "-m", "init"],
        cwd=repo_dir,
        check=True,
        capture_output=True,
    )


class AiCodeReviewHookTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        _init_git_repo(self.repo)
        self.artifacts = self.root / "artifacts"
        self.artifacts.mkdir()
        self.state_dir = self.root / "state"
        self.state_dir.mkdir()
        self.orig_state_dir = hook.STATE_DIR
        hook.STATE_DIR = self.state_dir
        self.conv_id = "test-conv-123"
        self.cfg = hook.load_config(Path("/nonexistent/config.json"))

    def tearDown(self) -> None:
        hook.STATE_DIR = self.orig_state_dir
        self.tmp.cleanup()

    def _base_payload(self, **extra: object) -> dict[str, object]:
        payload: dict[str, object] = {
            "conversationId": self.conv_id,
            "workspacePaths": [str(self.repo)],
            "artifactDirectoryPath": str(self.artifacts),
            "cwd": str(self.repo),
            "lastUserInput": "Implement feature X",
        }
        payload.update(extra)
        return payload

    def _state(
        self, baseline_head: str = "", edited_files: list[str] | None = None
    ) -> dict[str, Any]:
        st = hook.default_state()
        st["baseline_head"] = baseline_head
        st["edited_files"] = list(edited_files or [])
        return st

    def _track(self, conv_id: str, target_path: Path | None = None) -> None:
        hook.handle_track(
            {
                "conversationId": conv_id,
                "cwd": str(self.repo),
                "toolCall": {
                    "name": "edit_file",
                    "args": {"Path": str(target_path or (self.repo / "src" / "main.rs"))},
                },
            },
            self.cfg,
        )

    def _review_round(
        self,
        cid: str,
        content: str,
        review_text: str,
        cfg: dict[str, Any] | None = None,
        ok: bool = True,
        err: str = "",
        **payload_extra: Any,
    ) -> dict[str, Any]:
        (self.repo / "src" / "main.rs").write_text(content, encoding="utf-8")
        payload = self._base_payload(
            conversationId=cid,
            terminationReason="NO_TOOL_CALL",
            fullyIdle=True,
            **payload_extra,
        )
        with mock.patch.object(hook, "run_reviewer", return_value=(ok, review_text, err)):
            return hook.handle_review(payload, cfg or self.cfg)

    def test_session_start_records_baseline_and_allows_clean_stop(self) -> None:
        # Pre-existing dirty change before session starts
        (self.repo / "src" / "main.rs").write_text("fn main() { /* dirty */ }\n", encoding="utf-8")
        out = hook.handle_session_start(self._base_payload(), self.cfg)
        self.assertEqual(out, {})
        state = hook.load_state(f"antigravity:{self.conv_id}")
        self.assertTrue(state["baseline_diff_hash"])

        # Stop without new edits in this turn -> allow without calling reviewer
        with mock.patch.object(hook, "run_reviewer") as m_rev:
            res = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                self.cfg,
            )
            self.assertEqual(res, {"decision": "allow"})
            m_rev.assert_not_called()

    def test_track_filters_artifacts_external_errors_and_ignored(self) -> None:
        # Artifact file -> ignored
        hook.handle_track(
            self._base_payload(
                toolCall={"name": "write_file", "args": {"Path": str(self.artifacts / "plan.md")}}
            ),
            self.cfg,
        )
        # External file -> ignored
        hook.handle_track(
            self._base_payload(
                toolCall={"name": "write_file", "args": {"Path": "/tmp/outside.txt"}}
            ),
            self.cfg,
        )
        # Failed tool call -> ignored
        hook.handle_track(
            self._base_payload(
                error="permission denied",
                toolCall={"name": "edit_file", "args": {"Path": str(self.repo / "src" / "main.rs")}},
            ),
            self.cfg,
        )
        # Ignored pattern -> ignored
        hook.handle_track(
            self._base_payload(
                toolCall={"name": "write_file", "args": {"Path": str(self.repo / "Cargo.lock")}}
            ),
            self.cfg,
        )
        state = hook.load_state(f"antigravity:{self.conv_id}")
        self.assertEqual(state["edited_files"], [])

        # Valid workspace file -> tracked
        hook.handle_track(
            self._base_payload(
                toolCall={"name": "edit_file", "args": {"Path": str(self.repo / "src" / "main.rs")}}
            ),
            self.cfg,
        )
        state = hook.load_state(f"antigravity:{self.conv_id}")
        self.assertEqual(state["edited_files"], ["src/main.rs"])

    def test_review_skips_on_non_normal_termination_or_not_idle_or_disabled(self) -> None:
        (self.repo / "src" / "main.rs").write_text("fn main() { panic!(); }\n", encoding="utf-8")
        with mock.patch.object(hook, "run_reviewer") as m_rev:
            res1 = hook.handle_review(
                self._base_payload(terminationReason="USER_CANCELED", fullyIdle=True),
                self.cfg,
            )
            res2 = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=False),
                self.cfg,
            )
            self.assertEqual(res1, {"decision": "allow"})
            self.assertEqual(res2, {"decision": "allow"})
            m_rev.assert_not_called()

        with mock.patch.dict(os.environ, {"AI_REVIEW_DISABLED": "1"}):
            cfg = hook.load_config(Path("/nonexistent/config.json"))
            self.assertFalse(cfg["enabled"])

    def test_review_detects_git_diff_without_track_and_blocks_on_needs_fix(self) -> None:
        hook.handle_session_start(self._base_payload(), self.cfg)
        (self.repo / "src" / "main.rs").write_text("fn main() { let _ = x.unwrap(); }\n", encoding="utf-8")

        fake_review = "VERDICT: NEEDS_FIX\n- [HIGH] src/main.rs:1 — Avoid .unwrap() in production.\n"
        with mock.patch.object(hook, "run_reviewer", return_value=(True, fake_review, "")) as m_rev:
            res = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                self.cfg,
            )
            m_rev.assert_called_once()

        self.assertEqual(res["decision"], "continue")
        self.assertIn("NEEDS_FIX", res["reason"])
        self.assertIn("Avoid .unwrap()", res["reason"])

        report_file = self.artifacts / "ai-code-review.md"
        self.assertTrue(report_file.is_file())
        self.assertIn("Verdict:** `NEEDS_FIX`", report_file.read_text(encoding="utf-8"))

        state = hook.load_state(f"antigravity:{self.conv_id}")
        self.assertEqual(state["turn_rounds"], 1)

        # Unchanged diff after NEEDS_FIX must re-block without re-running reviewer (single header)
        with mock.patch.object(hook, "run_reviewer") as m_rev2:
            res_unfixed = hook.handle_review(
                self._base_payload(
                    terminationReason="NO_TOOL_CALL",
                    fullyIdle=True,
                    continuationActive=True,
                ),
                self.cfg,
            )
            self.assertEqual(res_unfixed["decision"], "continue")
            self.assertIn("diff unchanged", res_unfixed["reason"])
            self.assertEqual(res_unfixed["reason"].count("[AI Code Review"), 1)
            m_rev2.assert_not_called()

        # Once fixed and PASS, unchanged diff on subsequent stop allows without re-running reviewer
        (self.repo / "src" / "main.rs").write_text("fn main() {}\n", encoding="utf-8")
        with mock.patch.object(
            hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok", "")
        ):
            res_pass = hook.handle_review(
                self._base_payload(
                    terminationReason="NO_TOOL_CALL",
                    fullyIdle=True,
                    continuationActive=True,
                ),
                self.cfg,
            )
            self.assertEqual(res_pass, {"decision": "allow"})

        with mock.patch.object(hook, "run_reviewer") as m_rev3:
            res_dup = hook.handle_review(
                self._base_payload(
                    terminationReason="NO_TOOL_CALL",
                    fullyIdle=True,
                    continuationActive=False,
                ),
                self.cfg,
            )
            self.assertEqual(res_dup, {"decision": "allow"})
            m_rev3.assert_not_called()

    def test_dot_path_ignore_deep_merge_and_unknown_verdict(self) -> None:
        self.assertTrue(hook.is_ignored(".git/config", [".git/*"]))
        self.assertTrue(hook.is_ignored("./.git/HEAD", [".git/*"]))
        self.assertFalse(hook.is_ignored("./src/main.rs", [".git/*"]))

        partial_cfg_path = self.root / "partial-config.json"
        partial_cfg_path.write_text(
            json.dumps({"reviewer_by_runtime": {"codex": {"provider": "claude", "model": "opus"}}}),
            encoding="utf-8",
        )
        merged = hook.load_config(partial_cfg_path)
        self.assertEqual(merged["reviewer_by_runtime"]["codex"]["model"], "opus")
        self.assertEqual(merged["reviewer_by_runtime"]["claude"]["provider"], "codex")

        # UNKNOWN verdict fails open and does not mark diff as PASS
        hook.handle_session_start(self._base_payload(), self.cfg)
        (self.repo / "src" / "main.rs").write_text("fn main() { let z = 1; }\n", encoding="utf-8")
        with mock.patch.object(
            hook, "run_reviewer", return_value=(True, "Missing verdict line", "")
        ):
            res_unk = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                self.cfg,
            )
            self.assertEqual(res_unk, {"decision": "allow"})
        state = hook.load_state(f"antigravity:{self.conv_id}")
        self.assertEqual(state["last_reviewed_diff_hash"], "")
        self.assertEqual(state["last_verdict"], "")

    def test_review_pass_and_loop_guard_and_turn_reset(self) -> None:
        self.assertEqual(self.cfg["max_review_rounds"], 5)
        self.assertTrue(self.cfg["include_nits"])

        hook.handle_session_start(self._base_payload(), self.cfg)

        # Rounds 1..5: NEEDS_FIX continues up to max_review_rounds=5
        for round_idx in range(1, 6):
            (self.repo / "src" / "main.rs").write_text(
                f"fn main() {{ let a = {round_idx}; }}\n", encoding="utf-8"
            )
            with mock.patch.object(
                hook,
                "run_reviewer",
                return_value=(True, f"VERDICT: NEEDS_FIX\n- [NIT] bug{round_idx}", ""),
            ):
                res = hook.handle_review(
                    self._base_payload(
                        terminationReason="NO_TOOL_CALL",
                        fullyIdle=True,
                        continuationActive=(round_idx > 1),
                    ),
                    self.cfg,
                )
            self.assertEqual(res["decision"], "continue")
            self.assertIn(f"round {round_idx}/5", res["reason"])
            self.assertIn("including LOW and NIT items", res["reason"])

        # Round 6 (max_review_rounds=5 reached): must allow stop without calling reviewer
        (self.repo / "src" / "main.rs").write_text("fn main() { let a = 6; }\n", encoding="utf-8")
        with mock.patch.object(hook, "run_reviewer") as m_rev:
            res_cap = hook.handle_review(
                self._base_payload(
                    terminationReason="NO_TOOL_CALL",
                    fullyIdle=True,
                    continuationActive=True,
                ),
                self.cfg,
            )
        self.assertEqual(res_cap, {"decision": "allow"})
        m_rev.assert_not_called()

        # New user turn (continuationActive=False) resets turn_rounds and PASS allows stop
        (self.repo / "src" / "main.rs").write_text("fn main() { println!(\"ok\"); }\n", encoding="utf-8")
        with mock.patch.object(hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- Looks good.", "")):
            res_pass = hook.handle_review(
                self._base_payload(
                    terminationReason="NO_TOOL_CALL",
                    fullyIdle=True,
                    continuationActive=False,
                ),
                self.cfg,
            )
        self.assertEqual(res_pass, {"decision": "allow"})
        self.assertEqual(hook.load_state(f"antigravity:{self.conv_id}")["turn_rounds"], 0)

    def test_include_nits_prompt_and_env_override(self) -> None:
        prompt_with_nits = hook.build_review_prompt("task", "1 file", "diff", self.cfg)
        self.assertIn("[CRITICAL|HIGH|MEDIUM|LOW|NIT]", prompt_with_nits)
        self.assertIn("zero remaining issues or nits", prompt_with_nits)

        with mock.patch.dict(os.environ, {"AI_REVIEW_INCLUDE_NITS": "0"}):
            cfg_no_nits = hook.load_config(Path("/nonexistent/config.json"))
            self.assertFalse(cfg_no_nits["include_nits"])
        prompt_no_nits = hook.build_review_prompt("task", "1 file", "diff", cfg_no_nits)
        self.assertIn("Do NOT fail for style nitpicks", prompt_no_nits)

    def test_claude_codex_and_custom_cli_invocations(self) -> None:
        with mock.patch("shutil.which", return_value="/usr/local/bin/claude"), mock.patch.object(
            hook, "_exec_cli", return_value=(True, "VERDICT: PASS", "")
        ) as m_exec:
            cfg = dict(self.cfg, provider="claude", model="sonnet")
            ok, out, _ = hook.run_reviewer("review me", self.repo, cfg)
            self.assertTrue(ok)
            self.assertEqual(out, "VERDICT: PASS")
            cmd = m_exec.call_args[0][0]
            self.assertIn("-p", cmd)
            self.assertIn("--no-session-persistence", cmd)
            self.assertIn("--output-format", cmd)
            self.assertIn("--tools", cmd)
            self.assertIn("--model", cmd)
            self.assertIn("sonnet", cmd)
            self.assertNotIn("--bare", cmd)

        def fake_codex_exec(cmd, prompt, cwd, env, timeout):
            out_idx = cmd.index("-o") + 1
            Path(cmd[out_idx]).write_text("VERDICT: PASS\n- clean", encoding="utf-8")
            return True, "", ""

        with mock.patch("shutil.which", return_value="/usr/local/bin/codex"), mock.patch.object(
            hook, "_exec_cli", side_effect=fake_codex_exec
        ) as m_exec:
            cfg = dict(self.cfg, provider="codex", model="gpt-5.4")
            ok, out, _ = hook.run_reviewer("review me", self.repo, cfg)
            self.assertTrue(ok)
            self.assertIn("VERDICT: PASS", out)
            cmd = m_exec.call_args[0][0]
            self.assertEqual(cmd[1:3], ["exec", "--ephemeral"])
            self.assertIn("--sandbox", cmd)
            self.assertIn("read-only", cmd)
            self.assertIn("-m", cmd)
            self.assertIn("gpt-5.4", cmd)

        with mock.patch.object(
            hook, "_exec_cli", return_value=(True, "VERDICT: PASS", "")
        ) as m_exec:
            cfg = dict(
                self.cfg,
                provider="custom",
                model="my-m",
                custom_command=["my-reviewer", "--model", "{model}"],
            )
            ok, _, _ = hook.run_reviewer("review me", self.repo, cfg)
            self.assertTrue(ok)
            self.assertEqual(m_exec.call_args[0][0], ["my-reviewer", "--model", "my-m"])

    def test_fail_open_on_missing_binary_error_or_timeout(self) -> None:
        hook.handle_session_start(self._base_payload(), self.cfg)
        (self.repo / "src" / "main.rs").write_text("fn main() { let x = 1; }\n", encoding="utf-8")

        with mock.patch("shutil.which", return_value=None):
            res = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                self.cfg,
            )
            self.assertEqual(res, {"decision": "allow"})

        with mock.patch.object(hook, "run_reviewer", return_value=(False, "", "timed out")):
            res = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                self.cfg,
            )
            self.assertEqual(res, {"decision": "allow"})

    def test_diff_truncation(self) -> None:
        cfg = dict(self.cfg, max_diff_chars=1000)
        long_diff = "a" * 2500
        prompt = hook.build_review_prompt("fix bug", "1 file", long_diff, cfg)
        self.assertIn("[TRUNCATED: diff exceeded max_diff_chars=1000]", prompt)

    def test_recursion_guard_via_main(self) -> None:
        with mock.patch.dict(os.environ, {"AI_REVIEW_HOOK_ACTIVE": "1"}):
            with mock.patch("sys.stdin", new=mock.MagicMock(read=lambda: "{}")):
                with mock.patch.object(hook, "emit_json") as m_emit:
                    rc = hook.main(["--runtime", "antigravity", "review"])
                    self.assertEqual(rc, 0)
                    m_emit.assert_called_once_with({"decision": "allow"})

            for rt in ("codex", "claude", "cursor"):
                with mock.patch("sys.stdin", new=mock.MagicMock(read=lambda: "{}")):
                    with mock.patch.object(hook, "emit_json") as m_emit:
                        rc = hook.main(["--runtime", rt, "review"])
                        self.assertEqual(rc, 0)
                        m_emit.assert_called_once_with({})

    def test_codex_runtime_apply_patch_and_block_decision(self) -> None:
        codex_start = {
            "session_id": "thr_codex_1",
            "cwd": str(self.repo),
        }
        hook.handle_session_start(codex_start, self.cfg, runtime="codex")

        patch_text = "*** Begin Patch\n*** Update File: src/main.rs\n@@\n-fn main() {}\n+fn main() { let _ = 1; }\n*** End Patch\n"
        hook.handle_track(
            {
                "session_id": "thr_codex_1",
                "cwd": str(self.repo),
                "tool_name": "apply_patch",
                "tool_input": {"input": patch_text},
            },
            self.cfg,
            runtime="codex",
        )
        state = hook.load_state("codex:thr_codex_1")
        self.assertEqual(state["edited_files"], ["src/main.rs"])

        (self.repo / "src" / "main.rs").write_text("fn main() { let _ = 1; }\n", encoding="utf-8")
        with mock.patch.object(
            hook,
            "run_reviewer",
            return_value=(True, "VERDICT: NEEDS_FIX\n- [NIT] src/main.rs:1 — unused", ""),
        ) as m_rev:
            res = hook.handle_review(
                {
                    "session_id": "thr_codex_1",
                    "cwd": str(self.repo),
                    "turn_id": "turn_1",
                    "stop_hook_active": False,
                },
                self.cfg,
                runtime="codex",
            )
            self.assertEqual(m_rev.call_args[0][2]["provider"], "claude")
        self.assertEqual(res["decision"], "block")
        self.assertIn("NEEDS_FIX", res["reason"])

        # Fallback report written to /tmp/agy-ai-review/<hash>-report.md
        reports = list(self.state_dir.glob("*-report.md"))
        self.assertEqual(len(reports), 1)
        self.assertIn("Verdict:** `NEEDS_FIX`", reports[0].read_text(encoding="utf-8"))

        # PASS returns {}
        (self.repo / "src" / "main.rs").write_text("fn main() { println!(\"ok\"); }\n", encoding="utf-8")
        with mock.patch.object(
            hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- clean", "")
        ):
            res_pass = hook.handle_review(
                {
                    "session_id": "thr_codex_1",
                    "cwd": str(self.repo),
                    "stop_hook_active": True,
                },
                self.cfg,
                runtime="codex",
            )
        self.assertEqual(res_pass, {})

    def test_claude_runtime_cross_model_routing_and_env_override(self) -> None:
        claude_cfg = hook.resolve_reviewer_config(self.cfg, "claude")
        self.assertEqual(claude_cfg["provider"], "codex")

        with mock.patch.dict(os.environ, {"AI_REVIEW_PROVIDER": "claude"}):
            overridden_cfg = hook.load_config(Path("/nonexistent/config.json"))
            resolved = hook.resolve_reviewer_config(overridden_cfg, "claude")
            self.assertEqual(resolved["provider"], "claude")

        hook.handle_session_start(
            {"session_id": "cc_1", "cwd": str(self.repo)},
            self.cfg,
            runtime="claude",
        )
        hook.handle_track(
            {
                "session_id": "cc_1",
                "cwd": str(self.repo),
                "tool_input": {"file_path": str(self.repo / "src" / "main.rs")},
            },
            self.cfg,
            runtime="claude",
        )
        (self.repo / "src" / "main.rs").write_text("fn main() { todo!(); }\n", encoding="utf-8")
        with mock.patch.object(
            hook,
            "run_reviewer",
            return_value=(True, "VERDICT: NEEDS_FIX\n- [HIGH] remove todo!()", ""),
        ) as m_rev:
            res = hook.handle_review(
                {"session_id": "cc_1", "cwd": str(self.repo), "stop_hook_active": False},
                self.cfg,
                runtime="claude",
            )
            self.assertEqual(m_rev.call_args[0][2]["provider"], "codex")
        self.assertEqual(res["decision"], "block")
        self.assertIn("codex, round 1/5", res["reason"])

    def test_cursor_runtime_after_file_edit_and_followup_message(self) -> None:
        hook.handle_track(
            {
                "conversation_id": "cur_1",
                "workspace_roots": [str(self.repo)],
                "file_path": str(self.repo / "src" / "main.rs"),
            },
            self.cfg,
            runtime="cursor",
        )
        self.assertEqual(hook.load_state("cursor:cur_1")["edited_files"], ["src/main.rs"])

        # Non-completed status skips review
        (self.repo / "src" / "main.rs").write_text("fn main() { let _ = 42; }\n", encoding="utf-8")
        with mock.patch.object(hook, "run_reviewer") as m_rev:
            res_abort = hook.handle_review(
                {
                    "conversation_id": "cur_1",
                    "workspace_roots": [str(self.repo)],
                    "status": "aborted",
                    "loop_count": 0,
                },
                self.cfg,
                runtime="cursor",
            )
            self.assertEqual(res_abort, {})
            m_rev.assert_not_called()

        # Completed status with NEEDS_FIX -> followup_message
        with mock.patch.object(
            hook,
            "run_reviewer",
            return_value=(True, "VERDICT: NEEDS_FIX\n- [NIT] clean up", ""),
        ):
            res_fix = hook.handle_review(
                {
                    "conversation_id": "cur_1",
                    "workspace_roots": [str(self.repo)],
                    "status": "completed",
                    "loop_count": 0,
                },
                self.cfg,
                runtime="cursor",
            )
        self.assertIn("followup_message", res_fix)
        self.assertIn("NEEDS_FIX", res_fix["followup_message"])

        # PASS -> {}
        (self.repo / "src" / "main.rs").write_text("fn main() {}\n", encoding="utf-8")
        with mock.patch.object(
            hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok", "")
        ):
            res_ok = hook.handle_review(
                {
                    "conversation_id": "cur_1",
                    "workspace_roots": [str(self.repo)],
                    "status": "completed",
                    "loop_count": 1,
                },
                self.cfg,
                runtime="cursor",
            )
        self.assertEqual(res_ok, {})

    def test_untracked_nested_dir_unicode_symlink_and_large_file_hash(self) -> None:
        hook.handle_session_start(self._base_payload(), self.cfg)
        nested_dir = self.repo / "src" / "newmod"
        nested_dir.mkdir(parents=True)
        (nested_dir / "tên file.rs").write_text("pub fn ok() {}\n", encoding="utf-8")

        outside = self.root / "secret.txt"
        outside.write_text("SECRET_TOKEN_VALUE", encoding="utf-8")
        symlink_path = self.repo / "leak.txt"
        symlink_path.symlink_to(outside)

        summary, bundle, hash1 = hook.collect_git_changes(
            self.repo, self.cfg["ignore_patterns"]
        )
        self.assertIn("src/newmod/tên file.rs", summary)
        self.assertIn("pub fn ok()", bundle)
        self.assertNotIn("SECRET_TOKEN_VALUE", bundle)
        self.assertIn("symlink outside workspace omitted", bundle)

        # Large untracked file (>20KB): modifying past 20KB changes diff_hash
        big_file = nested_dir / "big.txt"
        big_file.write_text(("x" * 25000) + "A", encoding="utf-8")
        _, _, hash_a = hook.collect_git_changes(self.repo, self.cfg["ignore_patterns"])
        big_file.write_text(("x" * 25000) + "B", encoding="utf-8")
        _, _, hash_b = hook.collect_git_changes(self.repo, self.cfg["ignore_patterns"])
        self.assertNotEqual(hash_a, hash_b)

    def test_committed_in_session_and_capped_next_turn_allow(self) -> None:
        hook.handle_session_start(self._base_payload(), self.cfg)
        (self.repo / "src" / "main.rs").write_text("fn main() { let c = 1; }\n", encoding="utf-8")
        subprocess.run(["git", "add", "."], cwd=self.repo, check=True, capture_output=True)
        subprocess.run(
            ["git", "commit", "-m", "agent commit"],
            cwd=self.repo,
            check=True,
            capture_output=True,
        )

        # Committed changes in this session are still reviewed
        with mock.patch.object(
            hook,
            "run_reviewer",
            return_value=(True, "VERDICT: PASS\n- committed looks good", ""),
        ) as m_rev:
            res = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                self.cfg,
            )
            m_rev.assert_called_once()
            self.assertIn("Committed Changes", m_rev.call_args[0][0])
        self.assertEqual(res, {"decision": "allow"})

        # Next turn with no new edits -> allow without re-reviewing
        with mock.patch.object(hook, "run_reviewer") as m_rev2:
            res2 = hook.handle_review(
                self._base_payload(
                    terminationReason="NO_TOOL_CALL",
                    fullyIdle=True,
                    continuationActive=False,
                ),
                self.cfg,
            )
            self.assertEqual(res2, {"decision": "allow"})
            m_rev2.assert_not_called()

        # Capped turn -> new user turn with no edits must NOT re-block
        cfg_1 = dict(self.cfg, max_review_rounds=1)
        (self.repo / "src" / "main.rs").write_text("fn main() { let c = 2; }\n", encoding="utf-8")
        with mock.patch.object(
            hook,
            "run_reviewer",
            return_value=(True, "VERDICT: NEEDS_FIX\n- [NIT] fix c", ""),
        ):
            res_r1 = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                cfg_1,
            )
        self.assertEqual(res_r1["decision"], "continue")

        # Hit cap on unchanged diff
        res_cap = hook.handle_review(
            self._base_payload(
                terminationReason="NO_TOOL_CALL",
                fullyIdle=True,
                continuationActive=True,
            ),
            cfg_1,
        )
        self.assertEqual(res_cap, {"decision": "allow"})
        self.assertEqual(hook.load_state(f"antigravity:{self.conv_id}")["last_verdict"], "CAPPED")

        # Subsequent Q&A turn (continuationActive=False, no edits) must allow!
        res_qa = hook.handle_review(
            self._base_payload(
                terminationReason="NO_TOOL_CALL",
                fullyIdle=True,
                continuationActive=False,
            ),
            cfg_1,
        )
        self.assertEqual(res_qa, {"decision": "allow"})

    def test_non_git_workspace_preserves_edited_files_until_pass(self) -> None:
        nongit = self.root / "nongit"
        nongit.mkdir()
        target = nongit / "app.py"
        target.write_text("x = 1\n", encoding="utf-8")

        hook.handle_track(
            {
                "conversationId": "ng-1",
                "cwd": str(nongit),
                "workspacePaths": [str(nongit)],
                "toolCall": {"name": "write_file", "args": {"Path": str(target)}},
            },
            self.cfg,
        )
        with mock.patch.object(
            hook,
            "run_reviewer",
            return_value=(True, "VERDICT: NEEDS_FIX\n- [NIT] rename x", ""),
        ):
            r1 = hook.handle_review(
                {
                    "conversationId": "ng-1",
                    "cwd": str(nongit),
                    "workspacePaths": [str(nongit)],
                    "terminationReason": "NO_TOOL_CALL",
                    "fullyIdle": True,
                },
                self.cfg,
            )
        self.assertEqual(r1["decision"], "continue")
        self.assertEqual(hook.load_state("antigravity:ng-1")["edited_files"], ["app.py"])

        # Unchanged non-git file still re-blocks
        with mock.patch.object(hook, "run_reviewer") as m_rev:
            r2 = hook.handle_review(
                {
                    "conversationId": "ng-1",
                    "cwd": str(nongit),
                    "workspacePaths": [str(nongit)],
                    "terminationReason": "NO_TOOL_CALL",
                    "fullyIdle": True,
                    "continuationActive": True,
                },
                self.cfg,
            )
            self.assertEqual(r2["decision"], "continue")
            m_rev.assert_not_called()

        # Fix -> PASS clears edited_files
        target.write_text("count = 1\n", encoding="utf-8")
        with mock.patch.object(
            hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok", "")
        ):
            r3 = hook.handle_review(
                {
                    "conversationId": "ng-1",
                    "cwd": str(nongit),
                    "workspacePaths": [str(nongit)],
                    "terminationReason": "NO_TOOL_CALL",
                    "fullyIdle": True,
                    "continuationActive": True,
                },
                self.cfg,
            )
        self.assertEqual(r3, {"decision": "allow"})
        self.assertEqual(hook.load_state("antigravity:ng-1")["edited_files"], [])

    def test_top_level_provider_inheritance_invalid_ints_track_git_root_and_atomic_report(self) -> None:
        # Top-level custom provider & model apply to all runtimes unless explicitly overridden
        cfg_path = self.root / "custom-cfg.json"
        cfg_path.write_text(
            json.dumps(
                {
                    "provider": "custom",
                    "model": "sonnet",
                    "max_review_rounds": "five",
                    "timeout_seconds": None,
                }
            ),
            encoding="utf-8",
        )
        loaded = hook.load_config(cfg_path)
        self.assertEqual(loaded["max_review_rounds"], 5)
        self.assertEqual(loaded["timeout_seconds"], 120)
        for rt in ("antigravity", "codex", "claude", "cursor"):
            resolved = hook.resolve_reviewer_config(loaded, rt)
            self.assertEqual(resolved["provider"], "custom")
            self.assertEqual(resolved["model"], "sonnet")

        # handle_track from subdirectory normalizes against git_root and ignores */target/*
        sub_dir = self.repo / "crates" / "app"
        sub_dir.mkdir(parents=True)
        hook.handle_track(
            {
                "conversationId": "sub-1",
                "cwd": str(sub_dir),
                "toolCall": {"name": "write_file", "args": {"Path": "src/lib.rs"}},
            },
            self.cfg,
        )
        hook.handle_track(
            {
                "conversationId": "sub-1",
                "cwd": str(sub_dir),
                "toolCall": {"name": "write_file", "args": {"Path": "target/debug/out"}},
            },
            self.cfg,
        )
        self.assertEqual(
            hook.load_state("antigravity:sub-1")["edited_files"],
            ["crates/app/src/lib.rs"],
        )

        # Atomic report write does not follow pre-existing symlink
        victim = self.root / "victim.txt"
        victim.write_text("KEEP_ME", encoding="utf-8")
        report_link = self.artifacts / "ai-code-review.md"
        report_link.symlink_to(victim)
        hook.write_artifact_report(
            {"artifactDirectoryPath": str(self.artifacts)},
            "claude",
            "",
            1,
            5,
            "PASS",
            "VERDICT: PASS",
        )
        self.assertEqual(victim.read_text(encoding="utf-8"), "KEEP_ME")
        self.assertFalse(report_link.is_symlink())

    def test_state_dir_security_mixed_commit_pass_non_git_delete_and_timeout_cap(self) -> None:
        # 1. _ensure_state_dir rejects symlinks via O_NOFOLLOW without chmod-ing the target
        real_target = self.root / "real_target_dir"
        real_target.mkdir(mode=0o755)
        os.chmod(real_target, 0o755)
        symlink_state = self.root / "symlink_state_dir"
        symlink_state.symlink_to(real_target)
        orig_dir = hook.STATE_DIR
        try:
            hook.STATE_DIR = symlink_state
            with self.assertRaises(PermissionError):
                hook._ensure_state_dir()
            self.assertEqual(os.stat(real_target).st_mode & 0o777, 0o755)
        finally:
            hook.STATE_DIR = orig_dir

        # 2. Mixed committed + dirty changes: PASS syncs baseline_diff_hash so next Stop allows
        hook.handle_session_start(self._base_payload(), self.cfg)
        (self.repo / "src" / "main.rs").write_text("fn main() { let x = 1; }\n", encoding="utf-8")
        subprocess.run(["git", "add", "."], cwd=self.repo, check=True, capture_output=True)
        subprocess.run(["git", "commit", "-m", "c1"], cwd=self.repo, check=True, capture_output=True)
        (self.repo / "src" / "main.rs").write_text("fn main() { let x = 2; }\n", encoding="utf-8")

        with mock.patch.object(
            hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok", "")
        ) as m_rev:
            r1 = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                self.cfg,
            )
            r2 = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                self.cfg,
            )
            self.assertEqual(r1, {"decision": "allow"})
            self.assertEqual(r2, {"decision": "allow"})
            self.assertEqual(m_rev.call_count, 1)

        # 2b. Concurrent edit during reviewer run must NOT be swallowed into baseline
        (self.repo / "src" / "main.rs").write_text("fn main() { let x = 3; }\n", encoding="utf-8")

        def concurrent_edit_reviewer(prompt, cwd, cfg):
            (self.repo / "src" / "main.rs").write_text(
                "fn main() { let x = 4; /* concurrent */ }\n", encoding="utf-8"
            )
            return True, "VERDICT: PASS\n- ok for x=3", ""

        with mock.patch.object(hook, "run_reviewer", side_effect=concurrent_edit_reviewer):
            r_conc = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                self.cfg,
            )
        self.assertEqual(r_conc, {"decision": "allow"})

        with mock.patch.object(
            hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok for x=4", "")
        ) as m_rev_next:
            r_next = hook.handle_review(
                self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                self.cfg,
            )
            self.assertEqual(r_next, {"decision": "allow"})
            m_rev_next.assert_called_once()
            self.assertIn("concurrent", m_rev_next.call_args[0][0])

        # 3. Non-git deleted file produces Deleted File bundle + hash
        nongit = self.root / "ng_del"
        nongit.mkdir()
        summary, bundle, dhash = hook.collect_tracked_file_changes(
            nongit, ["missing.rs"], []
        )
        self.assertIn("Deleted File: missing.rs", bundle)
        self.assertTrue(dhash)

        # 4. Codex cross-routes to claude when provider == codex, and timeout capped at 150
        cfg_path = self.root / "codex-cfg.json"
        cfg_path.write_text(
            json.dumps({"provider": "codex", "timeout_seconds": 999}), encoding="utf-8"
        )
        loaded = hook.load_config(cfg_path)
        self.assertEqual(loaded["timeout_seconds"], 150)
        self.assertEqual(hook.resolve_reviewer_config(loaded, "codex")["provider"], "claude")

    def test_resolve_cwd_multi_workspace_and_non_git_fallbacks(self) -> None:
        non_git = self.root / "non_git_first"
        non_git.mkdir()
        non_git_2 = self.root / "non_git_second"
        non_git_2.mkdir()
        other_git = self.root / "other_git_repo"
        other_git.mkdir()
        _init_git_repo(other_git)

        # Two git workspaces: REPO_ROOT match (listed second) and subdirectory of REPO_ROOT take precedence
        sub_ws = self.repo / "src"
        with mock.patch.object(hook, "REPO_ROOT", self.repo):
            self.assertEqual(
                hook.resolve_cwd({"cwd": str(non_git), "workspacePaths": [str(other_git), str(self.repo)]}),
                self.repo.resolve(),
            )
            self.assertEqual(
                hook.resolve_cwd({"cwd": str(non_git), "workspacePaths": [str(other_git), str(sub_ws)]}),
                sub_ws.resolve(),
            )
            # Explicit Git cwd wins over workspacePaths
            self.assertEqual(
                hook.resolve_cwd({"cwd": str(other_git), "workspacePaths": [str(self.repo)]}),
                other_git.resolve(),
            )

        # CLAUDE_PROJECT_DIR Git fallback wins over non-Git cwd/workspacePaths
        with mock.patch.dict(os.environ, {"CLAUDE_PROJECT_DIR": str(other_git)}):
            self.assertEqual(
                hook.resolve_cwd({"cwd": str(non_git), "workspacePaths": [str(non_git_2)]}),
                other_git.resolve(),
            )

        # All-non-Git fallback order: explicit_cwd -> ws_candidates[0] -> proj_path -> Path.cwd()
        with mock.patch.dict(os.environ, {"CLAUDE_PROJECT_DIR": str(non_git_2)}):
            self.assertEqual(
                hook.resolve_cwd({"cwd": str(non_git), "workspacePaths": [str(non_git_2)]}),
                non_git.resolve(),
            )
            self.assertEqual(
                hook.resolve_cwd({"workspacePaths": [str(non_git_2)]}),
                non_git_2.resolve(),
            )
            self.assertEqual(hook.resolve_cwd({}), non_git_2.resolve())
        with mock.patch.dict(os.environ, {"CLAUDE_PROJECT_DIR": ""}):
            self.assertEqual(hook.resolve_cwd({}), Path.cwd().resolve())

    def test_multi_workspace_reviews_committed_changes(self) -> None:
        non_git = self.root / "non_git_first"
        non_git.mkdir()
        mw_payload = {
            "conversationId": "mw-conv-1",
            "workspacePaths": [str(non_git), str(self.repo)],
            "artifactDirectoryPath": str(self.artifacts),
            "cwd": str(non_git),
            "lastUserInput": "Implement Phase 4",
        }

        with mock.patch.object(hook, "REPO_ROOT", self.repo), mock.patch.dict(
            os.environ, {"CLAUDE_PROJECT_DIR": ""}
        ):
            hook.handle_session_start(mw_payload, self.cfg)
            state = hook.load_state("antigravity:mw-conv-1")
            self.assertTrue(state["baseline_head"])

            # Agent edits and commits & pushes before Stop (clean working tree)
            (self.repo / "src" / "main.rs").write_text("fn main() { let x = 42; }\n", encoding="utf-8")
            subprocess.run(["git", "add", "."], cwd=self.repo, check=True, capture_output=True)
            subprocess.run(
                ["git", "commit", "-m", "feat: phase 4"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )

            with mock.patch.object(
                hook,
                "run_reviewer",
                return_value=(True, "VERDICT: NEEDS_FIX\n- [NIT] src/main.rs:1 — unused x", ""),
            ) as m_rev:
                res = hook.handle_review(
                    dict(mw_payload, terminationReason="NO_TOOL_CALL", fullyIdle=True),
                    self.cfg,
                )
                m_rev.assert_called_once()
                self.assertIn("Committed Changes", m_rev.call_args[0][0])
            self.assertEqual(res["decision"], "continue")

    def test_track_lazily_sets_baseline_head_without_session_start(self) -> None:
        self._track("lazy-1")
        state = hook.load_state("antigravity:lazy-1")
        self.assertTrue(state["baseline_head"])

        (self.repo / "src" / "main.rs").write_text("fn main() { let y = 9; }\n", encoding="utf-8")
        subprocess.run(["git", "add", "."], cwd=self.repo, check=True, capture_output=True)
        subprocess.run(["git", "commit", "-m", "lazy commit"], cwd=self.repo, check=True, capture_output=True)

        with mock.patch.object(
            hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok", "")
        ) as m_rev:
            res = hook.handle_review(
                {
                    "conversationId": "lazy-1",
                    "cwd": str(self.repo),
                    "terminationReason": "NO_TOOL_CALL",
                    "fullyIdle": True,
                },
                self.cfg,
            )
            m_rev.assert_called_once()
            self.assertIn("Committed Changes", m_rev.call_args[0][0])
        self.assertEqual(res, {"decision": "allow"})

        # Subsequent Stop with no new changes must NOT re-review already-PASSed commits
        with mock.patch.object(hook, "run_reviewer") as m_rev_again:
            res2 = hook.handle_review(
                {
                    "conversationId": "lazy-1",
                    "cwd": str(self.repo),
                    "terminationReason": "NO_TOOL_CALL",
                    "fullyIdle": True,
                },
                self.cfg,
            )
            self.assertEqual(res2, {"decision": "allow"})
            m_rev_again.assert_not_called()

    def test_track_baseline_head_healing_rules(self) -> None:
        orig_branch = subprocess.run(
            ["git", "rev-parse", "--abbrev-ref", "HEAD"],
            cwd=self.repo,
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()
        initial_head = hook.get_git_head(self.repo)
        (self.repo / "src" / "main.rs").write_text("fn main() { let z = 1; }\n", encoding="utf-8")
        subprocess.run(["git", "add", "."], cwd=self.repo, check=True, capture_output=True)
        subprocess.run(["git", "commit", "-m", "second"], cwd=self.repo, check=True, capture_output=True)

        # Create a real empty orphan commit (exit code 1 from merge-base --is-ancestor)
        subprocess.run(["git", "checkout", "--orphan", "unrelated_branch"], cwd=self.repo, check=True, capture_output=True)
        subprocess.run(["git", "read-tree", "--empty"], cwd=self.repo, check=True, capture_output=True)
        subprocess.run(["git", "commit", "--allow-empty", "-m", "orphan"], cwd=self.repo, check=True, capture_output=True)
        unrelated_real = hook.get_git_head(self.repo)
        subprocess.run(["git", "checkout", "-f", orig_branch], cwd=self.repo, check=True, capture_output=True)

        with self.subTest("ancestor baseline stays unchanged"):
            hook.save_state("antigravity:anc-1", self._state(baseline_head=initial_head))
            self._track("anc-1")
            self.assertEqual(hook.load_state("antigravity:anc-1")["baseline_head"], initial_head)

        with self.subTest("non-empty edited_files prevents reset"):
            hook.save_state(
                "antigravity:dirty-1",
                self._state(baseline_head=unrelated_real, edited_files=["src/other.rs"]),
            )
            self._track("dirty-1")
            self.assertEqual(hook.load_state("antigravity:dirty-1")["baseline_head"], unrelated_real)

        with self.subTest("last_verdict NEEDS_FIX prevents reset even when edited_files is empty"):
            st_nf = self._state(baseline_head=unrelated_real)
            st_nf["last_verdict"] = "NEEDS_FIX"
            hook.save_state("antigravity:nf-1", st_nf)
            self._track("nf-1")
            self.assertEqual(hook.load_state("antigravity:nf-1")["baseline_head"], unrelated_real)

        with self.subTest("real unrelated orphan heals to current HEAD"):
            hook.save_state("antigravity:heal-real", self._state(baseline_head=unrelated_real))
            self._track("heal-real")
            self.assertEqual(
                hook.load_state("antigravity:heal-real")["baseline_head"],
                hook.get_git_head(self.repo),
            )

        with self.subTest("invalid SHA heals to current HEAD"):
            invalid_sha = "0000000000000000000000000000000000000000"
            hook.save_state("antigravity:heal-invalid", self._state(baseline_head=invalid_sha))
            self._track("heal-invalid")
            self.assertEqual(
                hook.load_state("antigravity:heal-invalid")["baseline_head"],
                hook.get_git_head(self.repo),
            )

        with self.subTest("existing non-commit tree SHA heals to current HEAD"):
            tree_sha = hook._rev_parse(self.repo, "HEAD^{tree}")
            self.assertTrue(tree_sha)
            hook.save_state("antigravity:heal-tree", self._state(baseline_head=tree_sha))
            self._track("heal-tree")
            self.assertEqual(
                hook.load_state("antigravity:heal-tree")["baseline_head"],
                hook.get_git_head(self.repo),
            )

        with self.subTest("amend with empty edited_files moves baseline_head to merge-base"):
            pre_amend_head = hook.get_git_head(self.repo)
            pre_amend_parent = subprocess.run(
                ["git", "rev-parse", "--verify", f"{pre_amend_head}^"],
                cwd=self.repo,
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip()
            hook.save_state("antigravity:amend-1", self._state(baseline_head=pre_amend_head))
            (self.repo / "src" / "main.rs").write_text("fn main() { let amended_tree = 1; }\n", encoding="utf-8")
            subprocess.run(
                ["git", "commit", "--amend", "-a", "-m", "amended"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            amended_head = hook.get_git_head(self.repo)
            self.assertNotEqual(pre_amend_head, amended_head)
            self._track("amend-1")
            self.assertEqual(hook.load_state("antigravity:amend-1")["baseline_head"], pre_amend_parent)

        orig_run_git = hook.run_git

        def _fake_merge_base(
            ret: subprocess.CompletedProcess[str] | None,
        ) -> Callable[..., subprocess.CompletedProcess[str] | None]:
            def _fn(
                cwd: Path, args: list[str], *a: Any, **kw: Any
            ) -> subprocess.CompletedProcess[str] | None:
                if args and args[0] == "merge-base":
                    return ret
                return orig_run_git(cwd, args, *a, **kw)

            return _fn

        with self.subTest("run_git None leaves baseline_head unchanged"):
            hook.save_state("antigravity:err-1", self._state(baseline_head=initial_head))
            with mock.patch.object(hook, "run_git", side_effect=_fake_merge_base(None)):
                self._track("err-1")
            self.assertEqual(hook.load_state("antigravity:err-1")["baseline_head"], initial_head)

        with self.subTest("merge-base 128 on existing object leaves baseline_head unchanged"):
            hook.save_state("antigravity:err-128", self._state(baseline_head=initial_head))
            res_128 = subprocess.CompletedProcess(["merge-base"], 128, "", "fatal: corrupt")
            with mock.patch.object(hook, "run_git", side_effect=_fake_merge_base(res_128)):
                self._track("err-128")
            self.assertEqual(hook.load_state("antigravity:err-128")["baseline_head"], initial_head)

        with self.subTest("merge-base exit 2 leaves baseline_head unchanged"):
            hook.save_state("antigravity:err-2", self._state(baseline_head=initial_head))
            res_2 = subprocess.CompletedProcess(["merge-base"], 2, "", "usage error")
            with mock.patch.object(hook, "run_git", side_effect=_fake_merge_base(res_2)):
                self._track("err-2")
            self.assertEqual(hook.load_state("antigravity:err-2")["baseline_head"], initial_head)

    def test_antigravity_continuation_same_input_and_injected_block_reason(self) -> None:
        cid = "cont-same"
        hook.handle_session_start(self._base_payload(conversationId=cid), self.cfg)

        r1 = self._review_round(cid, "fn main() { let a = 1; }\n", "VERDICT: NEEDS_FIX\n- [NIT] a=1")
        self.assertIn("round 1/5", r1["reason"])

        r2 = self._review_round(
            cid, "fn main() { let a = 2; }\n", "VERDICT: NEEDS_FIX\n- [NIT] a=2", executionNum=1
        )
        self.assertIn("round 2/5", r2["reason"])

        r3 = self._review_round(cid, "fn main() { let a = 3; }\n", "VERDICT: NEEDS_FIX\n- [NIT] a=3")
        self.assertIn("round 3/5", r3["reason"])

        # Antigravity putting the injected block reason into lastUserInput still continues
        r4 = self._review_round(
            cid,
            "fn main() { let a = 4; }\n",
            "VERDICT: NEEDS_FIX\n- [NIT] a=4",
            lastUserInput=r3["reason"],
        )
        self.assertIn("round 4/5", r4["reason"])

        # Extra unrelated payload fields alongside same lastUserInput still continue
        cid_ex = "cont-extra"
        hook.handle_session_start(self._base_payload(conversationId=cid_ex), self.cfg)
        self._review_round(
            cid_ex, "fn main() { let a = 15; }\n", "VERDICT: NEEDS_FIX\n- [NIT] a=15", lastUserInput="Prompt Extra"
        )
        r_extra = self._review_round(
            cid_ex,
            "fn main() { let a = 16; }\n",
            "VERDICT: NEEDS_FIX\n- [NIT] a=16",
            lastUserInput="Prompt Extra",
            stepIdx=99,
            last_assistant_message="changed",
            prompt="ignored",
        )
        self.assertIn("round 2/5", r_extra["reason"])

        # Alternating lastUserInput between original prompt and injected block reason keeps counting & hits cap
        cid_alt = "cont-alt"
        cfg_alt = dict(self.cfg, max_review_rounds=3)
        hook.handle_session_start(self._base_payload(conversationId=cid_alt), cfg_alt)
        r_alt1 = self._review_round(
            cid_alt,
            "fn main() { let alt = 1; }\n",
            "VERDICT: NEEDS_FIX\n- [NIT] alt=1",
            cfg=cfg_alt,
            lastUserInput="Original Prompt",
        )
        self.assertIn("round 1/3", r_alt1["reason"])
        r_alt2 = self._review_round(
            cid_alt,
            "fn main() { let alt = 2; }\n",
            "VERDICT: NEEDS_FIX\n- [NIT] alt=2",
            cfg=cfg_alt,
            lastUserInput=r_alt1["reason"],
        )
        self.assertIn("round 2/3", r_alt2["reason"])
        r_alt3 = self._review_round(
            cid_alt,
            "fn main() { let alt = 3; }\n",
            "VERDICT: NEEDS_FIX\n- [NIT] alt=3",
            cfg=cfg_alt,
            lastUserInput="Original Prompt",
        )
        self.assertIn("round 3/3", r_alt3["reason"])
        r_alt_cap = self._review_round(
            cid_alt,
            "fn main() { let alt = 4; }\n",
            "VERDICT: NEEDS_FIX\n- [NIT] alt=4",
            cfg=cfg_alt,
            lastUserInput=r_alt3["reason"],
        )
        self.assertEqual(r_alt_cap, {"decision": "allow"})

    def test_antigravity_continuation_resets_on_new_turn_signals(self) -> None:
        with self.subTest("different lastUserInput resets even when executionNum > 0"):
            cid = "cont-diff-1"
            hook.handle_session_start(self._base_payload(conversationId=cid), self.cfg)
            self._review_round(
                cid,
                "fn main() { let a = 4; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=4",
                lastUserInput="First",
            )
            r_diff = self._review_round(
                cid,
                "fn main() { let a = 44; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=44",
                executionNum=2,
                lastUserInput="New",
            )
            self.assertIn("round 1/5", r_diff["reason"])

        with self.subTest("explicit continuationActive=False resets"):
            cid = "cont-false-1"
            hook.handle_session_start(self._base_payload(conversationId=cid), self.cfg)
            self._review_round(
                cid,
                "fn main() { let a = 5; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=5",
                lastUserInput="Same",
            )
            r_false = self._review_round(
                cid,
                "fn main() { let a = 55; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=55",
                continuationActive=False,
                lastUserInput="Same",
            )
            self.assertIn("round 1/5", r_false["reason"])

        with self.subTest("no lastUserInput and no continuation flags resets"):
            cid = "cont-empty-1"
            hook.handle_session_start(self._base_payload(conversationId=cid), self.cfg)
            self._review_round(
                cid,
                "fn main() { let a = 6; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=6",
                lastUserInput="Some",
            )
            (self.repo / "src" / "main.rs").write_text(
                "fn main() { let a = 66; }\n", encoding="utf-8"
            )
            with mock.patch.object(
                hook,
                "run_reviewer",
                return_value=(True, "VERDICT: NEEDS_FIX\n- [NIT] a=66", ""),
            ):
                r_empty = hook.handle_review(
                    {
                        "conversationId": cid,
                        "workspacePaths": [str(self.repo)],
                        "cwd": str(self.repo),
                        "terminationReason": "NO_TOOL_CALL",
                        "fullyIdle": True,
                    },
                    self.cfg,
                )
            self.assertIn("round 1/5", r_empty["reason"])

        with self.subTest("same lastUserInput after PASS resets"):
            cid = "cont-pass-1"
            hook.handle_session_start(self._base_payload(conversationId=cid), self.cfg)
            self.assertEqual(
                self._review_round(
                    cid,
                    "fn main() { let a = 7; }\n",
                    "VERDICT: PASS\n- ok",
                    lastUserInput="Repeat",
                ),
                {"decision": "allow"},
            )
            r_after = self._review_round(
                cid,
                "fn main() { let a = 8; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=8",
                lastUserInput="Repeat",
            )
            self.assertIn("round 1/5", r_after["reason"])

        with self.subTest("no lastUserInput with executionNum=3 after PASS resets"):
            cid = "cont-noinput-pass"
            hook.handle_session_start(self._base_payload(conversationId=cid), self.cfg)
            self._review_round(cid, "fn main() { let a = 9; }\n", "VERDICT: PASS\n- ok")
            (self.repo / "src" / "main.rs").write_text(
                "fn main() { let a = 10; }\n", encoding="utf-8"
            )
            with mock.patch.object(
                hook,
                "run_reviewer",
                return_value=(True, "VERDICT: NEEDS_FIX\n- [NIT] a=10", ""),
            ):
                r_no_input = hook.handle_review(
                    {
                        "conversationId": cid,
                        "workspacePaths": [str(self.repo)],
                        "cwd": str(self.repo),
                        "terminationReason": "NO_TOOL_CALL",
                        "fullyIdle": True,
                        "executionNum": 3,
                    },
                    self.cfg,
                )
            self.assertIn("round 1/5", r_no_input["reason"])

        with self.subTest("executionNum=0 resets"):
            cid = "cont-ex0"
            hook.handle_session_start(self._base_payload(conversationId=cid), self.cfg)
            self._review_round(
                cid,
                "fn main() { let a = 11; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=11",
                executionNum=0,
                lastUserInput="X",
            )
            r_ex0 = self._review_round(
                cid,
                "fn main() { let a = 12; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=12",
                executionNum=0,
                lastUserInput="X",
            )
            self.assertIn("round 1/5", r_ex0["reason"])

        with self.subTest("NEEDS_FIX then reviewer error then same prompt resets"):
            cid = "cont-err"
            hook.handle_session_start(self._base_payload(conversationId=cid), self.cfg)
            self._review_round(
                cid,
                "fn main() { let a = 13; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=13",
                lastUserInput="Err",
            )
            self.assertEqual(
                self._review_round(
                    cid,
                    "fn main() { let a = 130; }\n",
                    "",
                    ok=False,
                    err="cli failed",
                    lastUserInput="Err",
                ),
                {"decision": "allow"},
            )
            r_after_err = self._review_round(
                cid,
                "fn main() { let a = 14; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=14",
                lastUserInput="Err",
            )
            self.assertIn("round 1/5", r_after_err["reason"])

        with self.subTest(
            "NEEDS_FIX then reviewer error then empty input with executionNum=1 resets"
        ):
            cid = "cont-err-empty"
            hook.handle_session_start(self._base_payload(conversationId=cid), self.cfg)
            self._review_round(
                cid,
                "fn main() { let a = 18; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=18",
                lastUserInput="ErrEmpty",
            )
            self.assertEqual(
                self._review_round(
                    cid,
                    "fn main() { let a = 180; }\n",
                    "",
                    ok=False,
                    err="cli failed",
                    lastUserInput="ErrEmpty",
                ),
                {"decision": "allow"},
            )
            r_after_err_empty = self._review_round(
                cid,
                "fn main() { let a = 19; }\n",
                "VERDICT: NEEDS_FIX\n- [NIT] a=19",
                executionNum=1,
            )
            self.assertIn("round 1/5", r_after_err_empty["reason"])

    def test_antigravity_reblock_unchanged_diff_with_new_prompt_caps_cleanly(self) -> None:
        cid = "reblock-cap"
        cfg_2 = dict(self.cfg, max_review_rounds=2)
        hook.handle_session_start(self._base_payload(conversationId=cid), cfg_2)
        r_init = self._review_round(
            cid,
            "fn main() { let a = 17; }\n",
            "VERDICT: NEEDS_FIX\n- [NIT] a=17",
            cfg=cfg_2,
            lastUserInput="Prompt A",
        )
        self.assertIn("round 1/2", r_init["reason"])

        with mock.patch.object(hook, "run_reviewer") as m_rev_none:
            payload_b = self._base_payload(
                conversationId=cid,
                terminationReason="NO_TOOL_CALL",
                fullyIdle=True,
                lastUserInput="Prompt B",
            )
            r_b1 = hook.handle_review(payload_b, cfg_2)
            self.assertIn("round 1/2", r_b1["reason"])
            r_b2 = hook.handle_review(payload_b, cfg_2)
            self.assertIn("round 2/2", r_b2["reason"])
            r_b_cap = hook.handle_review(payload_b, cfg_2)
            self.assertEqual(r_b_cap, {"decision": "allow"})
            m_rev_none.assert_not_called()

    def test_handle_review_heals_stale_baseline_after_amend_without_track(self) -> None:
        with self.subTest("message-only amend does not re-call reviewer"):
            hook.handle_session_start(self._base_payload(), self.cfg)
            (self.repo / "src" / "main.rs").write_text(
                "fn main() { let x = 1; }\n", encoding="utf-8"
            )
            subprocess.run(["git", "add", "."], cwd=self.repo, check=True, capture_output=True)
            subprocess.run(
                ["git", "commit", "-m", "c1"], cwd=self.repo, check=True, capture_output=True
            )
            with mock.patch.object(hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok", "")):
                self.assertEqual(
                    hook.handle_review(
                        self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                        self.cfg,
                    ),
                    {"decision": "allow"},
                )

            subprocess.run(
                ["git", "commit", "--amend", "--allow-empty", "-m", "msg only"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            with mock.patch.object(hook, "run_reviewer") as m_rev_msg:
                self.assertEqual(
                    hook.handle_review(
                        self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                        self.cfg,
                    ),
                    {"decision": "allow"},
                )
                m_rev_msg.assert_not_called()

        with self.subTest("shell amend with code edit reviews via merge-base"):
            (self.repo / "src" / "main.rs").write_text(
                "fn main() { let x = 99; /* shell amend */ }\n", encoding="utf-8"
            )
            subprocess.run(
                ["git", "commit", "--amend", "-a", "-m", "amended via shell"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            with mock.patch.object(
                hook, "run_reviewer", return_value=(True, "VERDICT: NEEDS_FIX\n- [NIT] x=99", "")
            ) as m_rev:
                res = hook.handle_review(
                    self._base_payload(terminationReason="NO_TOOL_CALL", fullyIdle=True),
                    self.cfg,
                )
                m_rev.assert_called_once()
                self.assertIn("Committed Changes", m_rev.call_args[0][0])
                self.assertIn("shell amend", m_rev.call_args[0][0])
            self.assertEqual(res["decision"], "continue")

        with self.subTest("tracked edit then amend heals despite non-empty edited_files"):
            cid_amend = "amend-tracked"
            hook.handle_session_start(self._base_payload(conversationId=cid_amend), self.cfg)
            self._track(cid_amend)
            (self.repo / "src" / "main.rs").write_text(
                "fn main() { let amended_with_track = 1; }\n", encoding="utf-8"
            )
            subprocess.run(
                ["git", "commit", "--amend", "-a", "-m", "amended with track"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )

            with mock.patch.object(
                hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok", "")
            ) as m_rev_amend:
                res_amend = hook.handle_review(
                    self._base_payload(
                        conversationId=cid_amend,
                        terminationReason="NO_TOOL_CALL",
                        fullyIdle=True,
                    ),
                    self.cfg,
                )
                self.assertEqual(res_amend, {"decision": "allow"})
                m_rev_amend.assert_called_once()
                prompt_text = m_rev_amend.call_args[0][0]
                self.assertIn("Committed Changes", prompt_text)
                self.assertIn("amended_with_track", prompt_text)
            self.assertEqual(
                hook.load_state(f"antigravity:{cid_amend}")["baseline_head"],
                hook.get_git_head(self.repo),
            )

        with self.subTest("shell amend then track other file still reviews amended commit"):
            cid_amend_track = "amend-then-track"
            hook.handle_session_start(self._base_payload(conversationId=cid_amend_track), self.cfg)
            (self.repo / "src" / "main.rs").write_text(
                "fn main() { let shell_amended_then_tracked = 1; }\n", encoding="utf-8"
            )
            subprocess.run(
                ["git", "commit", "--amend", "-a", "-m", "shell amend before track"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            other_file = self.repo / "src" / "other.rs"
            other_file.write_text("pub fn helper() {}\n", encoding="utf-8")
            self._track(cid_amend_track, other_file)
            with mock.patch.object(
                hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok", "")
            ) as m_rev_at:
                res_at = hook.handle_review(
                    self._base_payload(
                        conversationId=cid_amend_track,
                        terminationReason="NO_TOOL_CALL",
                        fullyIdle=True,
                    ),
                    self.cfg,
                )
                self.assertEqual(res_at, {"decision": "allow"})
                m_rev_at.assert_called_once()
                self.assertIn("shell_amended_then_tracked", m_rev_at.call_args[0][0])

        with self.subTest("amend then commit on same branch reviews both commits"):
            cid_ac = "amend-then-commit"
            hook.handle_session_start(self._base_payload(conversationId=cid_ac), self.cfg)
            (self.repo / "src" / "main.rs").write_text(
                "fn main() { let amend_then_commit_c1 = 1; }\n", encoding="utf-8"
            )
            subprocess.run(
                ["git", "commit", "--amend", "-a", "-m", "c1 amended"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            (self.repo / "src" / "follow.rs").write_text(
                "pub fn amend_then_commit_c2() {}\n", encoding="utf-8"
            )
            subprocess.run(
                ["git", "add", "src/follow.rs"], cwd=self.repo, check=True, capture_output=True
            )
            subprocess.run(
                ["git", "commit", "-m", "c2 follow"], cwd=self.repo, check=True, capture_output=True
            )
            with mock.patch.object(
                hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok", "")
            ) as m_rev_ac:
                res_ac = hook.handle_review(
                    self._base_payload(
                        conversationId=cid_ac,
                        terminationReason="NO_TOOL_CALL",
                        fullyIdle=True,
                    ),
                    self.cfg,
                )
                self.assertEqual(res_ac, {"decision": "allow"})
                m_rev_ac.assert_called_once()
                prompt_ac = m_rev_ac.call_args[0][0]
                self.assertIn("Committed Changes", prompt_ac)
                self.assertIn("amend_then_commit_c1", prompt_ac)
                self.assertIn("amend_then_commit_c2", prompt_ac)
            self.assertEqual(
                hook.load_state(f"antigravity:{cid_ac}")["baseline_head"],
                hook.get_git_head(self.repo),
            )

        with self.subTest("amend then commit then force-push on same branch reviews both commits"):
            cid_acp = "amend-then-commit-pushed"
            cur_br = subprocess.run(
                ["git", "rev-parse", "--abbrev-ref", "HEAD"],
                cwd=self.repo,
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip()
            bare_remote = Path(self.tmp.name) / "bare-remote.git"
            subprocess.run(
                ["git", "init", "--bare", str(bare_remote)],
                check=True,
                capture_output=True,
            )
            subprocess.run(
                ["git", "remote", "add", "origin", str(bare_remote)],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            subprocess.run(
                ["git", "push", "-u", "origin", cur_br],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )

            hook.handle_session_start(self._base_payload(conversationId=cid_acp), self.cfg)
            (self.repo / "src" / "main.rs").write_text(
                "fn main() { let amend_push_c1 = 1; }\n", encoding="utf-8"
            )
            subprocess.run(
                ["git", "commit", "--amend", "-a", "-m", "c1 amended pushed"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            (self.repo / "src" / "follow_pushed.rs").write_text(
                "pub fn amend_push_c2() {}\n", encoding="utf-8"
            )
            subprocess.run(
                ["git", "add", "src/follow_pushed.rs"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            subprocess.run(
                ["git", "commit", "-m", "c2 follow pushed"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            subprocess.run(
                ["git", "push", "-f", "origin", f"HEAD:{cur_br}"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )

            with mock.patch.object(
                hook, "run_reviewer", return_value=(True, "VERDICT: PASS\n- ok", "")
            ) as m_rev_acp:
                res_acp = hook.handle_review(
                    self._base_payload(
                        conversationId=cid_acp,
                        terminationReason="NO_TOOL_CALL",
                        fullyIdle=True,
                    ),
                    self.cfg,
                )
                self.assertEqual(res_acp, {"decision": "allow"})
                m_rev_acp.assert_called_once()
                prompt_acp = m_rev_acp.call_args[0][0]
                self.assertIn("Committed Changes", prompt_acp)
                self.assertIn("amend_push_c1", prompt_acp)
                self.assertIn("amend_push_c2", prompt_acp)
            self.assertEqual(
                hook.load_state(f"antigravity:{cid_acp}")["baseline_head"],
                hook.get_git_head(self.repo),
            )

        with self.subTest("pull --rebase onto own remote tracking ref resets to HEAD without upstream leak"):
            cid_pr = "pull-rebase-own-remote"
            cur_br_pr = subprocess.run(
                ["git", "rev-parse", "--abbrev-ref", "HEAD"],
                cwd=self.repo,
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip()
            # Reuses `origin` bare remote configured in the previous subtest
            subprocess.run(
                ["git", "push", "-f", "-u", "origin", cur_br_pr],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )

            second_clone = Path(self.tmp.name) / "second-clone"
            subprocess.run(
                ["git", "clone", "-b", cur_br_pr, str(bare_remote), str(second_clone)],
                check=True,
                capture_output=True,
            )
            subprocess.run(
                ["git", "config", "user.name", "Teammate"],
                cwd=second_clone,
                check=True,
                capture_output=True,
            )
            subprocess.run(
                ["git", "config", "user.email", "teammate@example.com"],
                cwd=second_clone,
                check=True,
                capture_output=True,
            )
            (second_clone / "remote_teammate.txt").write_text(
                "REMOTE_TEAMMATE_ONLY\n", encoding="utf-8"
            )
            subprocess.run(
                ["git", "add", "remote_teammate.txt"],
                cwd=second_clone,
                check=True,
                capture_output=True,
            )
            subprocess.run(
                ["git", "commit", "-m", "teammate upstream commit"],
                cwd=second_clone,
                check=True,
                capture_output=True,
            )
            subprocess.run(
                ["git", "push", "origin", cur_br_pr],
                cwd=second_clone,
                check=True,
                capture_output=True,
            )

            (self.repo / "src" / "local_s1.rs").write_text(
                "pub fn local_s1() {}\n", encoding="utf-8"
            )
            subprocess.run(
                ["git", "add", "src/local_s1.rs"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            subprocess.run(
                ["git", "commit", "-m", "local s1"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            hook.handle_session_start(self._base_payload(conversationId=cid_pr), self.cfg)
            subprocess.run(
                ["git", "pull", "--rebase"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )

            with mock.patch.object(hook, "run_reviewer") as m_rev_pr:
                res_pr = hook.handle_review(
                    self._base_payload(
                        conversationId=cid_pr,
                        terminationReason="NO_TOOL_CALL",
                        fullyIdle=True,
                    ),
                    self.cfg,
                )
                self.assertEqual(res_pr, {"decision": "allow"})
                m_rev_pr.assert_not_called()

        with self.subTest("rebase onto upstream branch resets to HEAD without upstream leak"):
            cid_reb = "rebase-no-upstream-leak"
            orig_br = subprocess.run(
                ["git", "rev-parse", "--abbrev-ref", "HEAD"],
                cwd=self.repo,
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip()
            subprocess.run(
                ["git", "checkout", "-b", "upstream_new"],
                cwd=self.repo,
                check=True,
                capture_output=True,
            )
            (self.repo / "upstream.txt").write_text("UPSTREAM_ONLY\n", encoding="utf-8")
            subprocess.run(
                ["git", "add", "upstream.txt"], cwd=self.repo, check=True, capture_output=True
            )
            subprocess.run(
                ["git", "commit", "-m", "upstream"], cwd=self.repo, check=True, capture_output=True
            )
            subprocess.run(
                ["git", "checkout", orig_br], cwd=self.repo, check=True, capture_output=True
            )

            # Start session on S1 (child of base) so S1 -> rebase onto upstream_new makes S1 non-ancestor of HEAD
            (self.repo / "src" / "main.rs").write_text(
                "fn main() { let s1 = 1; }\n", encoding="utf-8"
            )
            subprocess.run(
                ["git", "add", "src/main.rs"], cwd=self.repo, check=True, capture_output=True
            )
            subprocess.run(["git", "commit", "-m", "s1"], cwd=self.repo, check=True, capture_output=True)
            hook.handle_session_start(self._base_payload(conversationId=cid_reb), self.cfg)
            subprocess.run(
                ["git", "rebase", "upstream_new"], cwd=self.repo, check=True, capture_output=True
            )

            with mock.patch.object(hook, "run_reviewer") as m_rev_reb:
                res_reb = hook.handle_review(
                    self._base_payload(
                        conversationId=cid_reb,
                        terminationReason="NO_TOOL_CALL",
                        fullyIdle=True,
                    ),
                    self.cfg,
                )
                self.assertEqual(res_reb, {"decision": "allow"})
                m_rev_reb.assert_not_called()


if __name__ == "__main__":
    unittest.main()
