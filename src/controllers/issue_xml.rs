//! Phase 5 XML issue import/export compatible with MantisBT 2.28.4 (XmlImportExport).
//!
//! Known scope limitations:
//! - PHP extensions include notes, custom fields, attachments and due dates.
//! - Tags and non-duplicate relationships are outside the plugin format.
//! - Imported bugs preserve historical `date_submitted` and `last_updated`, while the `NEW_BUG`
//!   history entry is recorded at import time by `Db::import_xml_issues`.
//! - Import body size is bounded by `MANTIS_XML_MAX_BYTES` (default 10 MiB) and export rows by
//!   `MANTIS_EXPORT_MAX_ROWS` (default and maximum 1000).

use crate::auth::ApiAuth;
use crate::db::Db;
use crate::models::{
    Bug, BugFilter, BugPriority, BugReproducibility, BugResolution, BugSeverity, BugStatus,
    Category, Project, User, ACCESS_ADMINISTRATOR, ACCESS_DEVELOPER, ACCESS_REPORTER,
    ACCESS_VIEWER, VIEW_STATE_PRIVATE, VIEW_STATE_PUBLIC,
};
pub use crate::models::{ParsedCategoryRef, ParsedUserRef, ParsedXmlIssue};
use crate::models::{PreparedImportIssue, XmlChildren};
use crate::views::xml_escape;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use quick_xml::escape::{resolve_xml_entity, unescape};
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};
use serde::Deserialize;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

const MANTIS_DTD_VERSION: &str = "2.28.4";
const MANTIS_XML_FORMAT: &str = "1";
const DEFAULT_MAX_XML_IMPORT_BYTES: usize = 10 * 1024 * 1024;
const MAX_IMPORT_ISSUES: usize = 1000;

fn export_max_rows() -> usize {
    std::env::var("MANTIS_EXPORT_MAX_ROWS")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(1000)
        .min(MAX_IMPORT_ISSUES)
}

fn max_xml_import_size() -> usize {
    std::env::var("MANTIS_XML_MAX_BYTES")
        .ok()
        .and_then(|s| s.trim().parse::<usize>().ok())
        .filter(|&v| v >= 1024)
        .unwrap_or(DEFAULT_MAX_XML_IMPORT_BYTES)
}

fn json_error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({ "message": msg.into() }))).into_response()
}

fn is_valid_xml_char(c: char) -> bool {
    !(c < ' ' && c != '\t' && c != '\n' && c != '\r') && c != '\u{FFFE}' && c != '\u{FFFF}'
}

fn strip_invalid_xml_chars(s: &str) -> Cow<'_, str> {
    if s.chars().all(is_valid_xml_char) {
        Cow::Borrowed(s)
    } else {
        Cow::Owned(s.chars().filter(|&c| is_valid_xml_char(c)).collect())
    }
}

fn parse_char_ref(entity: &str) -> Option<char> {
    let code = if let Some(hex) = entity
        .strip_prefix("#x")
        .or_else(|| entity.strip_prefix("#X"))
    {
        if hex.is_empty() || hex.len() > 6 {
            return None;
        }
        u32::from_str_radix(hex, 16).ok()?
    } else {
        let dec = entity.strip_prefix('#')?;
        if dec.is_empty() || dec.len() > 7 {
            return None;
        }
        dec.parse::<u32>().ok()?
    };
    char::from_u32(code).filter(|&c| is_valid_xml_char(c))
}

fn write_text_element(
    writer: &mut Writer<Vec<u8>>,
    tag: &str,
    attr_id: Option<String>,
    text: &str,
) -> Result<(), String> {
    let mut start = BytesStart::new(tag);
    if let Some(id_val) = attr_id {
        let clean_id = strip_invalid_xml_chars(&id_val);
        let escaped_id = xml_escape(&clean_id);
        start.push_attribute(("id", escaped_id.as_str()));
    }
    writer
        .write_event(Event::Start(start))
        .map_err(|e| e.to_string())?;
    let clean_text = strip_invalid_xml_chars(text);
    writer
        .write_event(Event::Text(BytesText::new(&clean_text)))
        .map_err(|e| e.to_string())?;
    writer
        .write_event(Event::End(BytesEnd::new(tag)))
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn lookup_username(
    db: &Db,
    cache: &mut HashMap<i64, Option<String>>,
    user_id: i64,
) -> Result<Option<String>, String> {
    if user_id <= 0 {
        return Ok(None);
    }
    if let Some(cached) = cache.get(&user_id) {
        return Ok(cached.clone());
    }
    let username = db
        .get_user_by_id(user_id)
        .map_err(|e| e.to_string())?
        .map(|u| u.username);
    cache.insert(user_id, username.clone());
    Ok(username)
}

fn is_bug_visible(
    db: &Db,
    user: &User,
    bug_id: i64,
    cache: &mut HashMap<i64, bool>,
) -> Result<bool, String> {
    if let Some(&visible) = cache.get(&bug_id) {
        return Ok(visible);
    }
    let visible = match db.get_bug(bug_id).map_err(|e| e.to_string())? {
        Some(target) => {
            let proj_enabled = db
                .get_project_by_id(target.project_id)
                .map_err(|e| e.to_string())?
                .is_some_and(|p| p.enabled != 0);
            let eff = db
                .effective_access_level(user, target.project_id)
                .map_err(|e| e.to_string())?;
            proj_enabled && Db::can_view_bug(user.id, eff, &target)
        }
        None => false,
    };
    cache.insert(bug_id, visible);
    Ok(visible)
}

enum ExportError {
    TooLarge(i64, &'static str),
    Internal,
}
impl From<String> for ExportError {
    fn from(_: String) -> Self {
        Self::Internal
    }
}
impl From<&str> for ExportError {
    fn from(_: &str) -> Self {
        Self::Internal
    }
}
fn render_export(
    base_url: &str,
    bugs: &[Bug],
    texts_map: &HashMap<i64, (String, String, String)>,
    categories_map: &HashMap<i64, String>,
    (db, user): (&Db, &User),
) -> Result<String, ExportError> {
    let mut users_cache = HashMap::new();
    let mut visible_dups: HashMap<i64, bool> = HashMap::new();
    let mut writer = Writer::new_with_indent(Vec::new(), b' ', 2);
    writer
        .write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))
        .map_err(|e| e.to_string())?;

    let trimmed_base = base_url.trim().trim_end_matches('/');
    let urlbase = if trimmed_base.is_empty() {
        "/".to_string()
    } else {
        format!("{}/", trimmed_base)
    };
    let escaped_urlbase = xml_escape(&strip_invalid_xml_chars(&urlbase));

    let mut root = BytesStart::new("mantis");
    root.push_attribute(("version", MANTIS_DTD_VERSION));
    root.push_attribute(("urlbase", escaped_urlbase.as_str()));
    root.push_attribute(("issuelink", "#"));
    root.push_attribute(("notelink", "~"));
    root.push_attribute(("format", MANTIS_XML_FORMAT));
    writer
        .write_event(Event::Start(root))
        .map_err(|e| e.to_string())?;

    for bug in bugs {
        writer
            .write_event(Event::Start(BytesStart::new("issue")))
            .map_err(|e| e.to_string())?;

        let (description, steps_to_reproduce, additional_information) = texts_map
            .get(&bug.id)
            .map(|(d, s, a)| (d.as_str(), s.as_str(), a.as_str()))
            .unwrap_or(("", "", ""));

        write_text_element(&mut writer, "id", None, &bug.id.to_string())?;
        write_text_element(&mut writer, "description", None, description)?;
        if !additional_information.is_empty() {
            write_text_element(
                &mut writer,
                "additional_information",
                None,
                additional_information,
            )?;
        }
        if !steps_to_reproduce.is_empty() {
            write_text_element(&mut writer, "steps_to_reproduce", None, steps_to_reproduce)?;
        }
        {
            let project = db
                .get_project_by_id(bug.project_id)
                .map_err(|e| e.to_string())?
                .ok_or("Missing project")?;
            write_text_element(
                &mut writer,
                "project",
                Some(bug.project_id.to_string()),
                &project.name,
            )?;
        }

        let reporter_name = lookup_username(db, &mut users_cache, bug.reporter_id)?
            .unwrap_or_else(|| format!("user#{}", bug.reporter_id));
        write_text_element(
            &mut writer,
            "reporter",
            Some(bug.reporter_id.to_string()),
            &reporter_name,
        )?;

        if bug.handler_id > 0 {
            let handler_name = lookup_username(db, &mut users_cache, bug.handler_id)?
                .unwrap_or_else(|| format!("user#{}", bug.handler_id));
            write_text_element(
                &mut writer,
                "handler",
                Some(bug.handler_id.to_string()),
                &handler_name,
            )?;
        }

        if bug.duplicate_id > 0 && is_bug_visible(db, user, bug.duplicate_id, &mut visible_dups)? {
            write_text_element(
                &mut writer,
                "duplicate_id",
                None,
                &bug.duplicate_id.to_string(),
            )?;
        }

        let pri_label = BugPriority::from_i32(bug.priority)
            .map(|p| p.as_str())
            .unwrap_or("normal");
        write_text_element(
            &mut writer,
            "priority",
            Some(bug.priority.to_string()),
            pri_label,
        )?;

        let sev_label = BugSeverity::from_i32(bug.severity)
            .map(|s| s.as_str())
            .unwrap_or("minor");
        write_text_element(
            &mut writer,
            "severity",
            Some(bug.severity.to_string()),
            sev_label,
        )?;

        let repro_label = BugReproducibility::from_i32(bug.reproducibility)
            .map(|r| r.as_str())
            .unwrap_or("have not tried");
        write_text_element(
            &mut writer,
            "reproducibility",
            Some(bug.reproducibility.to_string()),
            repro_label,
        )?;

        let status_label = BugStatus::from_i32(bug.status)
            .map(|s| s.as_str())
            .unwrap_or("new");
        write_text_element(
            &mut writer,
            "status",
            Some(bug.status.to_string()),
            status_label,
        )?;

        let res_label = BugResolution::from_i32(bug.resolution)
            .map(|r| r.as_str())
            .unwrap_or("open");
        write_text_element(
            &mut writer,
            "resolution",
            Some(bug.resolution.to_string()),
            res_label,
        )?;

        write_text_element(
            &mut writer,
            "date_submitted",
            None,
            &bug.date_submitted.to_string(),
        )?;
        write_text_element(
            &mut writer,
            "last_updated",
            None,
            &bug.last_updated.to_string(),
        )?;

        if !bug.os.is_empty() {
            write_text_element(&mut writer, "os", None, &bug.os)?;
        }
        if !bug.os_build.is_empty() {
            write_text_element(&mut writer, "os_build", None, &bug.os_build)?;
        }
        if !bug.platform.is_empty() {
            write_text_element(&mut writer, "platform", None, &bug.platform)?;
        }
        if !bug.version.is_empty() {
            write_text_element(&mut writer, "version", None, &bug.version)?;
        }
        if !bug.fixed_in_version.is_empty() {
            write_text_element(&mut writer, "fixed_in_version", None, &bug.fixed_in_version)?;
        }
        if !bug.target_version.is_empty() {
            write_text_element(&mut writer, "target_version", None, &bug.target_version)?;
        }
        if !bug.build.is_empty() {
            write_text_element(&mut writer, "build", None, &bug.build)?;
        }

        write_text_element(
            &mut writer,
            "view_state",
            Some(bug.view_state.to_string()),
            if bug.view_state == VIEW_STATE_PRIVATE {
                "private"
            } else {
                "public"
            },
        )?;
        write_text_element(&mut writer, "summary", None, &bug.summary)?;

        let cat_name = categories_map
            .get(&bug.category_id)
            .map(String::as_str)
            .unwrap_or("General");
        write_text_element(
            &mut writer,
            "category",
            Some(bug.category_id.to_string()),
            cat_name,
        )?;

        write_text_element(&mut writer, "sticky", None, &bug.sticky.to_string())?;

        write_children(&mut writer, db, user, bug, &mut users_cache)?;
        if writer.get_ref().len() > max_xml_import_size() {
            return Err(ExportError::TooLarge(
                bug.id,
                "XML exceeds MANTIS_XML_MAX_BYTES. Reduce the batch or raise the configured limit.",
            ));
        }
        writer
            .write_event(Event::End(BytesEnd::new("issue")))
            .map_err(|e| e.to_string())?;
    }

    writer
        .write_event(Event::End(BytesEnd::new("mantis")))
        .map_err(|e| e.to_string())?;

    if writer.get_ref().len() > max_xml_import_size() {
        return Err(ExportError::TooLarge(
            bugs.last().map_or(0, |b| b.id),
            "XML exceeds MANTIS_XML_MAX_BYTES. Reduce the batch or raise the configured limit.",
        ));
    }
    String::from_utf8(writer.into_inner()).map_err(|_| ExportError::Internal)
}

#[derive(Debug, Clone)]
pub struct ParsedMantisExport {
    pub version: String,
    pub format: String,
    pub issues: Vec<ParsedXmlIssue>,
}

#[derive(Default)]
struct XmlIssueBuilder {
    children: XmlChildren,
    seen_fields: HashSet<String>,
    id: Option<String>,
    description: Option<String>,
    additional_information: Option<String>,
    steps_to_reproduce: Option<String>,
    project_id: Option<(Option<String>, String)>,
    reporter: Option<(Option<String>, String)>,
    handler: Option<(Option<String>, String)>,
    duplicate_id: Option<String>,
    priority: Option<(Option<String>, String)>,
    severity: Option<(Option<String>, String)>,
    reproducibility: Option<(Option<String>, String)>,
    status: Option<(Option<String>, String)>,
    resolution: Option<(Option<String>, String)>,
    projection: Option<(Option<String>, String)>,
    date_submitted: Option<String>,
    last_updated: Option<String>,
    eta: Option<(Option<String>, String)>,
    os: Option<String>,
    os_build: Option<String>,
    platform: Option<String>,
    version: Option<String>,
    fixed_in_version: Option<String>,
    target_version: Option<String>,
    build: Option<String>,
    profile_id: Option<String>,
    view_state: Option<(Option<String>, String)>,
    summary: Option<String>,
    category: Option<(Option<String>, String)>,
    sponsorship_total: Option<String>,
    sticky: Option<String>,
}

const KNOWN_ISSUE_FIELDS: &[&str] = &[
    "id",
    "description",
    "additional_information",
    "steps_to_reproduce",
    "project_id",
    "project",
    "reporter",
    "handler",
    "duplicate_id",
    "priority",
    "severity",
    "reproducibility",
    "status",
    "resolution",
    "projection",
    "date_submitted",
    "last_updated",
    "eta",
    "os",
    "os_build",
    "platform",
    "version",
    "fixed_in_version",
    "target_version",
    "build",
    "profile_id",
    "view_state",
    "summary",
    "category",
    "sponsorship_total",
    "sticky",
    "due_date",
];

fn extract_id_attr(e: &BytesStart<'_>) -> Result<Option<String>, String> {
    let mut id_val = None;
    for attr_res in e.attributes() {
        let attr = attr_res.map_err(|err| format!("Malformed XML attribute: {}", err))?;
        let key = std::str::from_utf8(attr.key.as_ref())
            .map_err(|err| format!("Invalid UTF-8 attribute name: {}", err))?;
        if key == "id" {
            let raw = std::str::from_utf8(attr.value.as_ref())
                .map_err(|err| format!("Invalid UTF-8 attribute value: {}", err))?;
            let decoded = unescape(raw)
                .map_err(|err| format!("Invalid XML entity in 'id' attribute: {}", err))?;
            id_val = Some(decoded.into_owned());
        }
    }
    Ok(id_val)
}

fn require_id_attr_i64(tag: &str, attr_opt: Option<String>) -> Result<i64, String> {
    let raw = attr_opt
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing required attribute 'id' on <{}>", tag))?;
    let val = raw
        .parse::<i64>()
        .map_err(|_| format!("Invalid integer 'id' attribute '{}' on <{}>", raw, tag))?;
    if val < 0 {
        return Err(format!(
            "Negative 'id' attribute '{}' on <{}> is not allowed",
            raw, tag
        ));
    }
    Ok(val)
}

fn parse_enum_id<T>(
    tag: &str,
    attr_opt: Option<String>,
    from_i32: fn(i32) -> Option<T>,
) -> Result<i32, String> {
    let raw = attr_opt
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing required attribute 'id' on <{}>", tag))?;
    let num = raw
        .parse::<i32>()
        .map_err(|_| format!("Invalid integer 'id' attribute '{}' on <{}>", raw, tag))?;
    if from_i32(num).is_none() {
        return Err(format!("Unsupported {} id '{}'", tag, num));
    }
    Ok(num)
}

fn parse_view_state(attr_opt: Option<String>, text: &str) -> Result<i32, String> {
    if let Some(raw_attr) = attr_opt.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let num = raw_attr
            .parse::<i32>()
            .map_err(|_| format!("Invalid view_state id '{}'", raw_attr))?;
        return if num == VIEW_STATE_PUBLIC || num == VIEW_STATE_PRIVATE {
            Ok(num)
        } else {
            Err(format!("Unsupported view_state '{}'", num))
        };
    }
    let trimmed = text.trim();
    if trimmed.eq_ignore_ascii_case("public") || trimmed == "10" {
        Ok(VIEW_STATE_PUBLIC)
    } else if trimmed.eq_ignore_ascii_case("private") || trimmed == "50" {
        Ok(VIEW_STATE_PRIVATE)
    } else {
        Err(format!("Invalid <view_state> value '{}'", trimmed))
    }
}

fn parse_sticky(raw: &str) -> Result<i32, String> {
    let v = raw.trim().to_ascii_lowercase();
    match v.as_str() {
        "" | "0" | "false" | "no" => Ok(0),
        "1" | "true" | "yes" => Ok(1),
        _ => Err(format!("Invalid <sticky> value '{}'", raw.trim())),
    }
}

impl XmlIssueBuilder {
    fn record_field(
        &mut self,
        tag: &str,
        attr_id: Option<String>,
        text: String,
    ) -> Result<(), String> {
        if !KNOWN_ISSUE_FIELDS.contains(&tag) {
            return Err(format!("Unexpected element <{}> inside <issue>", tag));
        }
        // The PHP exporter uses <project id="...">name</project> instead of the DTD field.
        let tag = if tag == "project" { "project_id" } else { tag };
        if !self.seen_fields.insert(tag.to_string()) {
            return Err(format!("Duplicate element <{}> inside <issue>", tag));
        }
        match tag {
            "id" => self.id = Some(text),
            "description" => self.description = Some(text),
            "additional_information" => self.additional_information = Some(text),
            "steps_to_reproduce" => self.steps_to_reproduce = Some(text),
            "project_id" => self.project_id = Some((attr_id, text)),
            "reporter" => self.reporter = Some((attr_id, text)),
            "handler" => self.handler = Some((attr_id, text)),
            "duplicate_id" => self.duplicate_id = Some(text),
            "priority" => self.priority = Some((attr_id, text)),
            "severity" => self.severity = Some((attr_id, text)),
            "reproducibility" => self.reproducibility = Some((attr_id, text)),
            "status" => self.status = Some((attr_id, text)),
            "resolution" => self.resolution = Some((attr_id, text)),
            "projection" => self.projection = Some((attr_id, text)),
            "date_submitted" => self.date_submitted = Some(text),
            "last_updated" => self.last_updated = Some(text),
            "eta" => self.eta = Some((attr_id, text)),
            "os" => self.os = Some(text),
            "os_build" => self.os_build = Some(text),
            "platform" => self.platform = Some(text),
            "version" => self.version = Some(text),
            "fixed_in_version" => self.fixed_in_version = Some(text),
            "target_version" => self.target_version = Some(text),
            "build" => self.build = Some(text),
            "profile_id" => self.profile_id = Some(text),
            "view_state" => self.view_state = Some((attr_id, text)),
            "summary" => self.summary = Some(text),
            "category" => self.category = Some((attr_id, text)),
            "sponsorship_total" => self.sponsorship_total = Some(text),
            "due_date" => {
                let ts = text.trim().parse::<i64>().map_err(|_| "Invalid due date")?;
                self.children.due_date = if ts > 1 { ts } else { 0 };
            }
            "sticky" => self.sticky = Some(text),
            _ => return Err(format!("Unexpected element <{}> inside <issue>", tag)),
        }
        Ok(())
    }

    fn build(self) -> Result<ParsedXmlIssue, String> {
        let id_raw = self
            .id
            .ok_or_else(|| "Missing required element <id> in <issue>".to_string())?;
        let source_id = id_raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|&v| v > 0)
            .ok_or_else(|| format!("Invalid <id> value '{}'", id_raw.trim()))?;

        let description = self
            .description
            .ok_or_else(|| "Missing required element <description> in <issue>".to_string())?;

        let (project_attr_opt, project_text) = self
            .project_id
            .ok_or_else(|| "Missing required element <project_id> in <issue>".to_string())?;
        let project_id_attr = match project_attr_opt {
            Some(ref s) if !s.trim().is_empty() => Some(
                s.trim()
                    .parse::<i64>()
                    .map_err(|_| format!("Invalid <project_id> id attribute '{}'", s.trim()))?,
            ),
            _ => None,
        };
        let project_raw = project_text.trim().to_string();
        if project_raw.is_empty() && project_id_attr.is_none() {
            return Err("Element <project_id> must not be empty".to_string());
        }

        let (rep_attr, rep_text) = self
            .reporter
            .ok_or_else(|| "Missing required element <reporter> in <issue>".to_string())?;
        let rep_id = require_id_attr_i64("reporter", rep_attr)?;
        let reporter = ParsedUserRef {
            id: rep_id,
            name: rep_text.trim().to_string(),
        };

        let handler = match self.handler {
            Some((h_attr, h_text)) => {
                let hid = require_id_attr_i64("handler", h_attr)?;
                Some(ParsedUserRef {
                    id: hid,
                    name: h_text.trim().to_string(),
                })
            }
            None => None,
        };

        let duplicate_id = match self.duplicate_id {
            Some(ref raw) if !raw.trim().is_empty() => {
                let d = raw
                    .trim()
                    .parse::<i64>()
                    .map_err(|_| format!("Invalid <duplicate_id> value '{}'", raw.trim()))?;
                if d < 0 {
                    return Err(format!("Negative <duplicate_id> '{}' is not allowed", d));
                }
                if d > 0 && d == source_id {
                    return Err(format!(
                        "Issue source id {}: <duplicate_id> cannot reference itself",
                        source_id
                    ));
                }
                d
            }
            _ => 0,
        };

        let priority = match self.priority {
            Some((attr, _)) => parse_enum_id("priority", attr, BugPriority::from_i32)?,
            None => BugPriority::Normal as i32,
        };
        let severity = match self.severity {
            Some((attr, _)) => parse_enum_id("severity", attr, BugSeverity::from_i32)?,
            None => BugSeverity::Minor as i32,
        };
        let reproducibility = match self.reproducibility {
            Some((attr, _)) => {
                parse_enum_id("reproducibility", attr, BugReproducibility::from_i32)?
            }
            None => BugReproducibility::HaveNotTried as i32,
        };
        let status = match self.status {
            Some((attr, _)) => parse_enum_id("status", attr, BugStatus::from_i32)?,
            None => BugStatus::New as i32,
        };
        let resolution = match self.resolution {
            Some((attr, _)) => parse_enum_id("resolution", attr, BugResolution::from_i32)?,
            None => BugResolution::Open as i32,
        };

        let mut omitted = Vec::new();
        if let Some((attr, _)) = self.projection {
            if require_id_attr_i64("projection", attr)? != 10 {
                omitted.push("projection");
            }
        }
        if let Some((attr, _)) = self.eta {
            if require_id_attr_i64("eta", attr)? != 10 {
                omitted.push("eta");
            }
        }

        let ds_raw = self
            .date_submitted
            .ok_or_else(|| "Missing required element <date_submitted> in <issue>".to_string())?;
        let date_submitted = ds_raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|&v| v >= 0)
            .ok_or_else(|| format!("Invalid <date_submitted> timestamp '{}'", ds_raw.trim()))?;

        let lu_raw = self
            .last_updated
            .ok_or_else(|| "Missing required element <last_updated> in <issue>".to_string())?;
        let last_updated = lu_raw
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|&v| v >= 0)
            .ok_or_else(|| format!("Invalid <last_updated> timestamp '{}'", lu_raw.trim()))?;

        if let Some(ref raw) = self.profile_id {
            let t = raw.trim();
            if !t.is_empty() {
                let p = t
                    .parse::<i64>()
                    .map_err(|_| format!("Invalid <profile_id> value '{}'", t))?;
                if p > 0 {
                    omitted.push("profile_id");
                }
                if p < 0 {
                    return Err(format!("Negative <profile_id> '{}' is not allowed", p));
                }
            }
        }

        let (vs_attr, vs_text) = self
            .view_state
            .ok_or_else(|| "Missing required element <view_state> in <issue>".to_string())?;
        let view_state = parse_view_state(vs_attr, &vs_text)?;

        let summary_raw = self
            .summary
            .ok_or_else(|| "Missing required element <summary> in <issue>".to_string())?;
        let summary = summary_raw.trim().to_string();
        if summary.is_empty() {
            return Err("Element <summary> must not be empty".to_string());
        }

        let category = match self.category {
            Some((cat_attr, cat_text)) => {
                let cid = require_id_attr_i64("category", cat_attr)?;
                Some(ParsedCategoryRef {
                    id: cid,
                    name: cat_text.trim().to_string(),
                })
            }
            None => None,
        };

        if let Some(ref raw) = self.sponsorship_total {
            let t = raw.trim();
            if !t.is_empty() {
                let s = t
                    .parse::<i64>()
                    .map_err(|_| format!("Invalid <sponsorship_total> value '{}'", t))?;
                if s > 0 {
                    omitted.push("sponsorship_total");
                }
                if s < 0 {
                    return Err(format!(
                        "Negative <sponsorship_total> '{}' is not allowed",
                        s
                    ));
                }
            }
        }

        let sticky = match self.sticky {
            Some(ref raw) => parse_sticky(raw)?,
            None => 0,
        };

        Ok(ParsedXmlIssue {
            omitted,
            children: self.children,
            source_id,
            summary,
            description,
            additional_information: self.additional_information.unwrap_or_default(),
            steps_to_reproduce: self.steps_to_reproduce.unwrap_or_default(),
            project_id_attr,
            project_raw,
            reporter,
            handler,
            duplicate_id,
            priority,
            severity,
            reproducibility,
            status,
            resolution,
            date_submitted,
            last_updated,
            os: self.os.unwrap_or_default().trim().to_string(),
            os_build: self.os_build.unwrap_or_default().trim().to_string(),
            platform: self.platform.unwrap_or_default().trim().to_string(),
            version: self.version.unwrap_or_default().trim().to_string(),
            fixed_in_version: self.fixed_in_version.unwrap_or_default().trim().to_string(),
            target_version: self.target_version.unwrap_or_default().trim().to_string(),
            build: self.build.unwrap_or_default().trim().to_string(),
            view_state,
            category,
            sticky,
        })
    }
}

fn validate_mantis_root_attrs(e: &BytesStart<'_>) -> Result<(String, String), String> {
    let mut attrs: HashMap<String, String> = HashMap::new();
    for attr_res in e.attributes() {
        let attr = attr_res.map_err(|err| format!("Malformed <mantis> attribute: {}", err))?;
        let key = std::str::from_utf8(attr.key.as_ref())
            .map_err(|err| format!("Invalid UTF-8 attribute name: {}", err))?;
        let raw = std::str::from_utf8(attr.value.as_ref())
            .map_err(|err| format!("Invalid UTF-8 attribute value: {}", err))?;
        let val = unescape(raw)
            .map_err(|err| format!("Invalid XML entity in attribute '{}': {}", key, err))?;
        attrs.insert(key.to_string(), val.into_owned());
    }

    for req in ["version", "urlbase", "issuelink", "notelink", "format"] {
        if !attrs.contains_key(req) {
            return Err(format!("Missing required attribute '{}' on <mantis>", req));
        }
    }

    let version = attrs.get("version").map(|s| s.trim()).unwrap_or("");
    if version.is_empty() {
        return Err("Attribute 'version' on <mantis> must not be empty".to_string());
    }
    let format = attrs.get("format").map(|s| s.trim()).unwrap_or("");
    if format != MANTIS_XML_FORMAT {
        return Err("Expected Mantis XML format 1".to_string());
    }

    Ok((version.to_string(), format.to_string()))
}

/// Parses and validates a MantisBT 2.28.4 `mantis.dtd`-compatible XML document.
pub fn parse_mantis_xml(xml: &str) -> Result<ParsedMantisExport, String> {
    if xml.trim().is_empty() {
        return Err("XML payload cannot be empty".to_string());
    }

    enum StateMachine {
        BeforeRoot,
        InMantis,
        InIssue(Box<XmlIssueBuilder>),
        InIssueField {
            builder: Box<XmlIssueBuilder>,
            tag: String,
            attr_id: Option<String>,
            text: String,
        },
        AfterRoot,
    }

    let mut reader = Reader::from_str(xml);
    let mut state = StateMachine::BeforeRoot;
    let mut root_version = String::new();
    let mut root_format = String::new();
    let mut seen_source_ids = HashSet::new();
    let mut issues = Vec::new();

    loop {
        let ev = reader
            .read_event()
            .map_err(|e| format!("Malformed XML: {}", e))?;

        match ev {
            Event::Decl(_) | Event::PI(_) | Event::Comment(_) => {}
            Event::DocType(dt) => {
                let raw = std::str::from_utf8(dt.as_ref())
                    .map_err(|err| format!("Invalid UTF-8 in DOCTYPE: {}", err))?;
                if raw.to_ascii_uppercase().contains("<!ENTITY") {
                    return Err("XML DOCTYPE entity declarations are not permitted".to_string());
                }
            }
            Event::Start(e) => {
                let tag = std::str::from_utf8(e.name().as_ref())
                    .map_err(|err| format!("Invalid UTF-8 element name: {}", err))?
                    .to_string();

                state = match state {
                    StateMachine::BeforeRoot => {
                        if tag != "mantis" {
                            return Err(format!("Expected root element <mantis>, found <{}>", tag));
                        }
                        let (v, f) = validate_mantis_root_attrs(&e)?;
                        root_version = v;
                        root_format = f;
                        StateMachine::InMantis
                    }
                    StateMachine::InMantis => {
                        if tag != "issue" {
                            return Err(format!(
                                "Expected <issue> inside <mantis>, found <{}>",
                                tag
                            ));
                        }
                        if issues.len() >= MAX_IMPORT_ISSUES {
                            return Err(format!(
                                "Import exceeds maximum limit of {} issues per request",
                                MAX_IMPORT_ISSUES
                            ));
                        }
                        StateMachine::InIssue(Box::default())
                    }
                    StateMachine::InIssue(mut builder)
                        if matches!(tag.as_str(), "bugnotes" | "attachments" | "custom_fields") =>
                    {
                        if !builder.seen_fields.insert(tag.clone()) {
                            return Err(format!("Duplicate {tag}"));
                        }
                        read_children(&mut reader, &tag, &mut builder.children)?;
                        StateMachine::InIssue(builder)
                    }
                    StateMachine::InIssue(builder) => {
                        if !KNOWN_ISSUE_FIELDS.contains(&tag.as_str()) {
                            return Err(format!("Unexpected element <{}> inside <issue>", tag));
                        }
                        let attr_id = extract_id_attr(&e)?;
                        StateMachine::InIssueField {
                            builder,
                            tag,
                            attr_id,
                            text: String::new(),
                        }
                    }
                    StateMachine::InIssueField { tag: parent, .. } => {
                        return Err(format!(
                            "Unexpected nested element <{}> inside <{}>",
                            tag, parent
                        ));
                    }
                    StateMachine::AfterRoot => {
                        return Err(format!("Unexpected element <{}> after </mantis>", tag));
                    }
                };
            }
            Event::Empty(e) => {
                let tag = std::str::from_utf8(e.name().as_ref())
                    .map_err(|err| format!("Invalid UTF-8 element name: {}", err))?
                    .to_string();

                state = match state {
                    StateMachine::BeforeRoot => {
                        if tag != "mantis" {
                            return Err(format!("Expected root element <mantis>, found <{}>", tag));
                        }
                        let _ = validate_mantis_root_attrs(&e)?;
                        return Err("XML must contain at least one <issue> element".to_string());
                    }
                    StateMachine::InMantis => {
                        if tag != "issue" {
                            return Err(format!(
                                "Expected <issue> inside <mantis>, found <{}>",
                                tag
                            ));
                        }
                        return Err("Empty <issue/> element is missing required fields".to_string());
                    }
                    StateMachine::InIssue(mut builder) => {
                        let attr_id = extract_id_attr(&e)?;
                        builder.record_field(&tag, attr_id, String::new())?;
                        StateMachine::InIssue(builder)
                    }
                    StateMachine::InIssueField { tag: parent, .. } => {
                        return Err(format!(
                            "Unexpected nested element <{}> inside <{}>",
                            tag, parent
                        ));
                    }
                    StateMachine::AfterRoot => {
                        return Err(format!("Unexpected element <{}> after </mantis>", tag));
                    }
                };
            }
            Event::Text(e) => {
                let s = std::str::from_utf8(e.as_ref())
                    .map_err(|err| format!("Invalid UTF-8 in XML text: {}", err))?;
                match &mut state {
                    StateMachine::InIssueField { text, .. } => text.push_str(s),
                    _ => {
                        if !s.trim().is_empty() {
                            return Err(
                                "Unexpected character data outside issue fields".to_string()
                            );
                        }
                    }
                }
            }
            Event::CData(e) => {
                let s = std::str::from_utf8(e.as_ref())
                    .map_err(|err| format!("Invalid UTF-8 in XML CDATA: {}", err))?;
                match &mut state {
                    StateMachine::InIssueField { text, .. } => text.push_str(s),
                    _ => {
                        return Err("Unexpected CDATA section outside issue fields".to_string());
                    }
                }
            }
            Event::GeneralRef(e) => {
                let entity = std::str::from_utf8(e.as_ref())
                    .map_err(|err| format!("Invalid UTF-8 in XML entity: {}", err))?;
                let resolved = if let Some(val) = resolve_xml_entity(entity) {
                    val.to_string()
                } else if let Some(ch) = parse_char_ref(entity) {
                    ch.to_string()
                } else {
                    return Err(format!("Unsupported XML entity '&{};'", entity));
                };
                match &mut state {
                    StateMachine::InIssueField { text, .. } => text.push_str(&resolved),
                    _ => {
                        if !resolved.trim().is_empty() {
                            return Err("Unexpected entity outside issue fields".to_string());
                        }
                    }
                }
            }
            Event::End(e) => {
                let tag = std::str::from_utf8(e.name().as_ref())
                    .map_err(|err| format!("Invalid UTF-8 end tag: {}", err))?
                    .to_string();

                state = match state {
                    StateMachine::InIssueField {
                        mut builder,
                        tag: expected,
                        attr_id,
                        text,
                    } => {
                        if tag != expected {
                            return Err(format!(
                                "Mismatched closing tag </{}>, expected </{}>",
                                tag, expected
                            ));
                        }
                        builder.record_field(&expected, attr_id, text)?;
                        StateMachine::InIssue(builder)
                    }
                    StateMachine::InIssue(builder) => {
                        if tag != "issue" {
                            return Err(format!(
                                "Mismatched closing tag </{}>, expected </issue>",
                                tag
                            ));
                        }
                        let issue = builder.build()?;
                        if !seen_source_ids.insert(issue.source_id) {
                            return Err(format!(
                                "Duplicate <id> '{}' found in XML document",
                                issue.source_id
                            ));
                        }
                        issues.push(issue);
                        StateMachine::InMantis
                    }
                    StateMachine::InMantis => {
                        if tag != "mantis" {
                            return Err(format!(
                                "Mismatched closing tag </{}>, expected </mantis>",
                                tag
                            ));
                        }
                        StateMachine::AfterRoot
                    }
                    StateMachine::BeforeRoot | StateMachine::AfterRoot => {
                        return Err(format!("Unexpected closing tag </{}>", tag));
                    }
                };
            }
            Event::Eof => {
                if !matches!(state, StateMachine::AfterRoot) {
                    return Err("Unexpected end of XML document".to_string());
                }
                break;
            }
        }
    }

    if issues.is_empty() {
        return Err("XML must contain at least one <issue> element".to_string());
    }

    Ok(ParsedMantisExport {
        version: root_version,
        format: root_format,
        issues,
    })
}

#[derive(Deserialize, Default, Debug)]
pub struct XmlExportQuery {
    pub project_id: Option<i64>,
    pub id: Option<i64>,
    pub bug_id: Option<i64>,
    pub status: Option<i32>,
    pub priority: Option<i32>,
    pub severity: Option<i32>,
    pub limit: Option<usize>,
    pub after_id: Option<i64>,
}

fn xml_attachment_response(filename: &str, xml: String) -> Response {
    (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                "application/xml; charset=utf-8".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", filename),
            ),
            (header::CACHE_CONTROL, "private, no-store".to_string()),
        ],
        xml,
    )
        .into_response()
}

fn build_xml_response_for_bugs(db: &Db, user: &User, bugs: &[Bug], filename: &str) -> Response {
    let bug_ids: Vec<i64> = bugs.iter().map(|b| b.id).collect();
    let texts_map = match db.get_bugs_texts_map(&bug_ids) {
        Ok(m) => m,
        Err(_) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to load issue texts",
            )
        }
    };
    let categories_map = db.list_all_categories_map().unwrap_or_default();

    match render_export(db.base_url(), bugs, &texts_map, &categories_map, (db, user)) {
        Ok(xml) => xml_attachment_response(filename, xml),
        Err(ExportError::TooLarge(id, message)) => (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({"issue_id":id,"message":message})),
        )
            .into_response(),
        Err(ExportError::Internal) => {
            json_error(StatusCode::INTERNAL_SERVER_ERROR, "Failed to render XML")
        }
    }
}

pub async fn export_issues_xml(
    State(db): State<Db>,
    auth: ApiAuth,
    Query(q): Query<XmlExportQuery>,
) -> Response {
    if let Some(pid) = q.project_id {
        if pid < 0 {
            return json_error(StatusCode::BAD_REQUEST, "Invalid project_id");
        }
        if pid > 0 {
            let proj = match db.get_project_by_id(pid) {
                Ok(Some(p)) => p,
                Ok(None) => {
                    return json_error(StatusCode::NOT_FOUND, format!("Project {} not found", pid))
                }
                Err(_) => {
                    return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load project")
                }
            };
            let eff = db.effective_access_level(&auth.user, pid).unwrap_or(0);
            if proj.enabled == 0 || eff < ACCESS_VIEWER {
                return json_error(StatusCode::FORBIDDEN, "Access denied to this project");
            }
        }
    }

    if let Some(bid) = q.id.or(q.bug_id) {
        if bid <= 0 {
            return json_error(StatusCode::BAD_REQUEST, "Invalid issue id");
        }
        let bug = match db.get_bug(bid) {
            Ok(Some(b)) => b,
            Ok(None) => {
                return json_error(StatusCode::NOT_FOUND, format!("Issue #{} not found", bid))
            }
            Err(_) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load issue"),
        };
        let eff = db
            .effective_access_level(&auth.user, bug.project_id)
            .unwrap_or(0);
        if !matches!(db.get_project_by_id(bug.project_id),Ok(Some(p)) if p.enabled!=0)
            || !Db::can_view_bug(auth.user.id, eff, &bug)
        {
            return json_error(StatusCode::FORBIDDEN, "Access denied to this issue");
        }
        if let Some(req_pid) = q.project_id.filter(|&p| p > 0) {
            if bug.project_id != req_pid {
                return json_error(
                    StatusCode::NOT_FOUND,
                    format!("Issue #{} not found in project {}", bid, req_pid),
                );
            }
        }
        return build_xml_response_for_bugs(&db, &auth.user, &[bug], &format!("issue-{}.xml", bid));
    }

    let filter = BugFilter {
        project_id: q.project_id.filter(|&v| v > 0),
        status: q.status.filter(|&v| v > 0),
        priority: q.priority.filter(|&v| v > 0),
        severity: q.severity.filter(|&v| v > 0),
        ..Default::default()
    };

    let limit = q
        .limit
        .unwrap_or_else(export_max_rows)
        .clamp(1, export_max_rows());
    let mut bugs = match db.xml_export_page(
        &auth.user,
        &filter,
        q.after_id.unwrap_or_default(),
        limit + 1,
    ) {
        Ok(list) => list,
        Err(_) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Failed to query issues"),
    };
    let more = bugs.len() > limit;
    bugs.truncate(limit);

    let mut response = build_xml_response_for_bugs(&db, &auth.user, &bugs, "issues.xml");
    if more && response.status().is_success() {
        if let Some(last) = bugs.last() {
            response
                .headers_mut()
                .insert("x-next-after-id", last.id.into());
        }
    }
    response
}

pub async fn export_single_issue_xml(
    State(db): State<Db>,
    auth: ApiAuth,
    Path(id): Path<i64>,
) -> Response {
    if id <= 0 {
        return json_error(StatusCode::BAD_REQUEST, "Invalid issue id");
    }
    let bug = match db.get_bug(id) {
        Ok(Some(b)) => b,
        Ok(None) => return json_error(StatusCode::NOT_FOUND, format!("Issue #{} not found", id)),
        Err(_) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load issue"),
    };
    let eff = db
        .effective_access_level(&auth.user, bug.project_id)
        .unwrap_or(0);
    if !matches!(db.get_project_by_id(bug.project_id),Ok(Some(p)) if p.enabled!=0)
        || !Db::can_view_bug(auth.user.id, eff, &bug)
    {
        return json_error(StatusCode::FORBIDDEN, "Access denied to this issue");
    }

    build_xml_response_for_bugs(&db, &auth.user, &[bug], &format!("issue-{}.xml", id))
}

#[derive(Deserialize, Default, Debug)]
pub struct XmlImportQuery {
    pub project_id: Option<i64>,
}

fn validate_target_project(
    db: &Db,
    user: &User,
    projects_by_id: &HashMap<i64, Project>,
    project_id: i64,
) -> Result<(), (StatusCode, String)> {
    let proj = projects_by_id.get(&project_id).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            format!("Target project {} not found", project_id),
        )
    })?;
    if proj.enabled == 0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!(
                "Target project {} ('{}') is disabled",
                project_id, proj.name
            ),
        ));
    }
    let eff = db.effective_access_level(user, project_id).unwrap_or(0);
    if eff < ACCESS_REPORTER {
        return Err((
            StatusCode::FORBIDDEN,
            format!("Insufficient access to target project {}", project_id),
        ));
    }
    Ok(())
}

fn resolve_target_project_id(
    override_project_id: Option<i64>,
    issue: &ParsedXmlIssue,
    projects_by_id: &HashMap<i64, Project>,
    projects_by_name: &HashMap<String, i64>,
) -> Result<i64, (StatusCode, String)> {
    if let Some(pid) = override_project_id {
        return Ok(pid);
    }
    let name = issue.project_raw.trim();
    if let Some(pid) = projects_by_name.get(&name.to_ascii_lowercase()) {
        return Ok(*pid);
    }
    if let Some(pid) = if name.is_empty() {
        issue.project_id_attr
    } else if issue.project_id_attr.is_none() {
        name.parse::<i64>().ok()
    } else {
        None
    } {
        if projects_by_id.contains_key(&pid) {
            return Ok(pid);
        }
    }
    Err((
        StatusCode::BAD_REQUEST,
        format!(
            "Issue source id {}: project '{}' not found",
            issue.source_id, issue.project_raw
        ),
    ))
}

fn resolve_user_by_ref<'a>(
    user_ref: &ParsedUserRef,
    users_by_name: &'a HashMap<String, User>,
    users_by_id: &'a HashMap<i64, User>,
) -> Option<&'a User> {
    let lower = user_ref.name.trim().to_ascii_lowercase();
    if !lower.is_empty() {
        if let Some(u) = users_by_name.get(&lower) {
            return Some(u);
        }
    }
    if lower.is_empty() && user_ref.id > 0 {
        if let Some(u) = users_by_id.get(&user_ref.id) {
            return Some(u);
        }
    }
    None
}

fn resolve_category_id(
    cat_ref: Option<&ParsedCategoryRef>,
    effective_categories: &[Category],
) -> (i64, Option<String>) {
    if let Some(c) = cat_ref {
        let lower_name = c.name.trim().to_ascii_lowercase();
        if !lower_name.is_empty() {
            if let Some(found) = effective_categories
                .iter()
                .find(|ec| ec.name.to_ascii_lowercase() == lower_name)
            {
                return (found.id, None);
            }
        }
        if lower_name.is_empty() && c.id > 0 {
            if let Some(found) = effective_categories.iter().find(|ec| ec.id == c.id) {
                return (found.id, None);
            }
        }
        let fallback = effective_categories
            .iter()
            .find(|ec| ec.name.eq_ignore_ascii_case("General"))
            .or_else(|| effective_categories.first())
            .map(|ec| ec.id)
            .unwrap_or(1);
        let warn = if !lower_name.is_empty() {
            Some(format!(
                "Category '{}' not found in target project; defaulted to category #{}",
                c.name, fallback
            ))
        } else {
            None
        };
        (fallback, warn)
    } else {
        let fallback = effective_categories
            .iter()
            .find(|ec| ec.name.eq_ignore_ascii_case("General"))
            .or_else(|| effective_categories.first())
            .map(|ec| ec.id)
            .unwrap_or(1);
        (fallback, None)
    }
}

pub async fn import_issues_xml(
    State(db): State<Db>,
    auth: ApiAuth,
    Query(q): Query<XmlImportQuery>,
    body: Bytes,
) -> Response {
    if auth.user.access_level < ACCESS_ADMINISTRATOR {
        return json_error(
            StatusCode::FORBIDDEN,
            "Administrator access required to import XML issues",
        );
    }

    let max_bytes = max_xml_import_size();
    if body.len() > max_bytes {
        return json_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!("XML payload exceeds maximum size of {} bytes", max_bytes),
        );
    }

    let xml_str = match std::str::from_utf8(&body) {
        Ok(s) => s,
        Err(_) => return json_error(StatusCode::BAD_REQUEST, "XML payload must be valid UTF-8"),
    };

    let parsed = match parse_mantis_xml(xml_str) {
        Ok(p) => p,
        Err(msg) => return json_error(StatusCode::BAD_REQUEST, msg),
    };

    let all_projects = match db.list_all_projects() {
        Ok(list) => list,
        Err(_) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load projects"),
    };
    let projects_by_id: HashMap<i64, Project> =
        all_projects.iter().map(|p| (p.id, p.clone())).collect();
    let projects_by_name: HashMap<String, i64> = all_projects
        .iter()
        .map(|p| (p.name.to_ascii_lowercase(), p.id))
        .collect();

    if let Some(pid) = q.project_id {
        if pid <= 0 {
            return json_error(StatusCode::BAD_REQUEST, "Invalid target project_id");
        }
        if let Err((status, msg)) = validate_target_project(&db, &auth.user, &projects_by_id, pid) {
            return json_error(status, msg);
        }
    }

    let all_users = match db.list_users(None, false) {
        Ok(list) => list,
        Err(_) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, "Failed to load users"),
    };
    let users_by_name: HashMap<String, User> = all_users
        .iter()
        .map(|u| (u.username.to_ascii_lowercase(), u.clone()))
        .collect();
    let users_by_id: HashMap<i64, User> = all_users.iter().map(|u| (u.id, u.clone())).collect();

    let mut categories_cache: HashMap<i64, Vec<Category>> = HashMap::new();
    let mut prepared_issues: Vec<PreparedImportIssue> = Vec::with_capacity(parsed.issues.len());

    for mut issue in parsed.issues {
        let project_id = match resolve_target_project_id(
            q.project_id,
            &issue,
            &projects_by_id,
            &projects_by_name,
        ) {
            Ok(pid) => pid,
            Err((status, msg)) => return json_error(status, msg),
        };
        if let Err((status, msg)) =
            validate_target_project(&db, &auth.user, &projects_by_id, project_id)
        {
            return json_error(status, msg);
        }

        let mut warnings = Vec::new();
        if !issue.omitted.is_empty() {
            warnings.push(format!(
                "Issue {}: unsupported fields skipped: {}",
                issue.source_id,
                issue.omitted.join(", ")
            ));
        }

        let reporter_id = match resolve_user_by_ref(&issue.reporter, &users_by_name, &users_by_id)
            .filter(|u| u.enabled == 1)
        {
            Some(u) => u.id,
            None => {
                if !issue.reporter.name.is_empty() {
                    warnings.push(format!(
                        "Issue source id {}: reporter '{}' not found; defaulted to '{}'",
                        issue.source_id, issue.reporter.name, auth.user.username
                    ));
                }
                auth.user.id
            }
        };

        let handler_id = match issue.handler {
            Some(ref h_ref) if h_ref.id > 0 || !h_ref.name.is_empty() => {
                match resolve_user_by_ref(h_ref, &users_by_name, &users_by_id) {
                    Some(u)
                        if u.enabled == 1
                            && db.effective_access_level(u, project_id).unwrap_or(0)
                                >= ACCESS_DEVELOPER =>
                    {
                        Some(u.id)
                    }
                    _ => {
                        warnings.push(format!(
                            "Issue source id {}: handler '{}' is unavailable in project {}; left unassigned",
                            issue.source_id, h_ref.name, project_id
                        ));
                        None
                    }
                }
            }
            _ => None,
        };

        let eff_cats = categories_cache
            .entry(project_id)
            .or_insert_with(|| db.list_effective_categories(project_id).unwrap_or_default());
        let (category_id, cat_warn) = resolve_category_id(issue.category.as_ref(), eff_cats);
        if let Some(w) = cat_warn {
            warnings.push(format!("Issue source id {}: {}", issue.source_id, w));
        }

        for note in &mut issue.children.notes {
            note.author.id = users_by_name
                .get(&note.author.name.trim().to_ascii_lowercase())
                .filter(|u| u.enabled == 1)
                .map(|u| u.id)
                .unwrap_or_else(|| {
                    warnings.push(format!(
                        "Unknown or disabled note author on source issue {}, using importer",
                        issue.source_id
                    ));
                    auth.user.id
                });
        }
        if !issue.children.fields.is_empty() {
            let (Ok(fields), Ok(versions)) = (
                db.list_custom_fields_for_project(project_id),
                db.list_versions(project_id),
            ) else {
                return json_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to load field definitions",
                );
            };
            let mut linked = HashSet::new();
            let eff = db
                .effective_access_level(&auth.user, project_id)
                .unwrap_or_default();
            for value in &mut issue.children.fields {
                let Some(cf) = fields
                    .iter()
                    .find(|f| f.name == value.name && f.field_type == value.kind)
                else {
                    return json_error(
                        StatusCode::BAD_REQUEST,
                        format!("Link a matching custom field before import: {}", value.name),
                    );
                };
                if cf.access_level_rw > eff {
                    return json_error(StatusCode::FORBIDDEN, "Cannot write custom field");
                }
                if !linked.insert(cf.id) {
                    return json_error(StatusCode::BAD_REQUEST, "Duplicate custom field");
                }
                let possible = crate::models::resolve_possible_values(
                    &cf.possible_values,
                    &versions,
                    eff_cats,
                );
                if let Err(message) =
                    crate::models::validate_custom_field_value(cf, &value.value, &possible, false)
                {
                    return json_error(StatusCode::BAD_REQUEST, message);
                }
                value.id = cf.id;
            }
        }
        prepared_issues.push(PreparedImportIssue {
            parsed: issue,
            project_id,
            reporter_id,
            handler_id,
            category_id,
            warnings,
        });
    }

    let mut source_ids = HashSet::new();
    let mut all_warnings = Vec::new();
    for item in &prepared_issues {
        let issue = &item.parsed;
        if !source_ids.insert(issue.source_id) {
            return json_error(
                StatusCode::BAD_REQUEST,
                format!("Duplicate source ID {} in XML import", issue.source_id),
            );
        }
        if issue.source_id == issue.duplicate_id {
            return json_error(
                StatusCode::BAD_REQUEST,
                format!(
                    "Issue source id {}: <duplicate_id> cannot reference itself",
                    issue.source_id
                ),
            );
        }
        all_warnings.extend(item.warnings.iter().cloned());
    }
    for item in &prepared_issues {
        let target = item.parsed.duplicate_id;
        if target > 0 && !source_ids.contains(&target) {
            all_warnings.push(format!(
                "Issue {}: duplicate target {} is outside this import and was skipped",
                item.parsed.source_id, target
            ));
        }
    }
    let created = match db.import_xml_issues(auth.user.id, &prepared_issues) {
        Ok(ids) => ids,
        Err(_) => {
            return json_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "XML import failed. No issues were imported.",
            )
        }
    };
    let imported_json: Vec<Value> = prepared_issues
        .iter()
        .map(|item| {
            let new_id = created.get(&item.parsed.source_id);
            json!({
                "source_id": item.parsed.source_id,
                "id": new_id,
                "project_id": item.project_id,
                "summary": item.parsed.summary,
                "source_date_submitted": item.parsed.date_submitted,
                "source_last_updated": item.parsed.last_updated,
            })
        })
        .collect();

    (
        StatusCode::CREATED,
        Json(json!({
            "source_version": parsed.version,
            "source_format": parsed.format,
            "imported_count": imported_json.len(),
            "issues": imported_json,
            "warnings": all_warnings,
        })),
    )
        .into_response()
}

pub fn router() -> Router<Db> {
    let import_limit = max_xml_import_size();
    Router::new()
        .route(
            "/api/rest/issues/xml",
            get(export_issues_xml)
                .post(import_issues_xml)
                .layer(DefaultBodyLimit::max(import_limit)),
        )
        .route("/api/rest/issues/export/xml", get(export_issues_xml))
        .route(
            "/api/rest/issues/import/xml",
            post(import_issues_xml).layer(DefaultBodyLimit::max(import_limit)),
        )
        .route("/api/rest/issues/:id/xml", get(export_single_issue_xml))
}

// The PHP plugin adds one level of records to the flat DTD. Consume only
// the expected container, record and scalar elements. Never expand external entities.
fn read_children(
    reader: &mut Reader<&[u8]>,
    container: &str,
    children: &mut XmlChildren,
) -> Result<(), String> {
    use crate::models::{XmlAttachment, XmlField, XmlNote};
    let (record,allowed)=match container{
        "bugnotes"=>("bugnote","id reporter note view_state date_submitted last_modified note_type note_attr time_tracking"),
        "custom_fields"=>("custom_field","id name type value access_level_r"),
        "attachments"=>("attachment","id title filename filesize file_type date_added content"),
        _=>return Err("Invalid XML container".into())
    };
    let mut row = HashMap::<String, (Option<String>, String)>::new();
    let mut inside = false;
    loop {
        let event = reader.read_event().map_err(|e| e.to_string())?;
        match event {
            Event::End(e) if !inside && e.name().as_ref() == container.as_bytes() => return Ok(()),
            Event::Start(e) if !inside && e.name().as_ref() == record.as_bytes() => {
                inside = true;
            }
            Event::Text(e) if e.as_ref().iter().all(u8::is_ascii_whitespace) => (),
            Event::Comment(_) => (),
            Event::Start(_) | Event::Empty(_) if inside => {
                let empty = matches!(event, Event::Empty(_));
                let e = match event {
                    Event::Start(e) | Event::Empty(e) => e,
                    _ => return Err("Invalid field".into()),
                };
                let name = std::str::from_utf8(e.name().as_ref())
                    .map_err(|e| e.to_string())?
                    .to_owned();
                if !allowed.split_whitespace().any(|v| v == name) || row.contains_key(&name) {
                    return Err(format!("Unexpected or duplicate field {name}"));
                }
                let mut text = String::new();
                if !empty {
                    loop {
                        match reader.read_event().map_err(|e| e.to_string())? {
                            Event::Text(t) => {
                                text.push_str(&t.decode().map_err(|e| e.to_string())?)
                            }
                            Event::CData(t) => {
                                text.push_str(&t.decode().map_err(|e| e.to_string())?)
                            }
                            Event::GeneralRef(t) => {
                                let key = t.decode().map_err(|e| e.to_string())?;
                                if let Some(value) = resolve_xml_entity(&key) {
                                    text.push_str(value)
                                } else {
                                    text.push(parse_char_ref(&key).ok_or("Invalid entity")?)
                                }
                            }
                            Event::End(end) if end.name() == e.name() => break,
                            _ => return Err(format!("Invalid XML inside {name}")),
                        }
                    }
                }
                row.insert(name, (extract_id_attr(&e)?, text));
            }
            Event::End(end) if inside && end.name().as_ref() == record.as_bytes() => {
                let required = |key: &str| {
                    row.get(key)
                        .map(|v| v.1.as_str())
                        .ok_or_else(|| format!("Missing {record} {key}"))
                };
                let optional = |key: &str| row.get(key).map(|v| v.1.clone()).unwrap_or_default();
                let number = |key: &str| {
                    required(key)?
                        .trim()
                        .parse::<i64>()
                        .ok()
                        .filter(|n| *n >= 0)
                        .ok_or_else(|| format!("Invalid {record} {key}"))
                };
                let small = |key: &str| -> Result<i32, String> {
                    if !row.contains_key(key) {
                        return Ok(0);
                    }
                    i32::try_from(number(key)?).map_err(|_| format!("Invalid {key}"))
                };
                let attr = |key: &str| row.get(key).and_then(|v| v.0.clone());
                match record {
                    "bugnote" => children.notes.push(XmlNote {
                        author: ParsedUserRef {
                            id: require_id_attr_i64("reporter", attr("reporter"))?,
                            name: required("reporter")?.into(),
                        },
                        text: required("note")?.into(),
                        visibility: parse_view_state(attr("view_state"), required("view_state")?)?,
                        submitted: number("date_submitted")?,
                        modified: number("last_modified")?,
                        kind: small("note_type")?,
                        attr: optional("note_attr"),
                        minutes: small("time_tracking")?,
                    }),
                    "custom_field" => children.fields.push(XmlField {
                        id: number("id")?,
                        name: required("name")?.into(),
                        kind: small("type")?,
                        value: required("value")?.into(),
                    }),
                    _ => {
                        let filename = required("filename")?.to_string();
                        super::bugs::validate_attachment_filename(&filename)?;
                        if super::bugs::sanitize_download_filename(&filename) != filename {
                            return Err("Invalid attachment filename".into());
                        }
                        let data = super::api::decode_base64(required("content")?)?;
                        if data.len() > super::bugs::max_file_size()
                            || data.len() as i64 != number("filesize")?
                        {
                            return Err(
                                "Attachment size exceeds limit or differs from filesize".into()
                            );
                        }
                        children.attachments.push(XmlAttachment {
                            filename,
                            data,
                            title: optional("title"),
                            mime: super::bugs::sanitize_content_type(&optional("file_type")),
                            added: number("date_added")?,
                        });
                    }
                }
                row.clear();
                inside = false;
            }
            _ => return Err(format!("Malformed {container}")),
        }
    }
}

fn write_children(
    w: &mut Writer<Vec<u8>>,
    db: &Db,
    user: &User,
    b: &Bug,
    users_cache: &mut HashMap<i64, Option<String>>,
) -> Result<(), ExportError> {
    fn start(w: &mut Writer<Vec<u8>>, name: &str) -> Result<(), String> {
        w.write_event(Event::Start(BytesStart::new(name)))
            .map_err(|e| e.to_string())
    }
    fn end(w: &mut Writer<Vec<u8>>, name: &str) -> Result<(), String> {
        w.write_event(Event::End(BytesEnd::new(name)))
            .map_err(|e| e.to_string())
    }
    fn field(w: &mut Writer<Vec<u8>>, name: &str, val: impl ToString) -> Result<(), String> {
        write_text_element(w, name, None, &val.to_string())
    }
    let err = |_: rusqlite::Error| "Cannot load issue details".to_string();
    let eff = db.effective_access_level(user, b.project_id).map_err(err)?;
    if !Db::can_view_bug(user.id, eff, b) {
        return Err("Issue no longer visible".into());
    }
    if b.due_date > 1 {
        field(w, "due_date", b.due_date)?;
    }
    let mut fields = db.get_custom_field_values_for_bug(b.id).map_err(err)?;
    fields.retain(|cf| cf.access_level_r <= eff);
    if !fields.is_empty() {
        start(w, "custom_fields")?;
        for cf in fields {
            start(w, "custom_field")?;
            field(w, "id", cf.field_id)?;
            field(w, "name", cf.field_name)?;
            field(w, "type", cf.field_type)?;
            field(w, "value", cf.value)?;
            field(w, "access_level_r", cf.access_level_r)?;
            end(w, "custom_field")?;
        }
        end(w, "custom_fields")?;
    }
    let mut notes = db.list_bugnotes(b.id, eff).map_err(err)?;
    let threshold = db
        .get_workflow_thresholds(b.project_id, 0)
        .view_private_bugnote;
    notes.retain(|n| n.view_state == VIEW_STATE_PUBLIC || eff >= threshold);
    if !notes.is_empty() {
        start(w, "bugnotes")?;
        for n in notes {
            start(w, "bugnote")?;
            field(w, "id", n.id)?;
            let note_author = lookup_username(db, users_cache, n.reporter_id)?.unwrap_or_default();
            write_text_element(w, "reporter", Some(n.reporter_id.to_string()), &note_author)?;
            field(w, "note", n.note)?;
            write_text_element(
                w,
                "view_state",
                Some(n.view_state.to_string()),
                // PHP 2.28.4 compares note text to VS_PRIVATE, unlike issue attributes.
                &n.view_state.to_string(),
            )?;
            field(w, "date_submitted", n.date_submitted)?;
            field(w, "last_modified", n.last_modified)?;
            field(w, "note_type", n.note_type)?;
            field(w, "note_attr", n.note_attr)?;
            field(w, "time_tracking", n.time_tracking)?;
            end(w, "bugnote")?;
        }
        end(w, "bugnotes")?;
    }
    let files = db.list_bug_files(b.id).map_err(err)?;
    if !files.is_empty() {
        let dir = std::env::var("MANTIS_UPLOAD_DIR").unwrap_or_default();
        start(w, "attachments")?;
        for meta in files {
            if meta.filesize < 0 || meta.filesize as u64 > super::bugs::max_file_size() as u64 {
                return Err(ExportError::TooLarge(
                    b.id,
                    "Attachment exceeds MANTIS_MAX_FILE_SIZE.",
                ));
            }
            let (file, bytes) = db
                .get_bug_file(meta.id, &dir)
                .map_err(err)?
                .ok_or("Attachment missing")?;
            if file.bug_id != b.id || bytes.len() as i64 != file.filesize {
                return Err("Inconsistent attachment".into());
            }
            start(w, "attachment")?;
            field(w, "id", file.id)?;
            field(w, "title", file.title)?;
            field(w, "filename", file.filename)?;
            field(w, "filesize", file.filesize)?;
            field(w, "file_type", file.file_type)?;
            field(w, "date_added", file.date_added)?;
            field(w, "content", super::api::encode_base64(&bytes))?;
            end(w, "attachment")?;
            if w.get_ref().len() > max_xml_import_size() {
                return Err(ExportError::TooLarge(b.id,"XML exceeds MANTIS_XML_MAX_BYTES. Reduce the batch or raise the configured limit."));
            }
        }
        end(w, "attachments")?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "issue_xml_test.rs"]
mod tests;
