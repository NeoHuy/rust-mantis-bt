# rust-mantis-bt

A fast, lightweight, and modern **Mantis Bug Tracker (MantisBT)** clone implemented in **Rust** using **Axum**, **SQLite (rusqlite)**, and **Tokio**.

---

## Features

- **Core Issue Tracking**: Complete MantisBT lifecycle (reproducibility, severity, priority, status workflow, bugnotes, history, and attachments).
- **Project & Category Management**: Hierarchical subprojects, categories, project versions, and inheritance.
- **Role-Based Access Control (RBAC)**: Strict 6-tier permissions matching MantisBT:
  - `Viewer (10)`: Read-only access to public issues.
  - `Reporter (25)`: Report bugs, update own bugs, add notes, create API tokens.
  - `Updater (40)`: Edit existing issues.
  - `Developer (55)`: Handle issues, assign assignees, view private issues.
  - `Manager (70)`: Delete issues, close issues, manage project settings.
  - `Administrator (90)`: System-wide governance, plugins, and global token oversight.
- **REST API**: JSON REST endpoints compatible with MantisBT API clients.
- **Native Model Context Protocol (MCP) Server**: Built-in Server-Sent Events (SSE) and HTTP protocol support allowing AI models (Antigravity, Claude Desktop, Cursor, Windsurf, etc.) to securely interact with MantisBT.

---

## Quick Start

### Prerequisites
- [Rust toolchain](https://www.rust-lang.org/) (Rust 1.75+ recommended)

### Running the Server
```bash
cargo run
```
By default, the server listens on `http://127.0.0.1:3000` with the SQLite database stored at `./mantis.db`.

You can configure address, base URL, and database path via environment variables:
```bash
export MANTIS_ADDR="0.0.0.0:3000"
export MANTIS_BASE_URL="http://127.0.0.1:3000"
export MANTIS_DB_PATH="/path/to/mantis.db"
cargo run
```

Default administrator credentials:
- **Username**: `administrator`
- **Password**: `root`

---

## REST API and display preferences

Download the [OpenAPI document](assets/openapi.json) at `GET /openapi.json`. Send a personal access token in the `Authorization: Bearer <token>` header. Non-streaming JSON GET responses up to 8 MiB include an ETag, except file downloads. Reuse that value in `If-None-Match` to receive HTTP 304 when the representation is unchanged. Access checks run on every request.

The login page, navigation, issue forms, preferences, administration and reporting screens support English and Vietnamese through the browser’s `Accept-Language` setting. English is the fallback. Under **My Account → Preferences**, select a timezone for web timestamps. Date-only fields and RSS keep their original semantics. The binary embeds timezone transitions from 1970 through 2100. Run `python3 scripts/build_timezones.py` on a system with updated IANA tzdata to refresh the table before rebuilding. Unknown zones and dates outside the table use UTC.

### MantisBT issue XML

Use the **XmlImportExport** plugin in MantisBT PHP to export issues. On the Rust server, choose an existing destination project and link custom fields with matching names and types first. Set `BASE_URL` and `TOKEN` for the relevant server before each request.

```sh
# Export the first batch from Rust project 7, or use a PHP plugin export.
curl --fail --show-error -D headers.txt -H "Authorization: Bearer $TOKEN" \
  "$BASE_URL/api/rest/issues/xml?project_id=7&limit=100" -o issues.xml

# Import into Rust project 12 using an administrator token.
curl --fail-with-body -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/xml" --data-binary @issues.xml \
  "$BASE_URL/api/rest/issues/xml?project_id=12"
```

- Export respects project and issue visibility, private notes and custom field read access. Omit `project_id` to export across visible projects. Use `GET /api/rest/issues/{id}/xml` for one issue. For more batches, pass the returned `X-Next-After-Id` header as `after_id` until the header is absent. Use a smaller `limit` for large attachments.
- Each import creates new issue IDs in one transaction. Review the JSON ID mapping and warnings. **Importing the same file twice creates duplicates.** Duplicate links resolve only within the same document. Unknown authors fall back to the importer and unavailable handlers are left unassigned. Attachments are stored in SQLite with the importer as uploader.
- Each UTF-8 document is limited to 1,000 issues and 10 MiB by default. Configure `MANTIS_XML_MAX_BYTES` for the byte limit and `MANTIS_EXPORT_MAX_ROWS` to lower the batch size. Normal attachment filename and size restrictions apply.
- Tested against MantisBT 2.28.4 format 1. This transfers issue data, notes, due dates, custom field values and attachments. It excludes account and project creation, original history, tags, monitors, other relationships, sponsorships, profile IDs, projection and ETA. When importing into PHP, select the correct project and verify custom field IDs match the source because that plugin writes by ID.

### Issue attachments

Issue creation accepts a `files` array of objects with `name` and Base64 `content`. Both file list and single-file requests return JSON with Base64 content. For a direct download use `GET /api/rest/issues/{id}/files/{file_id}?format=raw`.

## Model Context Protocol (MCP) Setup Guide

`rust-mantis-bt` includes an embedded MCP server providing an SSE transport endpoint (`/mcp/sse`) and JSON-RPC 2.0 message handler (`/mcp/messages`).

### 1. Generate an API Token

Every AI connection is **strictly bound to a specific user**. The AI assistant will act under that user's identity and will inherit 100% of their permissions and project restrictions.

You can create an API Token using either of the following methods:

#### Option A: Via Command Line (CLI)
Generate a token directly from terminal without logging into the web browser:
```bash
cargo run -- create-token --user <username> --name "AI Assistant"
```
*(Note: The user must have Reporter level 25 or higher).*

#### Option B: Via Web UI
1. Log in to the MantisBT web interface (`http://127.0.0.1:3000`).
2. Navigate to **API Tokens** (`/api_tokens_page`).
3. Enter a token name (e.g. `Claude-Desktop` or `Cursor-AI`) and click **Create API Token**.
4. Copy the generated 64-hex token string.

---

### 2. Configure Your AI Client

#### A. Antigravity / Cursor / Windsurf / Roo-Code
Add the server to your client's MCP configuration (e.g., in `mcp_servers` or settings) with the `Authorization` header:

```json
{
  "mcpServers": {
    "mantis": {
      "url": "http://127.0.0.1:3000/mcp/sse",
      "headers": {
        "Authorization": "Bearer YOUR_API_TOKEN"
      }
    }
  }
}
```

#### B. Claude Desktop
Add the following to your `claude_desktop_config.json`:
- **macOS**: `~/Library/Application Support/Claude/claude_desktop_config.json`
- **Windows**: `%APPDATA%\Claude\claude_desktop_config.json`

Using `mcp-proxy` with the authorization header:
```json
{
  "mcpServers": {
    "mantis": {
      "command": "npx",
      "args": [
        "-y",
        "mcp-proxy",
        "--headers",
        "Authorization: Bearer YOUR_API_TOKEN",
        "http://127.0.0.1:3000/mcp/sse"
      ]
    }
  }
}
```

> **Security Note:** Passing raw API tokens in the URL query parameter (`?token=...`) is disabled by default to prevent tokens from leaking into web proxy logs and server access logs. If needed for local testing, it can be enabled by setting `MANTIS_ALLOW_QUERY_TOKEN=1`.

---

### 3. Available MCP Tools

Once connected, your AI assistant will automatically discover the following 19 tools:

| Tool Name | Description | Key Parameters | Required Role |
| :--- | :--- | :--- | :--- |
| **`whoami`** | Returns the authenticated user's ID, username, and role. | None | Reporter (25+) |
| **`list_projects`** | Lists all projects accessible to the user. | None | Viewer (10+) |
| **`get_project_metadata`**| Returns project categories and version definitions. | `project_id` | Viewer (10+) |
| **`search_issues`** | Search/filter issues by project, status, keyword, handler. | `project_id`, `search`, `status`, `limit`, `page` | Viewer (10+) |
| **`get_issue`** | Retrieve notes, tags, visible relationships, readable custom fields and attachments (`filename`, `download_url`, `date_added`; use `list_issue_attachments` for more details; download with header `Authorization: Bearer <API token>`, using the same token as MCP). | `issue_id` | Viewer (10+); Dev (55+) for private bugs |
| **`create_issue`** | Report a new issue. Auto-assigns `reporter_id = user.id`. | `project_id`, `category_id`, `summary`, `description` | Reporter (25+) |
| **`update_issue`** | Update status, handler, priority, severity, or summary. | `issue_id`, `status`, `handler_id`, `priority` | Updater (40+) / Dev (55+) / Mgr (70+) |
| **`add_issue_note`** | Add a comment/bugnote. Auto-records user as author. | `issue_id`, `text`, `view_state`, `time_tracking` | Reporter (25+) |
| **`list_tags`** | List tag definitions. | None | Viewer |
| **`attach_issue_tag`** | Attach a tag by ID or name. | `issue_id`, `tag_id` or `tag_name` | Reporter |
| **`detach_issue_tag`** | Remove a tag association. | `issue_id`, `tag_id` | Reporter for own tags, Developer for others |
| **`add_issue_relationship`** | Link visible issues. | `issue_id`, `target_issue_id`, `relationship_type` | Developer |
| **`delete_issue_relationship`** | Remove a link. | `relationship_id` | Developer |
| **`list_filters`** | List saved searches. | `project_id` | Filter visibility rules |
| **`run_filter`** | Execute a saved search. | `filter_id` | Filter and issue visibility rules |
| **`save_filter`** | Save a search. | `name`, `project_id`, `is_public` | Reporter, Manager for public filters |
| **`delete_filter`** | Delete a saved search. | `filter_id` | Owner or authorized administrator |
| **`list_issue_attachments`** | List attachment metadata including `download_url`. | `issue_id` | Issue visibility rules |
| **`get_attachment_metadata`** | Inspect attachment metadata including `download_url` without downloading it. | `attachment_id` | Issue visibility rules |

---

### 4. RBAC & Security Principles in MCP

- **Identity Attribution**: All issues and bugnotes created by the AI have `reporter_id` automatically set to the user ID owning the token.
- **Least Privilege**: If an AI assistant tries to perform an action unauthorized for the user's role (such as a Reporter trying to close a ticket or view another team's private project), the MCP server rejects the call gracefully with `isError: true` and an explanatory message.
- **Admin Oversight**: Administrators (`access_level = 90`) can view all tokens across the system at `/api_tokens_page` and revoke any token immediately.

---

## Testing

Run the automated test suite:
```bash
cargo test
```
All unit tests and integration tests (including REST API, tokens, and MCP SSE) will execute against an in-memory SQLite database.

---

## License

GNU General Public License v2.0 (matching MantisBT license).
