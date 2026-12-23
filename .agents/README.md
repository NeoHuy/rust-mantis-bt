# AI Code Review Hook (Multi-Agent: Antigravity, Codex, Claude Code, Cursor)

Kiến trúc **1 Core Engine + Thin Manifests**: toàn bộ logic review, prompt, `max_review_rounds`, `include_nits` nằm tập trung tại `.agents/scripts/ai_code_review.py` và `.agents/ai-review-config.json`. Các AI Agent khác nhau chỉ cần một manifest mỏng trỏ về cùng script này.

## Các AI Agent được hỗ trợ

| AI Agent | Manifest | Cách `Stop` yêu cầu sửa tiếp | Reviewer mặc định (`reviewer_by_runtime`) |
| :--- | :--- | :--- | :--- |
| **Antigravity** | `.agents/hooks.json` | `{"decision": "continue", "reason": "..."}` | `claude` |
| **Codex CLI** | `.codex/hooks.json` | `{"decision": "block", "reason": "..."}` | `claude` |
| **Claude Code** | `.claude/settings.json` | `{"decision": "block", "reason": "..."}` | `codex` *(cross-model)* |
| **Cursor** | `.cursor/hooks.json` | `{"followup_message": "..."}` | `claude` |

> **Lưu ý cho Codex CLI:** Lần đầu sử dụng hook trên workspace mới, mở Codex CLI và chạy `/hooks` để trust file `.codex/hooks.json`.

## Cách hoạt động

1. **`SessionStart`** (`session-start`): Lưu baseline git diff và `baseline_head` khi bắt đầu phiên để các thay đổi có sẵn trước đó không bị review nhầm ở các lượt chỉ hỏi-đáp.
   - *Lazy baseline ở `PostToolUse` và `Stop`:* Nếu `SessionStart` chưa chạy, `PostToolUse` sẽ tự chụp `baseline_head` ở lần sửa file đầu tiên (còn `Stop`-time lazy baseline chỉ áp dụng cho các lượt sau; commit tạo bằng shell trước lần chụp đầu tiên sẽ không được review).
   - *Tự động reset khi baseline không còn là ancestor:* Khi lượt review trước không phải `NEEDS_FIX`, cả `PostToolUse` và `Stop` đều áp dụng chung:
     - Nếu là `amend` (`merge-base` trùng với parent của baseline cũ và `HEAD^`): lùi `baseline_head` về `merge-base` để review lại commit vừa sửa (trừ khi chỉ sửa commit message với tree không đổi, khi đó tiến về `HEAD`). Nếu sau `amend` lại tạo thêm commit mới trên cùng nhánh (mọi commit trong `merge-base..HEAD` chỉ thuộc nhánh hiện tại và commit đầu tiên là commit đã amend có cùng tác giả và ngày tác giả với baseline cũ), vẫn lùi về `merge-base` để review cả commit đã amend lẫn các commit nối tiếp.
     - Nếu là rebase hoặc nhánh không liên quan và chưa có file sửa đang chờ: reset về `HEAD` để không kéo commit upstream vào review (lưu ý: các commit tạo bằng shell trước đó trong cùng lượt chưa được review cũng sẽ được bỏ qua).
2. **`PostToolUse` / `afterFileEdit`** (`track`): Theo dõi các file được agent chỉnh sửa (hỗ trợ cả `toolCall.args`, `tool_input`, `apply_patch`, và `file_path` của Cursor), bỏ qua artifact, file ngoài workspace và `ignore_patterns`.
3. **`Stop` / `stop`** (`review`): Khi agent kết thúc lượt và có thay đổi code mới (bao gồm cả thay đổi chưa commit lẫn các commit đã tạo trong phiên `baseline_head..HEAD`):
   - Trong phiên multi-workspace, hook tự chọn workspace theo thứ tự ưu tiên: `cwd` là Git repo → workspace thuộc repo chứa thư mục `.agents/` → workspace Git bất kỳ → `CLAUDE_PROJECT_DIR` (Git) → fallback non-Git.
   - Gom `git status`, `git diff`, `git diff baseline_head..HEAD` (các commit trong phiên), và nội dung file mới tạo.
   - Gọi AI reviewer CLI tương ứng với `AI_REVIEW_HOOK_ACTIVE=1` để chống đệ quy.
   - Lưu báo cáo đầy đủ vào `<artifactDirectoryPath>/ai-code-review.md` (hoặc `<TMPDIR>/agy-ai-review-<uid>/<hash>-report.md` nếu runtime không có `artifactDirectoryPath`).
   - Nếu reviewer trả về `VERDICT: NEEDS_FIX`: chặn dừng và yêu cầu agent tự sửa toàn bộ finding (kể cả `LOW`/`NIT`, tối đa `max_review_rounds = 5` vòng/lượt).
   - Nếu `VERDICT: PASS` hoặc gặp lỗi CLI/timeout: fail-open cho phép dừng.

## Cấu hình & Đổi Model / Provider

Chỉnh sửa file `.agents/ai-review-config.json`:

- **Đổi reviewer theo từng runtime (`reviewer_by_runtime`)** (mặc định chỉ cần khai báo ngoại lệ `claude -> codex`, còn lại kế thừa `provider`/`model` cấp trên):
  ```json
  {
    "provider": "claude",
    "model": "",
    "reviewer_by_runtime": {
      "claude": { "provider": "codex", "model": "" }
    }
  }
  ```
- **Dùng CLI tùy chỉnh (`custom`):**
  ```json
  {
    "provider": "custom",
    "model": "my-model",
    "custom_command": ["my-cli", "--model", "{model}", "-p"]
  }
  ```

### Biến môi trường ghi đè nhanh

- `AI_REVIEW_DISABLED=1`: Tạm tắt hook trên mọi runtime.
- `AI_REVIEW_PROVIDER=claude|codex|custom`: Ghi đè provider (ưu tiên cao hơn `reviewer_by_runtime`).
- `AI_REVIEW_MODEL=<model>`: Ghi đè model.
- `AI_REVIEW_MAX_ROUNDS=<n>`: Đổi số vòng review tối đa (mặc định `5`).
- `AI_REVIEW_INCLUDE_NITS=0|1`: Bật/tắt chế độ bắt buộc sửa cả lỗi nhỏ (`LOW`/`NIT`), mặc định `1` (`true`).
- `AI_REVIEW_TIMEOUT=<seconds>`: Đổi timeout gọi CLI.

## Kiểm thử

```bash
python3 -B -m unittest discover -s .agents/scripts -p 'test_*.py' -v
```
