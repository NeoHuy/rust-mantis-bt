use crate::db::Db;
use crate::mcp::protocol::{CallToolResult, ToolDefinition};
use crate::models::{
    sort_bugs, AccessLevel, Bug, BugFile, BugFilter, BugUpdate, CustomFieldType, RelationshipType,
    User, FILTER_MATCH_ALL, FILTER_MATCH_ANY,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const ALLOWED_FILTER_SORT_KEYS: &[&str] = &[
    "id",
    "priority",
    "severity",
    "status",
    "summary",
    "resolution",
    "reproducibility",
    "view_state",
    "date_submitted",
    "due_date",
    "last_updated",
];

pub fn all_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "whoami".to_string(),
            description: "Get details of the currently authenticated user whose identity and permissions this session operates under.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "list_projects".to_string(),
            description: "List all projects accessible to the current user with their ID, name, status, and view state.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "get_project_metadata".to_string(),
            description: "Get categories, versions, and metadata available for a project.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "project_id": {
                        "type": "integer",
                        "description": "The unique ID of the project"
                    }
                },
                "required": ["project_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "search_issues".to_string(),
            description: "Search and filter issues by project, status, handler, reporter, tag, or keyword across accessible projects.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "integer", "description": "Filter by project ID" },
                    "status": { "type": "integer", "description": "Filter by status (e.g. 10: new, 50: assigned, 80: resolved, 90: closed)" },
                    "priority": { "type": "integer", "description": "Filter by priority (10: none, 20: low, 30: normal, 40: high, 50: urgent, 60: immediate)" },
                    "severity": { "type": "integer", "description": "Filter by severity (10: feature, 20: trivial, 30: text, 40: tweak, 50: minor, 60: major, 70: crash, 80: block)" },
                    "handler_id": { "type": "integer", "description": "Filter by assigned user ID" },
                    "reporter_id": { "type": "integer", "description": "Filter by reporting user ID" },
                    "tag_id": { "type": "integer", "description": "Filter by attached tag ID" },
                    "search": { "type": "string", "description": "Keyword search across summary and description" },
                    "limit": { "type": "integer", "description": "Max results to return (default: 25, max: 100)" },
                    "page": { "type": "integer", "description": "Page number starting at 1 (default: 1)" }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "get_issue".to_string(),
            description: "Get complete details of a specific issue, including description, steps to reproduce, additional info, bugnotes, tags, relationships, custom fields, and attachments (each with filename, download_url, and date_added; use list_issue_attachments for more details; download with header 'Authorization: Bearer <API token>', using the same token as MCP).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "issue_id": {
                        "type": "integer",
                        "description": "The unique ID of the issue"
                    }
                },
                "required": ["issue_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "create_issue".to_string(),
            description: "Report a new issue in a project. Automatically records the authenticated user as the reporter.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "integer", "description": "Target project ID" },
                    "category_id": { "type": "integer", "description": "Category ID within the project" },
                    "summary": { "type": "string", "description": "Short summary of the bug/task" },
                    "description": { "type": "string", "description": "Detailed description of the issue" },
                    "priority": { "type": "integer", "description": "Priority (10: none, 20: low, 30: normal, 40: high, 50: urgent, 60: immediate)" },
                    "severity": { "type": "integer", "description": "Severity (10: feature, 20: trivial, 30: text, 40: tweak, 50: minor, 60: major, 70: crash, 80: block)" },
                    "reproducibility": { "type": "integer", "description": "Reproducibility (10: always, 30: sometimes, 50: random, 70: not tried, 90: unable to reproduce, 100: N/A)" },
                    "steps_to_reproduce": { "type": "string", "description": "Step-by-step reproduction instructions" },
                    "additional_information": { "type": "string", "description": "Additional context or system info" },
                    "view_state": { "type": "integer", "description": "View state (10: public, 50: private)" }
                },
                "required": ["project_id", "category_id", "summary", "description"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "update_issue".to_string(),
            description: "Update an existing issue's status, resolution, handler, priority, severity, or summary.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "issue_id": { "type": "integer", "description": "ID of the issue to update" },
                    "status": { "type": "integer", "description": "New status (10: new, 20: feedback, 30: acknowledged, 40: confirmed, 50: assigned, 80: resolved, 90: closed)" },
                    "resolution": { "type": "integer", "description": "Resolution code (10: open, 20: fixed, 30: reopened, 40: unable to duplicate, 50: not fixable, 60: duplicate, 70: not a bug, 80: suspended, 90: won't fix)" },
                    "handler_id": { "type": "integer", "description": "User ID to assign issue to (requires Developer 55+)" },
                    "priority": { "type": "integer", "description": "Updated priority" },
                    "severity": { "type": "integer", "description": "Updated severity" },
                    "summary": { "type": "string", "description": "Updated summary" }
                },
                "required": ["issue_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "add_issue_note".to_string(),
            description: "Add a comment/bugnote to an existing issue. Automatically records the authenticated user as the author.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "issue_id": { "type": "integer", "description": "ID of the issue" },
                    "text": { "type": "string", "description": "Content of the note" },
                    "view_state": { "type": "integer", "description": "Note visibility (10: public, 50: private - private requires Developer 55+)" },
                    "time_tracking": { "type": "integer", "description": "Time spent in minutes (optional)" }
                },
                "required": ["issue_id", "text"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "list_tags".to_string(),
            description: "List all tags with their ID, name, description, and attached issue count.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "attach_issue_tag".to_string(),
            description: "Attach a tag to an issue by tag_id or by tag_name (creating the tag if it does not exist). Requires Reporter (25+) access.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "issue_id": { "type": "integer", "description": "ID of the issue to tag" },
                    "tag_id": { "type": "integer", "description": "ID of an existing tag to attach (mutually exclusive with tag_name)" },
                    "tag_name": { "type": "string", "description": "Name of a tag to attach or create (mutually exclusive with tag_id)" }
                },
                "required": ["issue_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "detach_issue_tag".to_string(),
            description: "Detach a tag from an issue. Requires Developer (55+) access, or Reporter (25+) access if the current user attached the tag.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "issue_id": { "type": "integer", "description": "ID of the issue" },
                    "tag_id": { "type": "integer", "description": "ID of the tag to detach" }
                },
                "required": ["issue_id", "tag_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "add_issue_relationship".to_string(),
            description: "Create a relationship between two issues. Requires Developer (55+) access on the source issue and view access to the target issue.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "issue_id": { "type": "integer", "description": "Source issue ID" },
                    "target_issue_id": { "type": "integer", "description": "Destination issue ID" },
                    "relationship_type": {
                        "type": "integer",
                        "description": "Relationship type (0: related to, 1: duplicate of, 2: has duplicate, 3: blocks, 4: blocked by, 5: parent of, 6: child of)"
                    }
                },
                "required": ["issue_id", "target_issue_id", "relationship_type"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "delete_issue_relationship".to_string(),
            description: "Delete an existing issue relationship by its relationship_id. Requires Developer (55+) access on the source issue.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "relationship_id": { "type": "integer", "description": "Unique ID of the relationship" }
                },
                "required": ["relationship_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "list_filters".to_string(),
            description: "List saved issue filters visible to the current user (personal filters and public filters for accessible projects).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "integer", "description": "Optional project ID to filter by (0 or omitted for all accessible projects)" }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "run_filter".to_string(),
            description: "Execute a saved issue filter by filter_id and return paginated matching issues.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "filter_id": { "type": "integer", "description": "ID of the saved filter to execute" },
                    "project_id": { "type": "integer", "description": "Optional project ID override" },
                    "limit": { "type": "integer", "description": "Max results to return (default: 25, max: 100)" },
                    "page": { "type": "integer", "description": "Page number starting at 1 (default: 1)" }
                },
                "required": ["filter_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "save_filter".to_string(),
            description: "Save a new issue filter. Requires Reporter (25+) access; saving a public filter requires Manager (70+) access.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Name of the saved filter (1-64 characters)" },
                    "project_id": { "type": "integer", "description": "Scope to a project ID (0 or omitted for All Projects)" },
                    "is_public": { "type": "boolean", "description": "Whether other users can see this filter (requires Manager 70+)" },
                    "match_type": { "type": "integer", "description": "Combinator (0: MATCH ALL, 1: MATCH ANY)" },
                    "status": { "type": "integer", "description": "Filter by status" },
                    "statuses": { "type": "array", "items": { "type": "integer" }, "description": "Filter by multiple statuses" },
                    "priority": { "type": "integer", "description": "Filter by priority" },
                    "severity": { "type": "integer", "description": "Filter by severity" },
                    "category_id": { "type": "integer", "description": "Filter by category ID" },
                    "reporter_id": { "type": "integer", "description": "Filter by reporter user ID" },
                    "handler_id": { "type": "integer", "description": "Filter by handler user ID" },
                    "tag_id": { "type": "integer", "description": "Filter by tag ID" },
                    "search": { "type": "string", "description": "Keyword search" },
                    "sort": { "type": "string", "description": "Sort column (id, priority, severity, status, summary, resolution, reproducibility, view_state, date_submitted, due_date, last_updated)" },
                    "dir": { "type": "string", "description": "Sort direction ('asc' or 'desc')" }
                },
                "required": ["name"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "delete_filter".to_string(),
            description: "Delete a saved filter by filter_id. Private filters require owner or Admin (90+); public filters require owner or Manager (70+).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "filter_id": { "type": "integer", "description": "ID of the saved filter to delete" }
                },
                "required": ["filter_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "list_issue_attachments".to_string(),
            description: "List attachment metadata (ID, filename, size, MIME type, title, description, upload date, uploader ID, and download_url) for an issue. Download download_url with header 'Authorization: Bearer <API token>' (same token used for MCP).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "issue_id": { "type": "integer", "description": "ID of the issue" }
                },
                "required": ["issue_id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "get_attachment_metadata".to_string(),
            description: "Get metadata for a specific issue attachment by attachment_id (filename, size, MIME type, title, description, upload date, uploader ID, and download_url). Download download_url with header 'Authorization: Bearer <API token>' (same token used for MCP).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "attachment_id": { "type": "integer", "description": "Unique ID of the attachment" }
                },
                "required": ["attachment_id"],
                "additionalProperties": false
            }),
        },
    ]
}

fn serialize_issue_summary(b: Bug) -> Value {
    json!({
        "id": b.id,
        "project_id": b.project_id,
        "summary": b.summary,
        "status": b.status,
        "priority": b.priority,
        "severity": b.severity,
        "reporter_id": b.reporter_id,
        "handler_id": b.handler_id,
        "date_submitted": b.date_submitted,
        "last_updated": b.last_updated,
        "view_state": b.view_state
    })
}

fn attachment_download_url(f: &BugFile, base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    format!(
        "{base}/api/rest/issues/{}/files/{}?format=raw",
        f.bug_id, f.id
    )
}

fn serialize_issue_attachment(f: BugFile, base_url: &str) -> Value {
    let download_url = attachment_download_url(&f, base_url);
    json!({
        "filename": f.filename,
        "download_url": download_url,
        "date_added": f.date_added
    })
}

fn serialize_attachment_meta(f: BugFile, base_url: &str) -> Value {
    let download_url = attachment_download_url(&f, base_url);
    json!({
        "id": f.id,
        "issue_id": f.bug_id,
        "filename": f.filename,
        "filesize": f.filesize,
        "file_type": f.file_type,
        "title": f.title,
        "description": f.description,
        "date_added": f.date_added,
        "user_id": f.user_id,
        "download_url": download_url
    })
}

fn parse_pagination(args: &Value) -> Result<(usize, usize, usize), CallToolResult> {
    let limit = match args.get("limit") {
        None | Some(Value::Null) => 25,
        Some(v) => match v.as_u64() {
            Some(n) if n > 0 => n.min(100) as usize,
            _ => {
                let msg = "Parameter 'limit' must be a positive integer";
                return Err(CallToolResult::error(msg));
            }
        },
    };
    let page = match args.get("page") {
        None | Some(Value::Null) => 1,
        Some(v) => match v.as_u64() {
            Some(p) if p > 0 => usize::try_from(p).unwrap_or(usize::MAX),
            _ => {
                let msg = "Parameter 'page' must be a positive integer";
                return Err(CallToolResult::error(msg));
            }
        },
    };
    let offset = page.saturating_sub(1).saturating_mul(limit);
    Ok((page, limit, offset))
}

fn effective_access(db: &Db, user: &User, project_id: i64) -> Result<i32, CallToolResult> {
    db.effective_access_level(user, project_id)
        .map_err(|e| CallToolResult::error(format!("Database error: {}", e)))
}

fn parse_positive_i64(args: &Value, field: &str) -> Result<i64, CallToolResult> {
    match args.get(field).and_then(|v| v.as_i64()) {
        Some(id) if id > 0 => Ok(id),
        Some(_) => Err(CallToolResult::error(format!(
            "Parameter '{}' must be greater than 0",
            field
        ))),
        None => Err(CallToolResult::error(format!(
            "Missing or invalid required parameter: {}",
            field
        ))),
    }
}

fn try_load_viewable_bug(
    db: &Db,
    user: &User,
    issue_id: i64,
) -> Result<Option<(Bug, i32)>, CallToolResult> {
    let bug = match db.get_bug(issue_id) {
        Ok(Some(b)) => b,
        Ok(None) => return Ok(None),
        Err(e) => return Err(CallToolResult::error(format!("Database error: {}", e))),
    };

    let eff = effective_access(db, user, bug.project_id)?;
    if !Db::can_view_bug(user.id, eff, &bug) {
        return Ok(None);
    }
    Ok(Some((bug, eff)))
}

fn load_viewable_bug(db: &Db, user: &User, issue_id: i64) -> Result<(Bug, i32), CallToolResult> {
    match try_load_viewable_bug(db, user, issue_id)? {
        Some(res) => Ok(res),
        None => Err(CallToolResult::error(format!(
            "Issue #{} not found",
            issue_id
        ))),
    }
}

fn filter_manager_access(db: &Db, user: &User, project_id: i64) -> Result<i32, CallToolResult> {
    if project_id > 0 {
        effective_access(db, user, project_id)
    } else {
        Ok(user.access_level)
    }
}

fn has_filter_reporter_access(
    db: &Db,
    user: &User,
    project_id: i64,
) -> Result<bool, CallToolResult> {
    if project_id > 0 {
        Ok(effective_access(db, user, project_id)? >= 25)
    } else if user.access_level >= 25 {
        Ok(true)
    } else {
        let projects = db
            .list_visible_projects(user)
            .map_err(|e| CallToolResult::error(format!("Database error: {}", e)))?;
        for (p, _) in projects {
            if p.enabled != 0 && effective_access(db, user, p.id)? >= 25 {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn sanitize_bug_filter_custom_fields(db: &Db, user: &User, bf: &mut BugFilter) {
    let eff_pid = bf.project_id.unwrap_or(0);
    let allowed_cf_ids: HashSet<i64> = db
        .list_accessible_custom_fields_for_user(user, eff_pid)
        .unwrap_or_default()
        .into_iter()
        .filter(|cf| cf.filter_by != 0)
        .map(|cf| cf.id)
        .collect();
    bf.retain_custom_fields(&allowed_cf_ids);
}

pub fn dispatch_tool_call(db: &Db, user: &User, name: &str, raw_args: Value) -> CallToolResult {
    let args = match raw_args {
        Value::Null => json!({}),
        Value::Object(_) => raw_args,
        _ => return CallToolResult::error("Tool arguments must be a JSON object"),
    };

    match name {
        "whoami" => {
            let access_level_name = AccessLevel::from_i32(user.access_level)
                .map(|a| a.as_str().to_string())
                .unwrap_or_else(|| "unknown".to_string());
            let data = json!({
                "user_id": user.id,
                "username": user.username,
                "real_name": user.realname,
                "email": user.email,
                "access_level": user.access_level,
                "access_level_name": access_level_name
            });
            CallToolResult::ok_json(&data)
        }

        "list_projects" => {
            let projects = match db.list_visible_projects(user) {
                Ok(p) => p,
                Err(e) => return CallToolResult::error(format!("Failed to list projects: {}", e)),
            };
            let out: Vec<Value> = projects
                .into_iter()
                .map(|(p, depth)| {
                    json!({
                        "id": p.id,
                        "name": p.name,
                        "status": p.status,
                        "enabled": p.enabled == 1,
                        "view_state": p.view_state,
                        "description": p.description,
                        "depth": depth
                    })
                })
                .collect();
            CallToolResult::ok_json(&out)
        }

        "get_project_metadata" => {
            let project_id = match args.get("project_id").and_then(|v| v.as_i64()) {
                Some(id) if id > 0 => id,
                _ => return CallToolResult::error("Project ID must be greater than 0"),
            };

            let eff = match effective_access(db, user, project_id) {
                Ok(lvl) => lvl,
                Err(err_res) => return err_res,
            };
            if eff < 10 {
                return CallToolResult::error(format!(
                    "Permission Denied: Viewer (10) or higher access required on project {}",
                    project_id
                ));
            }

            let categories = db
                .list_categories_for_project(project_id)
                .unwrap_or_default();
            let versions = db.list_versions(project_id).unwrap_or_default();

            let data = json!({
                "project_id": project_id,
                "categories": categories.into_iter().map(|c| json!({ "id": c.id, "name": c.name })).collect::<Vec<_>>(),
                "versions": versions.into_iter().map(|v| json!({ "id": v.id, "version": v.version, "released": v.released == 1 })).collect::<Vec<_>>()
            });
            CallToolResult::ok_json(&data)
        }

        "search_issues" => {
            let project_id = args.get("project_id").and_then(|v| v.as_i64());
            if let Some(pid) = project_id {
                let eff = match effective_access(db, user, pid) {
                    Ok(lvl) => lvl,
                    Err(err_res) => return err_res,
                };
                if eff < 10 {
                    return CallToolResult::error(format!(
                        "Permission Denied: Viewer (10) or higher access required on project {}",
                        pid
                    ));
                }
            }

            let tag_id = match args.get("tag_id") {
                None | Some(Value::Null) => None,
                Some(raw_tid) => match raw_tid.as_i64() {
                    Some(tid) if tid > 0 => Some(tid),
                    _ => return CallToolResult::error("Parameter 'tag_id' must be greater than 0"),
                },
            };

            let (page, limit, offset) = match parse_pagination(&args) {
                Ok(p) => p,
                Err(err_res) => return err_res,
            };

            let filter = BugFilter {
                project_id,
                search: args
                    .get("search")
                    .and_then(|v| v.as_str())
                    .map(String::from),
                status: args
                    .get("status")
                    .and_then(|v| v.as_i64())
                    .map(|s| s as i32),
                priority: args
                    .get("priority")
                    .and_then(|v| v.as_i64())
                    .map(|p| p as i32),
                severity: args
                    .get("severity")
                    .and_then(|v| v.as_i64())
                    .map(|s| s as i32),
                reporter_id: args.get("reporter_id").and_then(|v| v.as_i64()),
                handler_id: args.get("handler_id").and_then(|v| v.as_i64()),
                tag_id,
                ..Default::default()
            };

            let bugs = match db.filter_bugs(&filter, user) {
                Ok(b) => b,
                Err(e) => return CallToolResult::error(format!("Failed to search issues: {}", e)),
            };

            let total = bugs.len();
            let paged_bugs: Vec<Value> = bugs
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(serialize_issue_summary)
                .collect();

            let data = json!({
                "total": total,
                "page": page,
                "limit": limit,
                "issues": paged_bugs
            });
            CallToolResult::ok_json(&data)
        }

        "get_issue" => {
            let issue_id = match parse_positive_i64(&args, "issue_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };

            let (_bug, eff) = match load_viewable_bug(db, user, issue_id) {
                Ok(res) => res,
                Err(err_res) => return err_res,
            };

            let full = match db.get_bug_full(issue_id) {
                Ok(Some(f)) => f,
                _ => return CallToolResult::error("Failed to load full issue details"),
            };

            let notes = db.list_bugnotes(issue_id, eff).unwrap_or_default();
            let notes_json: Vec<Value> = notes
                .into_iter()
                .map(|n| {
                    json!({
                        "id": n.id,
                        "reporter_id": n.reporter_id,
                        "text": n.note,
                        "view_state": n.view_state,
                        "date_submitted": n.date_submitted,
                        "time_tracking": n.time_tracking
                    })
                })
                .collect();

            let tags_json: Vec<Value> = db
                .list_bug_tags(issue_id)
                .unwrap_or_default()
                .into_iter()
                .map(|t| {
                    json!({
                        "id": t.tag_id,
                        "name": t.tag_name,
                        "user_id": t.user_id,
                        "date_attached": t.date_attached
                    })
                })
                .collect();

            let raw_rels = db.list_bug_relationships(issue_id).unwrap_or_default();
            let dest_ids: Vec<i64> = raw_rels.iter().map(|r| r.destination_bug_id).collect();
            let dest_bugs = db.get_bugs_by_ids(&dest_ids).unwrap_or_default();
            let mut proj_eff_cache: HashMap<i64, i32> = HashMap::new();
            let mut relationships_json: Vec<Value> = Vec::new();
            for r in raw_rels {
                let Some(dest_bug) = dest_bugs.get(&r.destination_bug_id) else {
                    continue;
                };
                let dest_eff = match proj_eff_cache.get(&dest_bug.project_id) {
                    Some(&lvl) => lvl,
                    None => {
                        let lvl = match effective_access(db, user, dest_bug.project_id) {
                            Ok(l) => l,
                            Err(err_res) => return err_res,
                        };
                        proj_eff_cache.insert(dest_bug.project_id, lvl);
                        lvl
                    }
                };
                if !Db::can_view_bug(user.id, dest_eff, dest_bug) {
                    continue;
                }
                let rel_name = RelationshipType::from_i32(r.relationship_type)
                    .map(|t| t.as_str())
                    .unwrap_or("unknown");
                relationships_json.push(json!({
                    "id": r.id,
                    "source_bug_id": r.source_bug_id,
                    "destination_bug_id": r.destination_bug_id,
                    "relationship_type": r.relationship_type,
                    "relationship_type_name": rel_name
                }));
            }

            let custom_fields_json: Vec<Value> = db
                .get_custom_field_values_for_bug(issue_id)
                .unwrap_or_default()
                .into_iter()
                .filter(|cf| eff >= cf.access_level_r)
                .map(|cf| {
                    let type_name = CustomFieldType::from_i32(cf.field_type)
                        .map(|t| t.as_str())
                        .unwrap_or("unknown");
                    json!({
                        "field_id": cf.field_id,
                        "field_name": cf.field_name,
                        "field_type": cf.field_type,
                        "field_type_name": type_name,
                        "value": cf.value
                    })
                })
                .collect();

            let base_url = db.base_url();
            let attachments_json: Vec<Value> = db
                .list_bug_files(issue_id)
                .unwrap_or_default()
                .into_iter()
                .map(|f| serialize_issue_attachment(f, base_url))
                .collect();

            let data = json!({
                "id": full.bug.id,
                "project_id": full.bug.project_id,
                "category_id": full.bug.category_id,
                "summary": full.bug.summary,
                "description": full.description,
                "steps_to_reproduce": full.steps_to_reproduce,
                "additional_information": full.additional_information,
                "status": full.bug.status,
                "resolution": full.bug.resolution,
                "priority": full.bug.priority,
                "severity": full.bug.severity,
                "reproducibility": full.bug.reproducibility,
                "reporter_id": full.bug.reporter_id,
                "handler_id": full.bug.handler_id,
                "view_state": full.bug.view_state,
                "date_submitted": full.bug.date_submitted,
                "last_updated": full.bug.last_updated,
                "notes": notes_json,
                "tags": tags_json,
                "relationships": relationships_json,
                "custom_fields": custom_fields_json,
                "attachments": attachments_json
            });
            CallToolResult::ok_json(&data)
        }

        "create_issue" => {
            let project_id = match args.get("project_id").and_then(|v| v.as_i64()) {
                Some(id) if id > 0 => id,
                _ => return CallToolResult::error("Project ID must be greater than 0"),
            };
            let category_id = match args.get("category_id").and_then(|v| v.as_i64()) {
                Some(id) if id > 0 => id,
                _ => return CallToolResult::error("Category ID must be greater than 0"),
            };
            let summary = match args.get("summary").and_then(|v| v.as_str()) {
                Some(s) if !s.trim().is_empty() => s.trim(),
                _ => return CallToolResult::error("Missing or empty required parameter: summary"),
            };
            let description = match args.get("description").and_then(|v| v.as_str()) {
                Some(d) if !d.trim().is_empty() => d.trim(),
                _ => {
                    return CallToolResult::error(
                        "Missing or empty required parameter: description",
                    )
                }
            };

            let eff = match effective_access(db, user, project_id) {
                Ok(lvl) => lvl,
                Err(err_res) => return err_res,
            };
            if eff < 25 {
                return CallToolResult::error(format!(
                    "Permission Denied: Reporter (25) or higher access required to create issues on project {} (your level: {})",
                    project_id, eff
                ));
            }

            let categories = db.list_effective_categories(project_id).unwrap_or_default();
            if !categories.iter().any(|c| c.id == category_id) {
                return CallToolResult::error(format!(
                    "Category #{} not found or does not belong to project #{}",
                    category_id, project_id
                ));
            }

            let priority = args.get("priority").and_then(|v| v.as_i64()).unwrap_or(30) as i32;
            let severity = args.get("severity").and_then(|v| v.as_i64()).unwrap_or(50) as i32;
            let reproducibility = args
                .get("reproducibility")
                .and_then(|v| v.as_i64())
                .unwrap_or(10) as i32;
            let steps = args
                .get("steps_to_reproduce")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let add_info = args
                .get("additional_information")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let view_state = args
                .get("view_state")
                .and_then(|v| v.as_i64())
                .unwrap_or(10) as i32;

            let mentions = crate::models::collect_mentions(&[description, steps, add_info]);

            match db.create_bug_with_mentions(
                project_id,
                user.id,
                category_id,
                summary,
                description,
                steps,
                add_info,
                priority,
                severity,
                reproducibility,
                "",
                "",
                "",
                "",
                view_state,
                &mentions,
            ) {
                Ok(bug_id) => {
                    if !mentions.is_empty() {
                        let context_text = crate::models::combine_context(
                            summary,
                            &[description, steps, add_info],
                        );
                        if let Err(e) =
                            db.notify_bug_mentions(bug_id, user.id, &mentions, false, &context_text)
                        {
                            eprintln!("[mcp] failed to notify mentions on issue create: {}", e);
                        }
                    }

                    let data = json!({
                        "issue_id": bug_id,
                        "project_id": project_id,
                        "reporter_id": user.id,
                        "summary": summary,
                        "status": 10
                    });
                    CallToolResult::ok_json(&data)
                }
                Err(e) => CallToolResult::error(format!("Failed to create issue: {}", e)),
            }
        }

        "update_issue" => {
            let issue_id = match args.get("issue_id").and_then(|v| v.as_i64()) {
                Some(id) => id,
                None => return CallToolResult::error("Missing required parameter: issue_id"),
            };

            let (bug, eff) = match load_viewable_bug(db, user, issue_id) {
                Ok(res) => res,
                Err(err_res) => return err_res,
            };

            let thresholds = db.get_workflow_thresholds(bug.project_id, 0);
            let transitions = db.get_workflow_transitions(bug.project_id, 0);
            let can_edit = eff >= thresholds.update_bug
                || (eff >= thresholds.report_bug && bug.reporter_id == user.id);
            if !can_edit {
                return CallToolResult::error(format!(
                    "Permission Denied: Insufficient access to update issue #{} (your level: {})",
                    issue_id, eff
                ));
            }

            let handler_id_opt = args.get("handler_id").and_then(|v| v.as_i64());
            if handler_id_opt.is_some() && eff < thresholds.assign_bug {
                return CallToolResult::error(format!(
                    "Permission Denied: Insufficient access to assign handler on issue #{} (your level: {})",
                    issue_id, eff
                ));
            }

            // Validate status transition permission BEFORE making any updates to prevent partial writes
            let status_opt = args
                .get("status")
                .and_then(|v| v.as_i64())
                .map(|s| s as i32);

            if let Some(st) = status_opt {
                if !transitions.is_transition_allowed(bug.status, st) {
                    return CallToolResult::error(format!(
                        "Workflow Error: Status transition from {} to {} is not allowed",
                        bug.status, st
                    ));
                }
                let required_level = transitions.min_access_for_status(bug.status, st, &thresholds);

                if eff < required_level {
                    return CallToolResult::error(format!(
                        "Permission Denied: Access level {} required for status transition to {} (your level: {})",
                        required_level, st, eff
                    ));
                }
            }

            let mut update = BugUpdate::default();
            let mut has_field_updates = false;

            if let Some(h) = handler_id_opt {
                update.handler_id = Some(h);
                has_field_updates = true;
            }
            if let Some(p) = args.get("priority").and_then(|v| v.as_i64()) {
                update.priority = Some(p as i32);
                has_field_updates = true;
            }
            if let Some(s) = args.get("severity").and_then(|v| v.as_i64()) {
                update.severity = Some(s as i32);
                has_field_updates = true;
            }
            if let Some(sm) = args.get("summary").and_then(|v| v.as_str()) {
                update.summary = Some(sm.to_string());
                has_field_updates = true;
            }

            if has_field_updates {
                if let Err(e) = db.update_bug_fields(issue_id, user.id, update) {
                    return CallToolResult::error(format!("Failed to update issue fields: {}", e));
                }
            }

            if let Some(st) = status_opt {
                let res = args
                    .get("resolution")
                    .and_then(|v| v.as_i64())
                    .map(|r| r as i32)
                    .unwrap_or(bug.resolution);
                if let Err(e) = db.change_bug_status(issue_id, user.id, st, res, None) {
                    return CallToolResult::error(format!("Failed to update issue status: {}", e));
                }
            }

            let data = json!({
                "issue_id": issue_id,
                "updated": true
            });
            CallToolResult::ok_json(&data)
        }

        "add_issue_note" => {
            let issue_id = match args.get("issue_id").and_then(|v| v.as_i64()) {
                Some(id) => id,
                None => return CallToolResult::error("Missing required parameter: issue_id"),
            };
            let text = match args.get("text").and_then(|v| v.as_str()) {
                Some(t) if !t.trim().is_empty() => t.trim(),
                _ => return CallToolResult::error("Missing or empty required parameter: text"),
            };

            let (bug, eff) = match load_viewable_bug(db, user, issue_id) {
                Ok(res) => res,
                Err(err_res) => return err_res,
            };
            let thresholds = db.get_workflow_thresholds(bug.project_id, 0);
            if eff < thresholds.bugnote_add {
                return CallToolResult::error(format!(
                    "Permission Denied: Insufficient access to add bugnotes to issue #{}",
                    issue_id
                ));
            }

            let view_state = args
                .get("view_state")
                .and_then(|v| v.as_i64())
                .unwrap_or(10) as i32;
            if view_state == 50 && eff < thresholds.view_private_bugnote {
                return CallToolResult::error(
                    "Permission Denied: Insufficient access to create private notes",
                );
            }
            let raw_time = args
                .get("time_tracking")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let time_tracking = if raw_time > 0 {
                if eff < 55 {
                    return CallToolResult::error(
                        "Permission Denied: Developer (55) or higher required to record time tracking",
                    );
                }
                crate::models::clamp_time_tracking_minutes(raw_time)
            } else {
                0
            };

            let mentions = crate::models::collect_mentions(&[text]);
            match db.add_bugnote_with_time_and_mentions(
                issue_id,
                user.id,
                text,
                view_state,
                time_tracking,
                &mentions,
            ) {
                Ok(note_id) => {
                    if !mentions.is_empty() {
                        if let Err(e) = db.notify_bug_mentions(
                            issue_id,
                            user.id,
                            &mentions,
                            view_state == crate::models::VIEW_STATE_PRIVATE,
                            text,
                        ) {
                            eprintln!("[mcp] failed to notify mentions on add_note: {}", e);
                        }
                    }

                    let data = json!({
                        "note_id": note_id,
                        "issue_id": issue_id,
                        "reporter_id": user.id
                    });
                    CallToolResult::ok_json(&data)
                }
                Err(e) => CallToolResult::error(format!("Failed to add note: {}", e)),
            }
        }

        "list_tags" => {
            if user.access_level < 10 {
                return CallToolResult::error(
                    "Permission Denied: Viewer (10) or higher access required to list tags",
                );
            }
            let tags = match db.list_tags_for_user(user) {
                Ok(t) => t,
                Err(e) => return CallToolResult::error(format!("Failed to list tags: {}", e)),
            };
            let out: Vec<Value> = tags
                .into_iter()
                .map(|(t, count)| {
                    json!({
                        "id": t.id,
                        "name": t.name,
                        "description": t.description,
                        "issue_count": count,
                        "date_created": t.date_created,
                        "date_updated": t.date_updated
                    })
                })
                .collect();
            CallToolResult::ok_json(&json!({ "tags": out }))
        }

        "attach_issue_tag" => {
            let issue_id = match parse_positive_i64(&args, "issue_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };

            let tag_id_arg = args.get("tag_id").filter(|v| !v.is_null());
            let tag_name_arg = args.get("tag_name").filter(|v| !v.is_null());
            if tag_id_arg.is_some() && tag_name_arg.is_some() {
                return CallToolResult::error("Provide either 'tag_id' or 'tag_name', not both");
            }
            if tag_id_arg.is_none() && tag_name_arg.is_none() {
                return CallToolResult::error("Must provide either 'tag_id' or 'tag_name'");
            }

            let (bug, eff) = match load_viewable_bug(db, user, issue_id) {
                Ok(res) => res,
                Err(err_res) => return err_res,
            };

            if eff < 25 {
                return CallToolResult::error(format!(
                    "Permission Denied: Reporter (25) or higher access required to attach tags on project {} (your level: {})",
                    bug.project_id, eff
                ));
            }

            let (resolved_tag_id, resolved_tag_name) = if tag_id_arg.is_some() {
                let tid = match parse_positive_i64(&args, "tag_id") {
                    Ok(id) => id,
                    Err(err_res) => return err_res,
                };
                match db.get_tag_by_id(tid) {
                    Ok(Some(t)) => (t.id, t.name),
                    Ok(None) => return CallToolResult::error(format!("Tag #{} not found", tid)),
                    Err(e) => return CallToolResult::error(format!("Database error: {}", e)),
                }
            } else {
                let raw_name = match tag_name_arg.and_then(|v| v.as_str()) {
                    Some(s) => s.trim(),
                    None => {
                        return CallToolResult::error(
                            "Parameter 'tag_name' must be a non-empty string",
                        )
                    }
                };
                if raw_name.is_empty() {
                    return CallToolResult::error("Tag name cannot be empty");
                }
                if raw_name.chars().count() > 64 {
                    return CallToolResult::error("Tag name must be 64 characters or fewer");
                }
                if raw_name.contains(',') || raw_name.chars().any(|c| c.is_control()) {
                    return CallToolResult::error(
                        "Tag name cannot contain commas or control characters",
                    );
                }

                match db.get_tag_by_name(raw_name) {
                    Ok(Some(t)) => (t.id, t.name),
                    Ok(None) => match db.create_tag(user.id, raw_name, "") {
                        Ok(new_id) => (new_id, raw_name.to_string()),
                        Err(e) => {
                            let msg = format!("Failed to create tag: {}", e);
                            return CallToolResult::error(msg);
                        }
                    },
                    Err(e) => return CallToolResult::error(format!("Database error: {}", e)),
                }
            };

            match db.attach_tag_to_bug(issue_id, resolved_tag_id, user.id) {
                Ok(()) => CallToolResult::ok_json(&json!({
                    "issue_id": issue_id,
                    "tag_id": resolved_tag_id,
                    "tag_name": resolved_tag_name,
                    "attached": true
                })),
                Err(e) => CallToolResult::error(format!("Failed to attach tag: {}", e)),
            }
        }

        "detach_issue_tag" => {
            let issue_id = match parse_positive_i64(&args, "issue_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };
            let tag_id = match parse_positive_i64(&args, "tag_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };

            let (bug, eff) = match load_viewable_bug(db, user, issue_id) {
                Ok(res) => res,
                Err(err_res) => return err_res,
            };

            if eff < 25 {
                return CallToolResult::error(format!(
                    "Permission Denied: Reporter (25) or higher access required to detach tags on project {} (your level: {})",
                    bug.project_id, eff
                ));
            }

            let bug_tags = match db.list_bug_tags(issue_id) {
                Ok(bt) => bt,
                Err(e) => return CallToolResult::error(format!("Database error: {}", e)),
            };
            let Some(attached) = bug_tags.iter().find(|bt| bt.tag_id == tag_id) else {
                return CallToolResult::error(format!(
                    "Tag #{} is not attached to issue #{}",
                    tag_id, issue_id
                ));
            };

            let attached_by_me = attached.user_id == user.id;
            if eff < 55 && !attached_by_me {
                return CallToolResult::error(
                    "Permission Denied: Developer (55) or higher access required to detach tags attached by other users",
                );
            }

            match db.detach_tag_from_bug(issue_id, tag_id, user.id) {
                Ok(()) => CallToolResult::ok_json(&json!({
                    "issue_id": issue_id,
                    "tag_id": tag_id,
                    "detached": true
                })),
                Err(e) => CallToolResult::error(format!("Failed to detach tag: {}", e)),
            }
        }

        "add_issue_relationship" => {
            let issue_id = match parse_positive_i64(&args, "issue_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };
            let target_issue_id = match parse_positive_i64(&args, "target_issue_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };
            if issue_id == target_issue_id {
                return CallToolResult::error("An issue cannot have a relationship with itself");
            }

            let rel_type_i32 = match args.get("relationship_type").and_then(|v| v.as_i64()) {
                Some(rt) if i32::try_from(rt).is_ok() => rt as i32,
                _ => {
                    return CallToolResult::error(
                        "Missing or invalid required parameter: relationship_type",
                    )
                }
            };
            let Some(rel_type) = RelationshipType::from_i32(rel_type_i32) else {
                return CallToolResult::error("Invalid relationship_type: must be between 0 and 6");
            };

            let (bug, eff) = match load_viewable_bug(db, user, issue_id) {
                Ok(res) => res,
                Err(err_res) => return err_res,
            };
            if eff < 55 {
                return CallToolResult::error(format!(
                    "Permission Denied: Developer (55) or higher access required to manage relationships on project {} (your level: {})",
                    bug.project_id, eff
                ));
            }

            match try_load_viewable_bug(db, user, target_issue_id) {
                Ok(Some(_)) => {}
                Ok(None) => {
                    return CallToolResult::error(format!(
                        "Target issue #{} not found",
                        target_issue_id
                    ))
                }
                Err(err_res) => return err_res,
            }

            let existing = db.list_bug_relationships(issue_id).unwrap_or_default();
            if existing.iter().any(|r| {
                r.destination_bug_id == target_issue_id && r.relationship_type == rel_type_i32
            }) {
                return CallToolResult::error(format!(
                    "Relationship already exists between issue #{} and issue #{}",
                    issue_id, target_issue_id
                ));
            }

            if let Err(e) = db.add_bug_relationship(issue_id, target_issue_id, rel_type_i32) {
                return CallToolResult::error(format!("Failed to add relationship: {}", e));
            }

            let created_id = db
                .list_bug_relationships(issue_id)
                .unwrap_or_default()
                .into_iter()
                .rev()
                .find(|r| {
                    r.destination_bug_id == target_issue_id && r.relationship_type == rel_type_i32
                })
                .map(|r| r.id);

            CallToolResult::ok_json(&json!({
                "relationship_id": created_id,
                "issue_id": issue_id,
                "target_issue_id": target_issue_id,
                "relationship_type": rel_type_i32,
                "relationship_type_name": rel_type.as_str(),
                "created": true
            }))
        }

        "delete_issue_relationship" => {
            let relationship_id = match parse_positive_i64(&args, "relationship_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };

            let rel = match db.get_bug_relationship_by_id(relationship_id) {
                Ok(Some(r)) => r,
                Ok(None) => {
                    return CallToolResult::error(format!(
                        "Relationship #{} not found",
                        relationship_id
                    ))
                }
                Err(e) => return CallToolResult::error(format!("Database error: {}", e)),
            };

            let (bug, eff) = match try_load_viewable_bug(db, user, rel.source_bug_id) {
                Ok(Some(res)) => res,
                Ok(None) => {
                    return CallToolResult::error(format!(
                        "Relationship #{} not found",
                        relationship_id
                    ))
                }
                Err(err_res) => return err_res,
            };
            if eff < 55 {
                return CallToolResult::error(format!(
                    "Permission Denied: Developer (55) or higher access required to manage relationships on project {} (your level: {})",
                    bug.project_id, eff
                ));
            }

            match try_load_viewable_bug(db, user, rel.destination_bug_id) {
                Ok(Some(_)) => {}
                Ok(None) => {
                    return CallToolResult::error(format!(
                        "Relationship #{} not found",
                        relationship_id
                    ))
                }
                Err(err_res) => return err_res,
            }
            match db.delete_bug_relationship(relationship_id) {
                Ok(()) => CallToolResult::ok_json(&json!({
                    "relationship_id": relationship_id,
                    "source_issue_id": rel.source_bug_id,
                    "destination_issue_id": rel.destination_bug_id,
                    "deleted": true
                })),
                Err(e) => CallToolResult::error(format!("Failed to delete relationship: {}", e)),
            }
        }

        "list_filters" => {
            let project_id = match args.get("project_id") {
                None | Some(Value::Null) => 0,
                Some(v) => match v.as_i64() {
                    Some(pid) if pid >= 0 => pid,
                    _ => {
                        return CallToolResult::error("Parameter 'project_id' must be 0 or greater")
                    }
                },
            };

            if project_id > 0 {
                let eff = match effective_access(db, user, project_id) {
                    Ok(lvl) => lvl,
                    Err(err_res) => return err_res,
                };
                if eff < 10 {
                    return CallToolResult::error(format!(
                        "Permission Denied: Viewer (10) or higher access required on project {}",
                        project_id
                    ));
                }
            }

            let filters = match db.list_visible_filters_for_user(user, project_id) {
                Ok(f) => f,
                Err(e) => return CallToolResult::error(format!("Failed to list filters: {}", e)),
            };

            let mut out = Vec::with_capacity(filters.len());
            for sf in filters {
                let mut bf: BugFilter = serde_json::from_str(&sf.filter_string).unwrap_or_default();
                if let Some(bf_pid) = bf.project_id.filter(|&p| p > 0) {
                    let eff = match effective_access(db, user, bf_pid) {
                        Ok(lvl) => lvl,
                        Err(err_res) => return err_res,
                    };
                    if eff < 10 {
                        continue;
                    }
                }
                sanitize_bug_filter_custom_fields(db, user, &mut bf);
                out.push(json!({
                    "id": sf.id,
                    "name": sf.name,
                    "user_id": sf.user_id,
                    "project_id": sf.project_id,
                    "is_public": sf.is_public != 0,
                    "filter": bf
                }));
            }

            CallToolResult::ok_json(&json!({ "filters": out }))
        }

        "run_filter" => {
            let filter_id = match parse_positive_i64(&args, "filter_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };

            let (sf, mut bf) = match db.get_filter(filter_id) {
                Ok(Some(v)) => v,
                Ok(None) => {
                    return CallToolResult::error(format!("Saved filter #{} not found", filter_id))
                }
                Err(e) => return CallToolResult::error(format!("Database error: {}", e)),
            };

            if sf.is_public == 0 && sf.user_id != user.id {
                return CallToolResult::error(
                    "Permission Denied: You cannot access another user's private filter",
                );
            }
            if sf.project_id > 0 {
                let eff = match effective_access(db, user, sf.project_id) {
                    Ok(lvl) => lvl,
                    Err(err_res) => return err_res,
                };
                if eff < 10 {
                    return CallToolResult::error(format!(
                        "Permission Denied: Viewer (10) or higher access required on project {}",
                        sf.project_id
                    ));
                }
            }

            let override_pid = match args.get("project_id") {
                None | Some(Value::Null) => None,
                Some(v) => match v.as_i64() {
                    Some(pid) if pid > 0 => {
                        let eff = match effective_access(db, user, pid) {
                            Ok(lvl) => lvl,
                            Err(err_res) => return err_res,
                        };
                        if eff < 10 {
                            return CallToolResult::error(format!(
                                "Permission Denied: Viewer (10) or higher access required on project {}",
                                pid
                            ));
                        }
                        Some(pid)
                    }
                    Some(0) => None,
                    _ => {
                        return CallToolResult::error("Parameter 'project_id' must be 0 or greater")
                    }
                },
            };

            if let Some(pid) = override_pid {
                bf.project_id = Some(pid);
            } else if let Some(bf_pid) = bf.project_id.filter(|&p| p > 0) {
                let eff = match effective_access(db, user, bf_pid) {
                    Ok(lvl) => lvl,
                    Err(err_res) => return err_res,
                };
                if eff < 10 {
                    return CallToolResult::error(format!(
                        "Permission Denied: Viewer (10) or higher access required on project {}",
                        bf_pid
                    ));
                }
            }

            sanitize_bug_filter_custom_fields(db, user, &mut bf);

            let (page, limit, offset) = match parse_pagination(&args) {
                Ok(p) => p,
                Err(err_res) => return err_res,
            };

            let mut bugs = match db.filter_bugs(&bf, user) {
                Ok(b) => b,
                Err(e) => return CallToolResult::error(format!("Failed to run filter: {}", e)),
            };
            sort_bugs(&mut bugs, bf.sort.as_deref(), bf.dir.as_deref());

            let total = bugs.len();
            let paged_bugs: Vec<Value> = bugs
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(serialize_issue_summary)
                .collect();

            CallToolResult::ok_json(&json!({
                "filter_id": sf.id,
                "filter_name": sf.name,
                "total": total,
                "page": page,
                "limit": limit,
                "issues": paged_bugs
            }))
        }

        "save_filter" => {
            let name = match args.get("name").and_then(|v| v.as_str()) {
                Some(s) => s.trim(),
                None => return CallToolResult::error("Missing required parameter: name"),
            };
            if name.is_empty() {
                return CallToolResult::error("Filter name cannot be empty");
            }
            if name.chars().count() > 64 {
                return CallToolResult::error("Filter name must be 64 characters or fewer");
            }

            let project_id = match args.get("project_id") {
                None | Some(Value::Null) => 0,
                Some(v) => match v.as_i64() {
                    Some(pid) if pid >= 0 => pid,
                    _ => {
                        return CallToolResult::error("Parameter 'project_id' must be 0 or greater")
                    }
                },
            };

            if project_id > 0 {
                let eff = match effective_access(db, user, project_id) {
                    Ok(lvl) => lvl,
                    Err(err_res) => return err_res,
                };
                if eff < 10 {
                    return CallToolResult::error(format!(
                        "Permission Denied: Viewer (10) or higher access required on project {}",
                        project_id
                    ));
                }
            }
            match has_filter_reporter_access(db, user, project_id) {
                Ok(true) => {}
                Ok(false) => {
                    return CallToolResult::error(
                        "Permission Denied: Reporter (25) or higher access required to save filters",
                    );
                }
                Err(err_res) => return err_res,
            }

            let is_public = match args.get("is_public") {
                None | Some(Value::Null) => false,
                Some(v) => match v.as_bool() {
                    Some(b) => b,
                    None => {
                        return CallToolResult::error("Parameter 'is_public' must be a boolean")
                    }
                },
            };
            if is_public {
                let mgr_eff = match filter_manager_access(db, user, project_id) {
                    Ok(lvl) => lvl,
                    Err(err_res) => return err_res,
                };
                if mgr_eff < 70 {
                    return CallToolResult::error(
                        "Permission Denied: Manager (70) or higher access required to save public filters",
                    );
                }
            }

            let match_type = match args.get("match_type") {
                None | Some(Value::Null) => FILTER_MATCH_ALL,
                Some(v) => match v.as_i64() {
                    Some(0) => FILTER_MATCH_ALL,
                    Some(1) => FILTER_MATCH_ANY,
                    _ => {
                        return CallToolResult::error(
                            "Parameter 'match_type' must be 0 (ALL) or 1 (ANY)",
                        )
                    }
                },
            };

            let statuses: Vec<i32> = match args.get("statuses") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(arr)) => {
                    let mut out = Vec::with_capacity(arr.len());
                    for item in arr {
                        match item.as_i64() {
                            Some(s) if s > 0 && i32::try_from(s).is_ok() => out.push(s as i32),
                            _ => {
                                return CallToolResult::error(
                                    "Parameter 'statuses' must contain positive integers",
                                )
                            }
                        }
                    }
                    out
                }
                _ => {
                    return CallToolResult::error(
                        "Parameter 'statuses' must be an array of integers",
                    )
                }
            };

            let sort = match args.get("sort") {
                None | Some(Value::Null) => None,
                Some(v) => match v.as_str() {
                    Some(s) => {
                        let trimmed = s.trim();
                        if trimmed.is_empty() {
                            None
                        } else if ALLOWED_FILTER_SORT_KEYS.contains(&trimmed) {
                            Some(trimmed.to_string())
                        } else {
                            return CallToolResult::error(format!(
                                "Invalid sort key '{}'",
                                trimmed
                            ));
                        }
                    }
                    None => return CallToolResult::error("Parameter 'sort' must be a string"),
                },
            };

            let dir = match args.get("dir") {
                None | Some(Value::Null) => None,
                Some(v) => match v.as_str() {
                    Some(s) => {
                        let lower = s.trim().to_ascii_lowercase();
                        if lower.is_empty() {
                            None
                        } else if lower == "asc" || lower == "desc" {
                            Some(lower)
                        } else {
                            return CallToolResult::error(
                                "Parameter 'dir' must be 'asc' or 'desc'",
                            );
                        }
                    }
                    None => return CallToolResult::error("Parameter 'dir' must be a string"),
                },
            };

            let tag_id = match args.get("tag_id") {
                None | Some(Value::Null) => None,
                Some(raw_tid) => match raw_tid.as_i64() {
                    Some(tid) if tid > 0 => Some(tid),
                    _ => return CallToolResult::error("Parameter 'tag_id' must be greater than 0"),
                },
            };

            let bf = BugFilter {
                project_id: (project_id > 0).then_some(project_id),
                search: args
                    .get("search")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
                status: args
                    .get("status")
                    .and_then(|v| v.as_i64())
                    .filter(|&s| s > 0 && i32::try_from(s).is_ok())
                    .map(|s| s as i32),
                priority: args
                    .get("priority")
                    .and_then(|v| v.as_i64())
                    .filter(|&p| p > 0 && i32::try_from(p).is_ok())
                    .map(|p| p as i32),
                severity: args
                    .get("severity")
                    .and_then(|v| v.as_i64())
                    .filter(|&s| s > 0 && i32::try_from(s).is_ok())
                    .map(|s| s as i32),
                category_id: args
                    .get("category_id")
                    .and_then(|v| v.as_i64())
                    .filter(|&c| c > 0),
                reporter_id: args
                    .get("reporter_id")
                    .and_then(|v| v.as_i64())
                    .filter(|&r| r > 0),
                handler_id: args
                    .get("handler_id")
                    .and_then(|v| v.as_i64())
                    .filter(|&h| h != 0),
                tag_id,
                sort,
                dir,
                match_type,
                statuses,
                ..Default::default()
            };

            match db.save_filter(user.id, project_id, is_public, name, &bf) {
                Ok(fid) => CallToolResult::ok_json(&json!({
                    "filter_id": fid,
                    "name": name,
                    "project_id": project_id,
                    "is_public": is_public,
                    "saved": true
                })),
                Err(e) => CallToolResult::error(format!("Failed to save filter: {}", e)),
            }
        }

        "delete_filter" => {
            let filter_id = match parse_positive_i64(&args, "filter_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };

            let (sf, _) = match db.get_filter(filter_id) {
                Ok(Some(v)) => v,
                Ok(None) => {
                    return CallToolResult::error(format!("Saved filter #{} not found", filter_id))
                }
                Err(e) => return CallToolResult::error(format!("Database error: {}", e)),
            };

            if sf.project_id > 0 {
                let eff = match effective_access(db, user, sf.project_id) {
                    Ok(lvl) => lvl,
                    Err(err_res) => return err_res,
                };
                if eff < 10 {
                    return CallToolResult::error(format!(
                        "Permission Denied: Viewer (10) or higher access required on project {}",
                        sf.project_id
                    ));
                }
            }

            if sf.is_public == 0 {
                if sf.user_id != user.id && user.access_level < 90 {
                    return CallToolResult::error(
                        "Permission Denied: Private saved filters can only be deleted by their owner or an Administrator",
                    );
                }
            } else {
                let mgr_eff = match filter_manager_access(db, user, sf.project_id) {
                    Ok(lvl) => lvl,
                    Err(err_res) => return err_res,
                };
                if sf.user_id != user.id && mgr_eff < 70 {
                    return CallToolResult::error(
                        "Permission Denied: Manager (70+) access required to delete another user's public filter",
                    );
                }
            }

            match db.delete_filter(filter_id) {
                Ok(()) => CallToolResult::ok_json(&json!({
                    "filter_id": filter_id,
                    "deleted": true
                })),
                Err(e) => CallToolResult::error(format!("Failed to delete filter: {}", e)),
            }
        }

        "list_issue_attachments" => {
            let issue_id = match parse_positive_i64(&args, "issue_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };

            let (_bug, _eff) = match load_viewable_bug(db, user, issue_id) {
                Ok(res) => res,
                Err(err_res) => return err_res,
            };

            let files = match db.list_bug_files(issue_id) {
                Ok(f) => f,
                Err(e) => {
                    let msg = format!("Failed to list attachments: {}", e);
                    return CallToolResult::error(msg);
                }
            };
            let base_url = db.base_url();
            let out: Vec<Value> = files
                .into_iter()
                .map(|f| serialize_attachment_meta(f, base_url))
                .collect();
            CallToolResult::ok_json(&json!({
                "issue_id": issue_id,
                "attachments": out
            }))
        }

        "get_attachment_metadata" => {
            let attachment_id = match parse_positive_i64(&args, "attachment_id") {
                Ok(id) => id,
                Err(err_res) => return err_res,
            };

            let file = match db.get_bug_file_meta(attachment_id) {
                Ok(Some(f)) => f,
                Ok(None) => {
                    let msg = format!("Attachment #{} not found", attachment_id);
                    return CallToolResult::error(msg);
                }
                Err(e) => return CallToolResult::error(format!("Database error: {}", e)),
            };

            match try_load_viewable_bug(db, user, file.bug_id) {
                Ok(Some(_)) => {}
                Ok(None) => {
                    let msg = format!("Attachment #{} not found", attachment_id);
                    return CallToolResult::error(msg);
                }
                Err(err_res) => return err_res,
            }

            CallToolResult::ok_json(&serialize_attachment_meta(file, db.base_url()))
        }

        _ => CallToolResult::error(format!("Unknown tool: {}", name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialize_attachment_meta_trims_trailing_slash_in_download_url() {
        let file = BugFile {
            id: 42,
            bug_id: 7,
            title: String::new(),
            description: String::new(),
            diskfile: "secret_disk_name".to_string(),
            filename: "log.txt".to_string(),
            folder: "/tmp/uploads".to_string(),
            filesize: 128,
            file_type: "text/plain".to_string(),
            date_added: 1_700_000_000,
            user_id: 3,
        };

        let meta = serialize_attachment_meta(file.clone(), "https://mantis.example.com/");
        assert_eq!(
            meta["download_url"],
            "https://mantis.example.com/api/rest/issues/7/files/42?format=raw"
        );
        assert!(meta.get("diskfile").is_none());
        assert!(meta.get("folder").is_none());

        let meta_multi = serialize_attachment_meta(file, "https://mantis.example.com///");
        assert_eq!(
            meta_multi["download_url"],
            "https://mantis.example.com/api/rest/issues/7/files/42?format=raw"
        );
    }
}
