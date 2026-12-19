use crate::auth::AuthContext;
use crate::models::{
    build_csv_export_url, build_excel_export_url, build_filter_permalink_url,
    build_issues_rss_url_for, build_print_all_bug_page_url, build_view_all_bug_page_url,
    build_word_export_url, clamp_per_page, default_columns_for_context,
    parse_custom_field_column_id, sanitize_spreadsheet_cell, standard_column_label, Bug, BugFile,
    BugFilter, BugFull, BugHistory, BugPriority, BugRelationship, BugReproducibility,
    BugResolution, BugRevision, BugSeverity, BugStatus, BugTag, Bugnote, Category, ColumnContext,
    CustomField, CustomFieldType, CustomFieldValue, JiraLink, ListBugsQuery, MyViewBox,
    MyViewConfig, ProjectVersion, RelationshipType, SavedFilter, Tag, TimelineEvent, User,
    ViewState, FILTER_MATCH_ANY,
};
use crate::views::layout::render_layout;
use crate::views::{
    format_date, format_timestamp, html_escape, render_status_badge, render_status_legend,
    xml_escape,
};
use axum::response::Html;
use std::collections::{HashMap, HashSet};

pub fn format_history_value(
    field_name: &str,
    val: &str,
    users_map: &HashMap<i64, String>,
    categories_map: &HashMap<i64, String>,
) -> String {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    match field_name {
        "status" => {
            if let Ok(code) = trimmed.parse::<i32>() {
                if let Some(st) = BugStatus::from_i32(code) {
                    return crate::views::locale::tr(st.as_str()).to_string();
                }
            }
            trimmed.to_string()
        }
        "resolution" => {
            if let Ok(code) = trimmed.parse::<i32>() {
                if let Some(res) = BugResolution::from_i32(code) {
                    return crate::views::locale::tr(res.as_str()).to_string();
                }
            }
            trimmed.to_string()
        }
        "priority" => {
            if let Ok(code) = trimmed.parse::<i32>() {
                if let Some(pr) = BugPriority::from_i32(code) {
                    return crate::views::locale::tr(pr.as_str()).to_string();
                }
            }
            trimmed.to_string()
        }
        "severity" => {
            if let Ok(code) = trimmed.parse::<i32>() {
                if let Some(sev) = BugSeverity::from_i32(code) {
                    return crate::views::locale::tr(sev.as_str()).to_string();
                }
            }
            trimmed.to_string()
        }
        "reproducibility" => {
            if let Ok(code) = trimmed.parse::<i32>() {
                if let Some(rep) = BugReproducibility::from_i32(code) {
                    return crate::views::locale::tr(rep.as_str()).to_string();
                }
            }
            trimmed.to_string()
        }
        "view_state" => {
            if let Ok(code) = trimmed.parse::<i32>() {
                if let Some(vs) = ViewState::from_i32(code) {
                    return crate::views::locale::tr(vs.as_str()).to_string();
                }
            }
            trimmed.to_string()
        }
        "sticky" => {
            if trimmed == "1" {
                "yes".to_string()
            } else if trimmed == "0" {
                "no".to_string()
            } else {
                trimmed.to_string()
            }
        }
        "due_date" => {
            if let Ok(ts) = trimmed.parse::<i64>() {
                if ts > 0 {
                    let d = format_date(ts);
                    if !d.is_empty() {
                        return d;
                    }
                } else if ts == 0 {
                    return "none".to_string();
                }
            }
            trimmed.to_string()
        }
        "handler_id" => {
            if let Ok(uid) = trimmed.parse::<i64>() {
                if uid == 0 {
                    return "none".to_string();
                }
                if let Some(uname) = users_map.get(&uid) {
                    return uname.clone();
                }
                return format!("user#{}", uid);
            }
            trimmed.to_string()
        }
        "category_id" => {
            if let Ok(cid) = trimmed.parse::<i64>() {
                if cid == 0 {
                    return "none".to_string();
                }
                if let Some(cname) = categories_map.get(&cid) {
                    return cname.clone();
                }
                return format!("category#{}", cid);
            }
            trimmed.to_string()
        }
        "bugnote_view_state" => {
            if trimmed == "50" {
                "private".to_string()
            } else if trimmed == "10" {
                "public".to_string()
            } else {
                trimmed.to_string()
            }
        }
        "bugnote_updated" => {
            if let Ok(nid) = trimmed.parse::<i64>() {
                return format!("bugnote #{:07}", nid);
            }
            trimmed.to_string()
        }
        _ => trimmed.to_string(),
    }
}

pub fn render_bug_history_html(
    history: &[BugHistory],
    users_map: &HashMap<i64, String>,
    categories_map: &HashMap<i64, String>,
) -> String {
    if history.is_empty() {
        return format!("<p>{}</p>", crate::views::locale::tr("No history entries."));
    }
    let mut history_html = String::from(if crate::views::locale::language() == "vi" {
        r#"<table class="data-table"><thead><tr><th>Ngày sửa</th><th>Tên đăng nhập</th><th>Trường</th><th>Thay đổi</th></tr></thead><tbody>"#
    } else {
        r#"<table class="data-table"><thead><tr><th>Date Modified</th><th>Username</th><th>Field</th><th>Change</th></tr></thead><tbody>"#
    });
    for h in history {
        let uname = users_map
            .get(&h.user_id)
            .cloned()
            .unwrap_or_else(|| format!("user#{}", h.user_id));
        let change_desc = if h.type_ == 1 && h.field_name.is_empty() {
            crate::views::locale::tr("New Issue").to_string()
        } else if h.field_name == "monitor_added" || (h.type_ == 12 && h.field_name.is_empty()) {
            let target = if !h.new_value.is_empty() {
                h.new_value.clone()
            } else if let Ok(uid) = h.old_value.parse::<i64>() {
                users_map.get(&uid).cloned().unwrap_or(h.old_value.clone())
            } else {
                h.old_value.clone()
            };
            format!(
                "{}: {}",
                crate::views::locale::tr("Monitor Added"),
                html_escape(&target)
            )
        } else if h.field_name == "monitor_removed" || (h.type_ == 13 && h.field_name.is_empty()) {
            let target = if !h.old_value.is_empty() {
                h.old_value.clone()
            } else if let Ok(uid) = h.new_value.parse::<i64>() {
                users_map.get(&uid).cloned().unwrap_or(h.new_value.clone())
            } else {
                h.new_value.clone()
            };
            format!(
                "{}: {}",
                crate::views::locale::tr("Monitor Removed"),
                html_escape(&target)
            )
        } else {
            let formatted_old =
                format_history_value(&h.field_name, &h.old_value, users_map, categories_map);
            let formatted_new =
                format_history_value(&h.field_name, &h.new_value, users_map, categories_map);
            format!(
                "{} =&gt; {}",
                html_escape(&formatted_old),
                html_escape(&formatted_new)
            )
        };
        history_html.push_str(&format!(
            r#"<tr>
                <td class="w-[150px] whitespace-nowrap">{}</td>
                <td class="w-[150px]">{}</td>
                <td class="w-[180px]">{}</td>
                <td>{}</td>
            </tr>"#,
            format_timestamp(h.date_modified),
            html_escape(&uname),
            html_escape(&h.field_name),
            change_desc
        ));
    }
    history_html.push_str("</tbody></table>");
    history_html
}

pub fn status_label(v: i32) -> &'static str {
    BugStatus::from_i32(v)
        .map(|s| crate::views::locale::tr(s.as_str()))
        .unwrap_or("unknown")
}

pub fn priority_label(v: i32) -> &'static str {
    BugPriority::from_i32(v)
        .map(|p| crate::views::locale::tr(p.as_str()))
        .unwrap_or("unknown")
}

pub fn severity_label(v: i32) -> &'static str {
    BugSeverity::from_i32(v)
        .map(|s| crate::views::locale::tr(s.as_str()))
        .unwrap_or("unknown")
}

pub fn reproducibility_label(v: i32) -> &'static str {
    BugReproducibility::from_i32(v)
        .map(|r| crate::views::locale::tr(r.as_str()))
        .unwrap_or("unknown")
}

pub fn resolution_label(v: i32) -> &'static str {
    BugResolution::from_i32(v)
        .map(|r| crate::views::locale::tr(r.as_str()))
        .unwrap_or("unknown")
}

pub fn relationship_label(v: i32) -> &'static str {
    RelationshipType::from_i32(v)
        .map(|r| crate::views::locale::tr(r.as_str()))
        .unwrap_or("related to")
}

#[derive(Debug, Clone, Default)]
pub struct MyViewMeta {
    pub categories_map: HashMap<i64, String>,
    pub projects_map: HashMap<i64, String>,
    pub editable_bug_ids: HashSet<i64>,
    pub timeline_events: Vec<TimelineEvent>,
    pub users_map: HashMap<i64, String>,
    pub active_project_id: i64,
}

#[derive(Debug, Clone, Default)]
pub struct ViewIssuesMeta {
    pub note_counts: HashMap<i64, usize>,
    pub file_counts: HashMap<i64, usize>,
    pub editable_bug_ids: HashSet<i64>,
    pub columns: Vec<String>,
    pub versions: Vec<String>,
    pub filter_custom_fields: Vec<(CustomField, Vec<String>)>,
    pub custom_field_labels: HashMap<String, String>,
    pub custom_field_values: HashMap<(i64, i64), String>,
    pub bug_tags_map: HashMap<i64, Vec<String>>,
    pub bug_texts_map: HashMap<i64, (String, String, String)>,
    pub can_save_public: Option<bool>,
    pub can_save_filter: Option<bool>,
    pub deletable_filter_ids: Option<HashSet<i64>>,
}

pub fn render_priority_icon(priority: i32) -> String {
    let label = priority_label(priority);
    match priority {
        20 => format!(
            r#"<i class="fa fa-chevron-down text-emerald-600" title="{}" aria-hidden="true"></i>"#,
            label
        ),
        30 => format!(
            r#"<i class="fa fa-minus text-amber-500" title="{}" aria-hidden="true"></i>"#,
            label
        ),
        40 => format!(
            r#"<i class="fa fa-chevron-up text-red-600" title="{}" aria-hidden="true"></i>"#,
            label
        ),
        50 => format!(
            r#"<i class="fa fa-arrow-up text-red-600" title="{}" aria-hidden="true"></i>"#,
            label
        ),
        60 => format!(
            r#"<i class="fa fa-exclamation-triangle text-red-600" title="{}" aria-hidden="true"></i>"#,
            label
        ),
        _ => format!(
            r#"<span class="inline-block w-3 text-center text-gray-400" title="{}">&nbsp;</span>"#,
            label
        ),
    }
}

pub fn render_status_square(status: i32) -> String {
    let label = status_label(status);
    let swatch_cls = match status {
        10 | 20 | 30 | 40 | 50 | 80 | 90 => format!("status-swatch-{}", status),
        _ => "status-swatch-default".to_string(),
    };
    format!(
        r#"<i class="fa fa-square fa-status-box {}" title="{}" aria-hidden="true"></i>"#,
        swatch_cls,
        html_escape(label)
    )
}

fn my_view_box_meta_attrs(title: &str) -> (&'static str, &'static str) {
    match title {
        "Assigned to Me (Unresolved)" => ("my_view_assigned", "fa-user"),
        "Unassigned" => ("my_view_unassigned", "fa-inbox"),
        "Reported by Me" => ("my_view_reported", "fa-bug"),
        "Resolved" => ("my_view_resolved", "fa-check-square-o"),
        "Recently Modified" => ("my_view_recent", "fa-history"),
        "Monitored by Me" => ("my_view_monitored", "fa-eye"),
        _ => ("my_view_box", "fa-list-alt"),
    }
}

pub fn render_my_view_box(title: &str, link: &str, bugs: &[Bug]) -> String {
    let (widget_id, icon) = my_view_box_meta_attrs(title);
    render_my_view_box_with_meta(title, link, bugs, widget_id, icon, &MyViewMeta::default())
}

pub fn render_my_view_box_with_meta(
    title: &str,
    link: &str,
    bugs: &[Bug],
    widget_id: &str,
    icon: &str,
    meta: &MyViewMeta,
) -> String {
    let mut rows = String::new();
    let shown_count = bugs.len().min(10);
    let range_badge = if bugs.is_empty() {
        "0".to_string()
    } else {
        format!("1 - {} / {}", shown_count, bugs.len())
    };

    if bugs.is_empty() {
        rows.push_str(
            if crate::views::locale::language()=="vi" {r#"<tr><td colspan="2" class="text-center py-3 text-xs text-gray-500">Không tìm thấy vấn đề nào.</td></tr>"#} else {r#"<tr><td colspan="2" class="text-center py-3 text-xs text-gray-500">No issues found.</td></tr>"#},
        );
    } else {
        for b in bugs.iter().take(10) {
            let status_square = render_status_square(b.status);
            let priority_icon = render_priority_icon(b.priority);
            let edit_link = if meta.editable_bug_ids.contains(&b.id) {
                format!(
                    r#"<a href="/update_bug_page/{}" class="text-gray-600 hover:text-blue-600" title="Edit"><i class="fa fa-pencil" aria-hidden="true"></i></a>"#,
                    b.id
                )
            } else {
                String::new()
            };
            let priv_icon = if b.view_state == 50 {
                r#"<i class="fa fa-lock text-gray-400" title="private" aria-hidden="true"></i>"#
            } else {
                ""
            };
            let sticky_icon = if b.sticky == 1 {
                r#" <i class="fa fa-thumb-tack text-amber-600" title="Sticky" aria-hidden="true"></i>"#
            } else {
                ""
            };
            let resolved_cls = if b.status >= 80 {
                " issue-link-resolved"
            } else {
                ""
            };
            let cat_name = meta
                .categories_map
                .get(&b.category_id)
                .map(|s| s.as_str())
                .unwrap_or("General");
            let proj_prefix = if meta.active_project_id == 0 {
                meta.projects_map
                    .get(&b.project_id)
                    .map(|p| format!("[{}] ", html_escape(p)))
                    .unwrap_or_default()
            } else {
                String::new()
            };

            let updated_caption = crate::views::locale::tr("Updated");
            rows.push_str(&format!(
                r#"<tr>
                    <td class="w-32 whitespace-nowrap align-top">
                        <div class="flex items-center gap-1.5">
                            {}
                            {}
                            {}
                            {}
                        </div>
                        <div class="mt-0.5">
                            <a href="/view_bug_page/{}" class="font-bold{}">{:07}</a>
                        </div>
                    </td>
                    <td class="align-top">
                        <div>
                            <a href="/view_bug_page/{}" class="font-semibold hover:underline{}">{}</a>{}
                        </div>
                        <div class="text-[11px] text-gray-500 mt-0.5">
                            {}{} &middot; {} &middot; {updated_caption}: {}
                        </div>
                    </td>
                </tr>"#,
                status_square,
                edit_link,
                priority_icon,
                priv_icon,
                b.id,
                resolved_cls,
                b.id,
                b.id,
                resolved_cls,
                html_escape(&b.summary),
                sticky_icon,
                proj_prefix,
                html_escape(cat_name),
                html_escape(status_label(b.status)),
                format_timestamp(b.last_updated)
            ));
        }
    }

    format!(
        r#"<div class="widget-box widget-color-blue2 !mb-0" data-widget-id="{}">
            <div class="widget-header widget-header-small">
                <h4 class="widget-title lighter">
                    <i class="fa {}" aria-hidden="true"></i>
                    <a href="{}" class="text-white hover:text-white hover:underline">{}</a>
                    <span class="badge badge-toolbar-count">{}</span>
                </h4>
                <div class="widget-toolbar">
                    <div class="widget-menu">
                        <a class="btn btn-white btn-round btn-sm" href="{}">{i18n_view_issues}</a>
                    </div>
                    <button type="button" data-action="collapse" aria-expanded="true" title="Toggle section">
                        <i class="fa fa-chevron-up" aria-hidden="true"></i>
                    </button>
                </div>
            </div>
            <div class="widget-body !p-0">
                <div class="widget-main !p-0">
                    <div class="table-responsive">
                        <table class="data-table !mb-0 !border-0">
                            <tbody>{}</tbody>
                        </table>
                    </div>
                </div>
            </div>
        </div>"#,
        html_escape(widget_id),
        html_escape(icon),
        html_escape(link),
        html_escape(crate::views::locale::tr(title)),
        range_badge,
        html_escape(link),
        rows,
        i18n_view_issues = crate::views::locale::tr("View Issues"),
    )
}

fn describe_timeline_event(
    ev: &TimelineEvent,
    users_map: &HashMap<i64, String>,
) -> (&'static str, &'static str, String) {
    use crate::views::locale::tr;
    if ev.type_ == 1 && ev.field_name.is_empty() {
        return ("fa-plus", "bg-emerald-600", tr("created issue").to_string());
    }
    match ev.field_name.as_str() {
        "bugnote_added" => (
            "fa-comment-o",
            "bg-sky-600",
            tr("commented on issue").to_string(),
        ),
        "bugnote_updated" => (
            "fa-pencil",
            "bg-sky-600",
            tr("edited a note on issue").to_string(),
        ),
        "bugnote_view_state" => (
            "fa-eye-slash",
            "bg-slate-600",
            tr("updated note visibility on issue").to_string(),
        ),
        "status" => {
            let old_code = ev.old_value.trim().parse::<i32>().unwrap_or(0);
            let new_code = ev.new_value.trim().parse::<i32>().unwrap_or(0);
            if old_code < 90 && new_code >= 90 {
                (
                    "fa-power-off",
                    "bg-gray-600",
                    tr("closed issue").to_string(),
                )
            } else if old_code < 80 && new_code >= 80 {
                (
                    "fa-thumbs-o-up",
                    "bg-green-600",
                    tr("resolved issue").to_string(),
                )
            } else if old_code >= 80 && new_code < 80 {
                (
                    "fa-refresh",
                    "bg-amber-600",
                    tr("reopened issue").to_string(),
                )
            } else {
                (
                    "fa-exchange",
                    "bg-blue-600",
                    tr("set status to {} on issue").replacen(
                        "{}",
                        &html_escape(status_label(new_code)),
                        1,
                    ),
                )
            }
        }
        "handler_id" => {
            let new_uid = ev.new_value.trim().parse::<i64>().unwrap_or(0);
            if new_uid > 0 {
                let target = users_map
                    .get(&new_uid)
                    .cloned()
                    .unwrap_or_else(|| format!("user#{}", new_uid));
                (
                    "fa-user",
                    "bg-indigo-600",
                    tr("assigned to {} on issue").replacen("{}", &html_escape(&target), 1),
                )
            } else {
                (
                    "fa-user",
                    "bg-slate-500",
                    tr("unassigned issue").to_string(),
                )
            }
        }
        "file_added" => (
            "fa-paperclip",
            "bg-teal-600",
            tr("attached {} to issue").replacen("{}", &html_escape(&ev.new_value), 1),
        ),
        "file_deleted" => (
            "fa-trash-o",
            "bg-red-600",
            tr("removed {} from issue").replacen("{}", &html_escape(&ev.old_value), 1),
        ),
        "tag_attached" => (
            "fa-tag",
            "bg-purple-600",
            tr("tagged {} on issue").replacen("{}", &html_escape(&ev.new_value), 1),
        ),
        "tag_detached" => (
            "fa-tag",
            "bg-slate-500",
            tr("untagged {} on issue").replacen("{}", &html_escape(&ev.old_value), 1),
        ),
        "monitor_added" => (
            "fa-eye",
            "bg-cyan-600",
            tr("added monitor on issue").to_string(),
        ),
        "monitor_removed" => (
            "fa-eye-slash",
            "bg-slate-500",
            tr("removed monitor on issue").to_string(),
        ),
        "project_id" => ("fa-arrows", "bg-amber-600", tr("moved issue").to_string()),
        "created_from" | "cloned_to" => ("fa-copy", "bg-blue-600", tr("cloned issue").to_string()),
        other if !other.is_empty() => (
            "fa-edit",
            "bg-blue-500",
            tr("updated {} on issue").replacen("{}", &html_escape(tr(other)), 1),
        ),
        _ => (
            "fa-info-circle",
            "bg-blue-500",
            tr("updated issue").to_string(),
        ),
    }
}

pub fn render_timeline_widget(
    events: &[TimelineEvent],
    users_map: &HashMap<i64, String>,
) -> String {
    let body_html = if events.is_empty() {
        if crate::views::locale::language()=="vi" {r#"<div class="widget-main"><p class="text-xs text-gray-500 text-center py-6 m-0">Không có hoạt động gần đây.</p></div>"#} else {r#"<div class="widget-main"><p class="text-xs text-gray-500 text-center py-6 m-0">No recent activity found.</p></div>"#}.to_string()
    } else {
        let mut items = String::new();
        for ev in events {
            let (icon, bg_cls, action_desc) = describe_timeline_event(ev, users_map);
            let resolved_cls = if ev.bug_status >= 80 {
                " issue-link-resolved"
            } else {
                ""
            };
            items.push_str(&format!(
                r#"<div class="profile-activity flex items-start gap-2.5 px-3 py-2.5 text-xs">
                    <span class="thumbicon {} text-white shrink-0"><i class="fa {}" aria-hidden="true"></i></span>
                    <div class="min-w-0 flex-1">
                        <div>
                            <strong>{}</strong> {} <a href="/view_bug_page/{}" class="font-bold{}">{:07}</a>
                        </div>
                        <div class="text-gray-600 truncate mt-0.5" title="{}">{}</div>
                        <div class="text-[11px] text-gray-400 mt-0.5">
                            <i class="fa fa-clock-o" aria-hidden="true"></i> {}
                        </div>
                    </div>
                </div>"#,
                bg_cls,
                icon,
                html_escape(&ev.username),
                action_desc,
                ev.bug_id,
                resolved_cls,
                ev.bug_id,
                html_escape(&ev.bug_summary),
                html_escape(&ev.bug_summary),
                format_timestamp(ev.date_modified)
            ));
        }
        format!(
            r#"<div class="widget-main !p-0"><div class="profile-feed divide-y divide-gray-200">{}</div></div>"#,
            items
        )
    };

    format!(
        r#"<div id="timeline" class="widget-box widget-color-blue2 !mb-0" data-widget-id="my_view_timeline">
            <div class="widget-header widget-header-small">
                <h4 class="widget-title lighter">
                    <i class="fa fa-clock-o" aria-hidden="true"></i> {i18n_timeline}
                </h4>
                <div class="widget-toolbar">
                    <button type="button" data-action="collapse" aria-expanded="true" title="Toggle Timeline">
                        <i class="fa fa-chevron-up" aria-hidden="true"></i>
                    </button>
                </div>
            </div>
            <div class="widget-body !p-0">
                {}
            </div>
        </div>"#,
        body_html,
        i18n_timeline = crate::views::locale::tr("Timeline"),
    )
}

fn my_view_box_link(kind: MyViewBox, user_id: i64) -> String {
    match kind {
        MyViewBox::Assigned => format!("/view_all_bug_page?handler_id={}&hide_status=80", user_id),
        MyViewBox::Unassigned => "/view_all_bug_page?handler_id=-1&hide_status=80".to_string(),
        MyViewBox::Reported => format!("/view_all_bug_page?reporter_id={}", user_id),
        MyViewBox::Resolved => "/view_all_bug_page?status=80".to_string(),
        MyViewBox::RecentMod => "/view_all_bug_page".to_string(),
        MyViewBox::Monitored => format!("/view_all_bug_page?monitored_by={}", user_id),
        MyViewBox::Feedback => format!("/view_all_bug_page?reporter_id={}&status=20", user_id),
        MyViewBox::Verify => format!("/view_all_bug_page?reporter_id={}&status=80", user_id),
        MyViewBox::MyComments => format!("/view_all_bug_page?commented_by={}", user_id),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_my_view_page(
    ctx: &AuthContext,
    assigned_to_me: &[Bug],
    unassigned: &[Bug],
    reported_by_me: &[Bug],
    resolved: &[Bug],
    recently_modified: &[Bug],
    monitored_by_me: &[Bug],
    meta: &MyViewMeta,
) -> Html<String> {
    let boxes = vec![
        (MyViewBox::Assigned, assigned_to_me.to_vec()),
        (MyViewBox::Unassigned, unassigned.to_vec()),
        (MyViewBox::Reported, reported_by_me.to_vec()),
        (MyViewBox::Resolved, resolved.to_vec()),
        (MyViewBox::RecentMod, recently_modified.to_vec()),
        (MyViewBox::Monitored, monitored_by_me.to_vec()),
    ];
    render_my_view_page_configured(ctx, &boxes, meta, true, None, None)
}

pub fn render_my_view_page_configured(
    ctx: &AuthContext,
    boxes: &[(MyViewBox, Vec<Bug>)],
    meta: &MyViewMeta,
    show_timeline: bool,
    flash_msg: Option<&str>,
    flash_err: Option<&str>,
) -> Html<String> {
    let err_banner = flash_err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let mut boxes_html = String::new();
    if boxes.is_empty() {
        boxes_html.push_str(
            if crate::views::locale::language()=="vi" {r#"<div class="widget-box widget-color-blue2">
                <div class="widget-header"><h4 class="widget-title"><i class="fa fa-sliders" aria-hidden="true"></i> Tổng quan</h4></div>
                <div class="widget-body text-xs">Chưa bật mục nào trên trang tổng quan. Vào <a href="/my_view_config_page">Cấu hình trang tổng quan</a> để chọn các mục.</div>
            </div>"#} else {r#"<div class="widget-box widget-color-blue2">
                <div class="widget-header"><h4 class="widget-title"><i class="fa fa-sliders" aria-hidden="true"></i> My View</h4></div>
                <div class="widget-body text-xs">No My View boxes are enabled. Visit <a href="/my_view_config_page">Configure My View</a> to choose your sections.</div>
            </div>"#},
        );
    } else {
        for (kind, bugs) in boxes {
            let link = my_view_box_link(*kind, ctx.user.id);
            boxes_html.push_str(&render_my_view_box_with_meta(
                kind.label(),
                &link,
                bugs,
                kind.widget_id(),
                kind.icon(),
                meta,
            ));
        }
    }

    let layout_body = if show_timeline {
        let timeline_html = render_timeline_widget(&meta.timeline_events, &meta.users_map);
        format!(
            r#"<div class="grid grid-cols-1 lg:grid-cols-12 gap-4 items-start">
                <div class="lg:col-span-7 space-y-4">
                    {boxes_html}
                </div>
                <div class="lg:col-span-5">
                    {timeline_html}
                </div>
            </div>"#
        )
    } else {
        format!(
            r#"<div class="grid grid-cols-1 lg:grid-cols-2 gap-4 items-start">
                {boxes_html}
            </div>"#
        )
    };

    let content = format!(
        r#"{err_banner}
        <div class="flex flex-wrap items-center justify-between gap-2 mb-3">
            <h2 class="section-title mb-0 border-none"><i class="fa fa-dashboard" aria-hidden="true"></i> {i18n_my_view}</h2>
            <a href="/my_view_config_page" class="btn btn-white btn-round btn-sm">
                <i class="fa fa-sliders" aria-hidden="true"></i> {i18n_configure_my_view}
            </a>
        </div>
        {layout_body}
        {legend}"#,
        err_banner = err_banner,
        layout_body = layout_body,
        legend = render_status_legend(),
        i18n_my_view = crate::views::locale::tr("My View"),
        i18n_configure_my_view = crate::views::locale::tr("Configure My View"),
    );

    render_layout("My View", ctx, flash_msg, &content)
}

pub fn render_my_view_config_page(
    ctx: &AuthContext,
    cfg: &MyViewConfig,
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let err_banner = err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let mut rows_html = String::new();
    for (idx, entry) in cfg.boxes.iter().enumerate() {
        let Some(kind) = MyViewBox::from_key(&entry.key) else {
            continue;
        };
        let row_cls = if idx % 2 == 0 {
            "zebra-odd"
        } else {
            "zebra-even"
        };
        let checked = if entry.enabled { "checked" } else { "" };
        rows_html.push_str(&format!(
            r#"<tr class="{row_cls}">
                <td class="text-center">
                    <input type="checkbox" id="enabled_{key}" name="enabled_{key}" value="1" {checked}>
                </td>
                <td>
                    <label for="enabled_{key}" class="font-semibold cursor-pointer">
                        <i class="fa {icon} mr-1 text-blue-700" aria-hidden="true"></i> {label}
                    </label>
                </td>
                <td class="text-xs text-gray-600">{desc}</td>
                <td class="text-center">
                    <div class="inline-flex items-center gap-1 justify-center">
                        <input type="number" name="order_{key}" value="{order}" min="1" max="99" class="!w-16 text-center text-xs" aria-label="Order for {label}">
                        <button type="button" class="btn btn-white btn-round btn-sm" data-move-box="up" title="Move Up" aria-label="Move {label} up"><i class="fa fa-arrow-up" aria-hidden="true"></i></button>
                        <button type="button" class="btn btn-white btn-round btn-sm" data-move-box="down" title="Move Down" aria-label="Move {label} down"><i class="fa fa-arrow-down" aria-hidden="true"></i></button>
                    </div>
                </td>
            </tr>"#,
            row_cls = row_cls,
            key = kind.key(),
            checked = checked,
            icon = kind.icon(),
            label = html_escape(crate::views::locale::tr(kind.label())),
            desc = html_escape(kind.description()),
            order = entry.order,
        ));
    }

    let timeline_checked = if cfg.show_timeline { "checked" } else { "" };

    let content = format!(
        r#"{err_banner}
        <div class="widget-box widget-color-blue2">
            <div class="widget-header widget-header-small">
                <h4 class="widget-title lighter">
                    <i class="fa fa-sliders" aria-hidden="true"></i> {i18n_configure_my_view_boxes_9_boxes_amp}
                </h4>
                <div class="widget-toolbar">
                    <a href="/my_view_page" class="btn btn-white btn-round btn-sm">
                        <i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back_to_my_view}
                    </a>
                </div>
            </div>
            <div class="widget-body">
                <form method="POST" action="/my_view_config_update">
                    <div class="table-responsive">
                        <table id="my-view-config-table" class="data-table">
                            <thead>
                                <tr>
                                    <th class="w-16 text-center">{i18n_visible}</th>
                                    <th>{i18n_box}</th>
                                    <th>{i18n_description}</th>
                                    <th class="w-40 text-center">{i18n_order}</th>
                                </tr>
                            </thead>
                            <tbody>
                                {rows_html}
                            </tbody>
                        </table>
                    </div>
                    <div class="mt-3 p-3 bg-gray-50 border border-gray-200 rounded">
                        <label class="inline-flex items-center gap-2 text-xs font-semibold cursor-pointer">
                            <input type="checkbox" name="show_timeline" value="1" {timeline_checked}>
                            <span>{i18n_show_activity_timeline_panel_on_my_}</span>
                        </label>
                    </div>
                    <div class="mt-3 flex flex-wrap items-center gap-2">
                        <button type="submit" class="btn btn-primary btn-sm">
                            <i class="fa fa-save" aria-hidden="true"></i> {i18n_save_my_view_layout}
                        </button>
                        <a href="/my_view_page" class="btn btn-white btn-round btn-sm">{i18n_cancel}</a>
                    </div>
                </form>
                <div class="mt-4 pt-3 border-t border-gray-200">
                    <form method="POST" action="/my_view_config_update" class="inline-form">
                        <input type="hidden" name="action" value="reset">
                        <button type="submit" class="btn btn-white btn-round btn-sm" data-confirm="Reset My View layout to defaults?">
                            <i class="fa fa-undo" aria-hidden="true"></i> {i18n_reset_to_defaults}
                        </button>
                    </form>
                </div>
            </div>
        </div>"#,
        err_banner = err_banner,
        rows_html = rows_html,
        timeline_checked = timeline_checked,
        i18n_configure_my_view_boxes_9_boxes_amp =
            crate::views::locale::tr("Configure My View Boxes (9 Boxes &amp; Timeline)"),
        i18n_back_to_my_view = crate::views::locale::tr("Back to My View"),
        i18n_visible = crate::views::locale::tr("Visible"),
        i18n_box = crate::views::locale::tr("Box"),
        i18n_description = crate::views::locale::tr("Description"),
        i18n_order = crate::views::locale::tr("Order"),
        i18n_show_activity_timeline_panel_on_my_ =
            crate::views::locale::tr("Show Activity Timeline panel on My View"),
        i18n_save_my_view_layout = crate::views::locale::tr("Save My View Layout"),
        i18n_cancel = crate::views::locale::tr("Cancel"),
        i18n_reset_to_defaults = crate::views::locale::tr("Reset to Defaults"),
    );

    render_layout("Configure My View", ctx, msg, &content)
}

fn render_sortable_th_with_title(
    q: &ListBugsQuery,
    sort_key: &str,
    label: &str,
    title: Option<&str>,
) -> String {
    let current_sort = q.sort.as_deref().unwrap_or("last_updated");
    let current_dir = q.dir.as_deref().unwrap_or("desc");
    let is_active = current_sort == sort_key;

    let next_dir = if is_active {
        if current_dir.eq_ignore_ascii_case("asc") {
            "desc"
        } else {
            "asc"
        }
    } else {
        "desc"
    };

    let caret_icon = if is_active {
        if current_dir.eq_ignore_ascii_case("asc") {
            r#" <i class="fa fa-caret-up text-blue-600" aria-hidden="true"></i>"#
        } else {
            r#" <i class="fa fa-caret-down text-blue-600" aria-hidden="true"></i>"#
        }
    } else {
        ""
    };

    let mut target_q = q.clone();
    target_q.sort = Some(sort_key.to_string());
    target_q.dir = Some(next_dir.to_string());
    let url = build_view_all_bug_page_url(&target_q, 1);
    let title_attr = title
        .map(|t| format!(r#" title="{}""#, html_escape(t)))
        .unwrap_or_default();

    format!(
        r#"<th class="whitespace-nowrap"{}><a href="{}" class="inline-flex items-center gap-1 text-inherit no-underline hover:underline">{}{}</a></th>"#,
        title_attr,
        url,
        crate::views::locale::tr(label),
        caret_icon
    )
}

fn render_sortable_th(q: &ListBugsQuery, sort_key: &str, label: &str) -> String {
    render_sortable_th_with_title(q, sort_key, label, None)
}

fn count_active_filters(filter: &BugFilter, allowed_cf_ids: &HashSet<i64>) -> usize {
    let mut count = 0;
    if filter
        .search
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        count += 1;
    }
    if !filter.effective_statuses().is_empty() {
        count += 1;
    }
    if filter.hide_status.unwrap_or(0) > 0 || !filter.effective_hide_statuses().is_empty() {
        count += 1;
    }
    if !filter.effective_priorities().is_empty() {
        count += 1;
    }
    if !filter.effective_severities().is_empty() {
        count += 1;
    }
    if !filter.effective_category_ids().is_empty() {
        count += 1;
    }
    if !filter.effective_reporter_ids().is_empty() {
        count += 1;
    }
    if !filter.effective_handler_ids().is_empty() {
        count += 1;
    }
    if !filter.effective_tag_ids().is_empty() {
        count += 1;
    }
    if !filter.effective_monitored_by_ids().is_empty() {
        count += 1;
    }
    if filter.commented_by.unwrap_or(0) > 0 {
        count += 1;
    }
    if !filter.effective_resolutions().is_empty() {
        count += 1;
    }
    if !filter.effective_reproducibilities().is_empty() {
        count += 1;
    }
    if filter.view_state.filter(|&v| v == 10 || v == 50).is_some() {
        count += 1;
    }
    if filter.sticky.filter(|&v| v == 0 || v == 1).is_some() {
        count += 1;
    }
    if !filter.effective_versions().is_empty() {
        count += 1;
    }
    if !filter.effective_target_versions().is_empty() {
        count += 1;
    }
    if !filter.effective_fixed_in_versions().is_empty() {
        count += 1;
    }
    if filter
        .date_submitted_from
        .as_deref()
        .map(str::trim)
        .filter(|s| crate::models::parse_date_filter_bound(s, false).is_some())
        .is_some()
        || filter
            .date_submitted_to
            .as_deref()
            .map(str::trim)
            .filter(|s| crate::models::parse_date_filter_bound(s, true).is_some())
            .is_some()
    {
        count += 1;
    }
    if filter
        .last_updated_from
        .as_deref()
        .map(str::trim)
        .filter(|s| crate::models::parse_date_filter_bound(s, false).is_some())
        .is_some()
        || filter
            .last_updated_to
            .as_deref()
            .map(str::trim)
            .filter(|s| crate::models::parse_date_filter_bound(s, true).is_some())
            .is_some()
    {
        count += 1;
    }
    if filter.relationship_type.is_some() || filter.relationship_bug_id.is_some() {
        count += 1;
    }
    if !filter.effective_note_user_ids().is_empty() {
        count += 1;
    }
    for (fid, vals) in &filter.custom_fields {
        if allowed_cf_ids.contains(fid) && vals.iter().any(|s| !s.trim().is_empty()) {
            count += 1;
        }
    }
    count
}

fn build_clear_version_url(
    query: &ListBugsQuery,
    filter: &BugFilter,
    clear_target: bool,
) -> String {
    let mut clear_q = if query.filter_id.unwrap_or(0) > 0 {
        // Materialize from the resolved effective filter (ignoring stale URL params and dropping
        // filter_id so clearing a version override or saved-filter version never snaps back).
        let mut materialized = filter.to_list_query();
        materialized.sort = query.sort.clone();
        materialized.dir = query.dir.clone();
        materialized.per_page = query.per_page;
        materialized
    } else {
        query.clone()
    };

    if clear_target {
        clear_q.target_version = None;
        clear_q.target_versions.clear();
    } else {
        clear_q.fixed_in_version = None;
        clear_q.fixed_in_versions.clear();
    }
    build_view_all_bug_page_url(&clear_q, 1)
}

fn render_version_scope_bar(filter: &BugFilter, query: &ListBugsQuery) -> String {
    let mut chips = String::new();
    let tvs = filter.effective_target_versions();
    if !tvs.is_empty() {
        let clear_url = build_clear_version_url(query, filter, true);
        let label = tvs.join(", ");
        chips.push_str(&format!(
            r#" <a class="btn btn-white btn-round btn-sm" href="{}" title="Clear Target Version filter">Target Version: {} <i class="fa fa-times" aria-hidden="true"></i></a>"#,
            html_escape(&clear_url),
            html_escape(&label)
        ));
    }
    let fvs = filter.effective_fixed_in_versions();
    if !fvs.is_empty() {
        let clear_url = build_clear_version_url(query, filter, false);
        let label = fvs.join(", ");
        chips.push_str(&format!(
            r#" <a class="btn btn-white btn-round btn-sm" href="{}" title="Clear Fixed in Version filter">Fixed in Version: {} <i class="fa fa-times" aria-hidden="true"></i></a>"#,
            html_escape(&clear_url),
            html_escape(&label)
        ));
    }
    if chips.is_empty() {
        String::new()
    } else {
        format!(
            r#"<div class="widget-toolbox flex flex-wrap items-center gap-2 text-xs"><span class="font-semibold text-gray-700">{i18n_version_scope}</span>{}</div>"#,
            chips,
            i18n_version_scope = crate::views::locale::tr("Version Scope:"),
        )
    }
}

fn render_buglist_header_cell(
    col: &str,
    query: &ListBugsQuery,
    cf_labels: &HashMap<String, String>,
) -> String {
    match col {
        "selection" => {
            r#"<th class="w-7 text-center"><input type="checkbox" id="select_all_bugs" title="Select All"></th>"#.to_string()
        }
        "edit" => r#"<th class="w-7 text-center" title="Edit">&nbsp;</th>"#.to_string(),
        "priority" => render_sortable_th_with_title(query, "priority", "P", Some("Priority")),
        "id" => render_sortable_th(query, "id", "ID"),
        "bugnotes_count" => {
            r#"<th class="w-8 text-center" title="Notes"><i class="fa fa-comment-o" aria-hidden="true"></i></th>"#.to_string()
        }
        "attachment_count" => {
            r#"<th class="w-8 text-center" title="Attachments"><i class="fa fa-paperclip" aria-hidden="true"></i></th>"#.to_string()
        }
        "severity" => render_sortable_th(query, "severity", "Severity"),
        "status" => render_sortable_th(query, "status", "Status"),
        "last_updated" => render_sortable_th(query, "last_updated", "Updated"),
        "summary" => render_sortable_th(query, "summary", "Issue Summary"),
        "resolution" | "reproducibility" | "view_state" | "date_submitted" | "due_date" => {
            let label = standard_column_label(col).unwrap_or(col);
            render_sortable_th(query, col, label)
        }
        other => {
            let label = if parse_custom_field_column_id(other).is_some() {
                cf_labels
                    .get(other)
                    .map(String::as_str)
                    .unwrap_or(other)
            } else {
                standard_column_label(other).map(crate::views::locale::tr).unwrap_or(other)
            };
            format!(r#"<th class="whitespace-nowrap">{}</th>"#, html_escape(label))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_buglist_data_cell(
    col: &str,
    b: &Bug,
    show_handler_in_status: bool,
    projects_map: &HashMap<i64, String>,
    categories_map: &HashMap<i64, String>,
    users_map: &HashMap<i64, String>,
    jira_links: &HashMap<i64, JiraLink>,
    meta: &ViewIssuesMeta,
) -> String {
    let resolved_cls = if b.status >= 80 {
        " issue-link-resolved"
    } else {
        ""
    };
    let handler_name = if b.handler_id > 0 {
        users_map
            .get(&b.handler_id)
            .cloned()
            .unwrap_or_else(|| format!("user#{}", b.handler_id))
    } else {
        String::new()
    };

    match col {
        "selection" => format!(
            r#"<td class="text-center"><input type="checkbox" name="bug_arr" value="{}"></td>"#,
            b.id
        ),
        "edit" => {
            if meta.editable_bug_ids.contains(&b.id) {
                format!(
                    r#"<td class="text-center"><a href="/update_bug_page/{}" class="text-gray-600 hover:text-blue-600" title="Edit"><i class="fa fa-pencil" aria-hidden="true"></i></a></td>"#,
                    b.id
                )
            } else {
                r#"<td class="text-center">&nbsp;</td>"#.to_string()
            }
        }
        "priority" => format!(
            r#"<td class="text-center">{}</td>"#,
            render_priority_icon(b.priority)
        ),
        "id" => {
            let sticky_pin = if b.sticky == 1 {
                r#" <i class="fa fa-thumb-tack text-amber-600" title="Sticky" aria-hidden="true"></i>"#
            } else {
                ""
            };
            format!(
                r#"<td class="whitespace-nowrap"><a href="/view_bug_page/{}" class="font-bold{}">{:07}</a>{}</td>"#,
                b.id, resolved_cls, b.id, sticky_pin
            )
        }
        "bugnotes_count" => {
            let note_cnt = meta.note_counts.get(&b.id).copied().unwrap_or(0);
            if note_cnt > 0 {
                format!(
                    r#"<td class="text-center"><a href="/view_bug_page/{}#bugnotes" class="font-semibold text-blue-700 hover:underline" title="{} note(s)">{}</a></td>"#,
                    b.id, note_cnt, note_cnt
                )
            } else {
                r#"<td class="text-center">&nbsp;</td>"#.to_string()
            }
        }
        "attachment_count" => {
            let file_cnt = meta.file_counts.get(&b.id).copied().unwrap_or(0);
            if file_cnt > 0 {
                format!(
                    r#"<td class="text-center"><a href="/view_bug_page/{}#attachments" class="inline-flex items-center gap-0.5 text-blue-700 hover:underline" title="{} attachment(s)"><i class="fa fa-paperclip text-gray-500" aria-hidden="true"></i>{}</a></td>"#,
                    b.id, file_cnt, file_cnt
                )
            } else {
                r#"<td class="text-center">&nbsp;</td>"#.to_string()
            }
        }
        "project_id" => {
            let proj_name = projects_map
                .get(&b.project_id)
                .cloned()
                .unwrap_or_else(|| format!("#{}", b.project_id));
            format!(
                r#"<td class="whitespace-nowrap">{}</td>"#,
                html_escape(&proj_name)
            )
        }
        "reporter_id" => {
            let rep_name = users_map
                .get(&b.reporter_id)
                .cloned()
                .unwrap_or_else(|| format!("user#{}", b.reporter_id));
            format!(
                r#"<td class="whitespace-nowrap">{}</td>"#,
                html_escape(&rep_name)
            )
        }
        "handler_id" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            html_escape(&handler_name)
        ),
        "category_id" => {
            let cat_name = categories_map
                .get(&b.category_id)
                .cloned()
                .unwrap_or_else(|| "General".to_string());
            format!(
                r#"<td class="whitespace-nowrap">{}</td>"#,
                html_escape(&cat_name)
            )
        }
        "severity" => {
            let sev_str = html_escape(severity_label(b.severity));
            let cell = if b.severity >= 60 {
                format!(r#"<span class="font-bold text-red-700">{}</span>"#, sev_str)
            } else {
                sev_str
            };
            format!(r#"<td class="whitespace-nowrap">{}</td>"#, cell)
        }
        "status" => {
            let status_square = render_status_square(b.status);
            let handler_suffix = if show_handler_in_status && !handler_name.is_empty() {
                format!(" ({})", html_escape(&handler_name))
            } else {
                String::new()
            };
            format!(
                r#"<td class="whitespace-nowrap"><span class="inline-flex items-center gap-1.5">{}<span>{}{}</span></span></td>"#,
                status_square,
                html_escape(status_label(b.status)),
                handler_suffix
            )
        }
        "resolution" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            html_escape(resolution_label(b.resolution))
        ),
        "reproducibility" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            html_escape(reproducibility_label(b.reproducibility))
        ),
        "view_state" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            if b.view_state == 50 {
                "private"
            } else {
                "public"
            }
        ),
        "version" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            html_escape(&b.version)
        ),
        "target_version" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            html_escape(&b.target_version)
        ),
        "fixed_in_version" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            html_escape(&b.fixed_in_version)
        ),
        "build" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            html_escape(&b.build)
        ),
        "platform" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            html_escape(&b.platform)
        ),
        "os" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            html_escape(&b.os)
        ),
        "os_build" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            html_escape(&b.os_build)
        ),
        "date_submitted" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            format_timestamp(b.date_submitted)
        ),
        "last_updated" => format!(
            r#"<td class="whitespace-nowrap">{}</td>"#,
            format_timestamp(b.last_updated)
        ),
        "due_date" => {
            let d = format_date(b.due_date);
            format!(
                r#"<td class="whitespace-nowrap">{}</td>"#,
                if d.is_empty() {
                    "-".to_string()
                } else {
                    html_escape(&d)
                }
            )
        }
        "sticky" => format!(
            r#"<td class="text-center whitespace-nowrap">{}</td>"#,
            if b.sticky == 1 { "yes" } else { "no" }
        ),
        "tags" => {
            let tags_html = meta
                .bug_tags_map
                .get(&b.id)
                .map(|tags| {
                    tags.iter()
                        .map(|t| {
                            format!(
                                r#"<span class="badge badge-info mr-1">{}</span>"#,
                                html_escape(t)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("")
                })
                .unwrap_or_default();
            format!(r#"<td>{}</td>"#, tags_html)
        }
        "summary" => {
            let priv_badge = if b.view_state == 50 {
                if crate::views::locale::language() == "vi" {
                    r#" <span class="badge badge-warning">riêng tư</span>"#
                } else {
                    r#" <span class="badge badge-warning">private</span>"#
                }
            } else {
                ""
            };
            let sticky_badge = if b.sticky == 1 {
                r#" <span class="badge badge-sticky">[Sticky]</span>"#
            } else {
                ""
            };
            let jira_badge = if let Some(jl) = jira_links.get(&b.id) {
                format!(
                    r#" <a href="{}" target="_blank" class="badge badge-jira">Jira: {}</a>"#,
                    html_escape(&jl.jira_url),
                    html_escape(&jl.jira_key)
                )
            } else {
                String::new()
            };
            format!(
                r#"<td class="min-w-[200px]"><a href="/view_bug_page/{}" class="font-medium hover:underline{}">{}</a>{}{}{}</td>"#,
                b.id,
                resolved_cls,
                html_escape(&b.summary),
                priv_badge,
                sticky_badge,
                jira_badge
            )
        }
        "description" => {
            let txt = meta
                .bug_texts_map
                .get(&b.id)
                .map(|t| t.0.as_str())
                .unwrap_or("");
            format!(r#"<td class="text-xs">{}</td>"#, html_escape(txt))
        }
        "steps_to_reproduce" => {
            let txt = meta
                .bug_texts_map
                .get(&b.id)
                .map(|t| t.1.as_str())
                .unwrap_or("");
            format!(r#"<td class="text-xs">{}</td>"#, html_escape(txt))
        }
        "additional_information" => {
            let txt = meta
                .bug_texts_map
                .get(&b.id)
                .map(|t| t.2.as_str())
                .unwrap_or("");
            format!(r#"<td class="text-xs">{}</td>"#, html_escape(txt))
        }
        other => {
            if let Some(cf_id) = parse_custom_field_column_id(other) {
                let val = meta
                    .custom_field_values
                    .get(&(b.id, cf_id))
                    .map(String::as_str)
                    .unwrap_or("");
                format!(r#"<td class="whitespace-nowrap">{}</td>"#, html_escape(val))
            } else {
                "<td></td>".to_string()
            }
        }
    }
}

fn render_filter_hidden_inputs(
    filter: &BugFilter,
    cur_sort: &str,
    cur_dir: &str,
    cur_per_page_str: &str,
    include_search: bool,
    allowed_cf_ids: &HashSet<i64>,
) -> String {
    let mut out = String::new();
    if include_search {
        if let Some(ref s) = filter.search {
            if !s.trim().is_empty() {
                out.push_str(&format!(
                    r#"<input type="hidden" name="search" value="{}">"#,
                    html_escape(s)
                ));
            }
        }
    }
    if filter.match_type == FILTER_MATCH_ANY {
        out.push_str(r#"<input type="hidden" name="match_type" value="1">"#);
    }
    if !cur_sort.is_empty() {
        out.push_str(&format!(
            r#"<input type="hidden" name="sort" value="{}">"#,
            html_escape(cur_sort)
        ));
    }
    if !cur_dir.is_empty() {
        out.push_str(&format!(
            r#"<input type="hidden" name="dir" value="{}">"#,
            html_escape(cur_dir)
        ));
    }
    out.push_str(&format!(
        r#"<input type="hidden" name="per_page" value="{}">"#,
        cur_per_page_str
    ));
    for v in filter.effective_statuses() {
        out.push_str(&format!(
            r#"<input type="hidden" name="status" value="{}">"#,
            v
        ));
    }
    if let Some(v) = filter.hide_status.filter(|&x| x > 0) {
        out.push_str(&format!(
            r#"<input type="hidden" name="hide_status" value="{}">"#,
            v
        ));
    }
    for v in filter.effective_hide_statuses() {
        out.push_str(&format!(
            r#"<input type="hidden" name="hide_statuses" value="{}">"#,
            v
        ));
    }
    for v in filter.effective_priorities() {
        out.push_str(&format!(
            r#"<input type="hidden" name="priority" value="{}">"#,
            v
        ));
    }
    for v in filter.effective_severities() {
        out.push_str(&format!(
            r#"<input type="hidden" name="severity" value="{}">"#,
            v
        ));
    }
    for v in filter.effective_category_ids() {
        out.push_str(&format!(
            r#"<input type="hidden" name="category_id" value="{}">"#,
            v
        ));
    }
    for v in filter.effective_reporter_ids() {
        out.push_str(&format!(
            r#"<input type="hidden" name="reporter_id" value="{}">"#,
            v
        ));
    }
    for v in filter.effective_handler_ids() {
        out.push_str(&format!(
            r#"<input type="hidden" name="handler_id" value="{}">"#,
            v
        ));
    }
    for v in filter.effective_tag_ids() {
        out.push_str(&format!(
            r#"<input type="hidden" name="tag_id" value="{}">"#,
            v
        ));
    }
    for v in filter.effective_monitored_by_ids() {
        out.push_str(&format!(
            r#"<input type="hidden" name="monitored_by" value="{}">"#,
            v
        ));
    }
    if let Some(v) = filter.commented_by.filter(|&x| x > 0) {
        out.push_str(&format!(
            r#"<input type="hidden" name="commented_by" value="{}">"#,
            v
        ));
    }
    for v in filter.effective_resolutions() {
        out.push_str(&format!(
            r#"<input type="hidden" name="resolution" value="{}">"#,
            v
        ));
    }
    for v in filter.effective_reproducibilities() {
        out.push_str(&format!(
            r#"<input type="hidden" name="reproducibility" value="{}">"#,
            v
        ));
    }
    if let Some(vs) = filter.view_state.filter(|&v| v == 10 || v == 50) {
        out.push_str(&format!(
            r#"<input type="hidden" name="view_state" value="{}">"#,
            vs
        ));
    }
    if let Some(st) = filter.sticky.filter(|&v| v == 0 || v == 1) {
        out.push_str(&format!(
            r#"<input type="hidden" name="sticky" value="{}">"#,
            st
        ));
    }
    for v in filter.effective_versions() {
        out.push_str(&format!(
            r#"<input type="hidden" name="version" value="{}">"#,
            html_escape(&v)
        ));
    }
    for v in filter.effective_target_versions() {
        out.push_str(&format!(
            r#"<input type="hidden" name="target_version" value="{}">"#,
            html_escape(&v)
        ));
    }
    for v in filter.effective_fixed_in_versions() {
        out.push_str(&format!(
            r#"<input type="hidden" name="fixed_in_version" value="{}">"#,
            html_escape(&v)
        ));
    }
    if let Some(ref d) = filter.date_submitted_from {
        if !d.trim().is_empty() {
            out.push_str(&format!(
                r#"<input type="hidden" name="date_submitted_from" value="{}">"#,
                html_escape(d)
            ));
        }
    }
    if let Some(ref d) = filter.date_submitted_to {
        if !d.trim().is_empty() {
            out.push_str(&format!(
                r#"<input type="hidden" name="date_submitted_to" value="{}">"#,
                html_escape(d)
            ));
        }
    }
    if let Some(ref d) = filter.last_updated_from {
        if !d.trim().is_empty() {
            out.push_str(&format!(
                r#"<input type="hidden" name="last_updated_from" value="{}">"#,
                html_escape(d)
            ));
        }
    }
    if let Some(ref d) = filter.last_updated_to {
        if !d.trim().is_empty() {
            out.push_str(&format!(
                r#"<input type="hidden" name="last_updated_to" value="{}">"#,
                html_escape(d)
            ));
        }
    }
    if let Some(rt) = filter.relationship_type {
        out.push_str(&format!(
            r#"<input type="hidden" name="relationship_type" value="{}">"#,
            rt
        ));
    }
    if let Some(rbid) = filter.relationship_bug_id.filter(|&id| id > 0) {
        out.push_str(&format!(
            r#"<input type="hidden" name="relationship_bug_id" value="{}">"#,
            rbid
        ));
    }
    for v in filter.effective_note_user_ids() {
        out.push_str(&format!(
            r#"<input type="hidden" name="note_user_id" value="{}">"#,
            v
        ));
    }
    for (fid, vals) in &filter.custom_fields {
        if !allowed_cf_ids.contains(fid) {
            continue;
        }
        for v in vals {
            if !v.trim().is_empty() {
                out.push_str(&format!(
                    r#"<input type="hidden" name="custom_field_{}" value="{}">"#,
                    fid,
                    html_escape(v)
                ));
            }
        }
    }
    out
}

fn render_custom_field_filter_cell(
    cf: &CustomField,
    resolved_opts: &[String],
    selected_vals: &[String],
) -> String {
    let input_html = match CustomFieldType::from_i32(cf.field_type) {
        Some(CustomFieldType::Enum)
        | Some(CustomFieldType::List)
        | Some(CustomFieldType::Multilist)
        | Some(CustomFieldType::Radio) => {
            let mut opts_html = String::from(r#"<option value="">[any]</option>"#);
            for opt in resolved_opts {
                let sel = if selected_vals.iter().any(|v| v.eq_ignore_ascii_case(opt)) {
                    "selected"
                } else {
                    ""
                };
                opts_html.push_str(&format!(
                    r#"<option value="{}" {}>{}</option>"#,
                    html_escape(opt),
                    sel,
                    html_escape(opt)
                ));
            }
            format!(
                r#"<select name="custom_field_{}" multiple size="3" class="text-xs">{}</select>"#,
                cf.id, opts_html
            )
        }
        Some(CustomFieldType::Checkbox) => {
            let mut opts_html = String::from(r#"<option value="">[any]</option>"#);
            if resolved_opts.is_empty() {
                let sel_yes = if selected_vals
                    .iter()
                    .any(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                {
                    "selected"
                } else {
                    ""
                };
                let sel_no = if selected_vals
                    .iter()
                    .any(|v| v == "0" || v.eq_ignore_ascii_case("false"))
                {
                    "selected"
                } else {
                    ""
                };
                opts_html.push_str(&format!(
                    r#"<option value="1" {}>{i18n_yes}</option><option value="0" {}>{i18n_no}</option>"#,
                    sel_yes, sel_no
                ,
        i18n_yes = crate::views::locale::tr("yes"),
        i18n_no = crate::views::locale::tr("no"),
));
            } else {
                for opt in resolved_opts {
                    let sel = if selected_vals.iter().any(|v| v.eq_ignore_ascii_case(opt)) {
                        "selected"
                    } else {
                        ""
                    };
                    opts_html.push_str(&format!(
                        r#"<option value="{}" {}>{}</option>"#,
                        html_escape(opt),
                        sel,
                        html_escape(opt)
                    ));
                }
            }
            format!(
                r#"<select name="custom_field_{}" multiple size="3" class="text-xs">{}</select>"#,
                cf.id, opts_html
            )
        }
        Some(CustomFieldType::Date) => {
            let val = selected_vals.first().map(String::as_str).unwrap_or("");
            format!(
                r#"<input type="date" name="custom_field_{}" value="{}" class="text-xs">"#,
                cf.id,
                html_escape(val)
            )
        }
        _ => {
            let val = selected_vals.first().map(String::as_str).unwrap_or("");
            format!(
                r#"<input type="text" name="custom_field_{}" value="{}" placeholder="Filter {}..." class="text-xs">"#,
                cf.id,
                html_escape(val),
                html_escape(&cf.name)
            )
        }
    };

    format!(
        r#"<div class="filter-cell"><span class="filter-label">{}</span>{}</div>"#,
        html_escape(&cf.name),
        input_html
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_view_all_bug_page(
    ctx: &AuthContext,
    bugs: &[Bug],
    total: usize,
    page: i64,
    per_page: i64,
    filter: &BugFilter,
    projects_map: &HashMap<i64, String>,
    categories_map: &HashMap<i64, String>,
    users_map: &HashMap<i64, String>,
    jira_links: &HashMap<i64, JiraLink>,
    all_users: &[User],
    all_categories: &[(i64, String)],
    all_tags: &[Tag],
    saved_filters: &[SavedFilter],
    flash_msg: Option<&str>,
    flash_err: Option<&str>,
    query: &ListBugsQuery,
    meta: &ViewIssuesMeta,
) -> Html<String> {
    let offset = (page - 1) * per_page;
    let active_columns = if meta.columns.is_empty() {
        default_columns_for_context(ColumnContext::View, ctx.active_project_id)
    } else {
        meta.columns.clone()
    };
    let show_handler_in_status = !active_columns.iter().any(|c| c == "handler_id");
    let col_count = active_columns.len().max(1);

    let mut rows_html = String::new();
    if bugs.is_empty() {
        rows_html.push_str(&format!(
            r#"<tr><td colspan="{}" class="text-center py-4 text-gray-500">{i18n_no_issues_found}</td></tr>"#,
            col_count
        ,
        i18n_no_issues_found = crate::views::locale::tr("No issues found."),
));
    } else {
        for (idx, b) in bugs.iter().enumerate() {
            let row_class = if idx % 2 == 0 {
                "zebra-odd"
            } else {
                "zebra-even"
            };
            let mut cells_html = String::new();
            for col in &active_columns {
                cells_html.push_str(&render_buglist_data_cell(
                    col,
                    b,
                    show_handler_in_status,
                    projects_map,
                    categories_map,
                    users_map,
                    jira_links,
                    meta,
                ));
            }
            rows_html.push_str(&format!(r#"<tr class="{}">{}</tr>"#, row_class, cells_html));
        }
    }

    let err_banner = flash_err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let prev_link = if page > 1 {
        format!(
            r#"<a class="btn btn-white btn-round btn-sm" href="{}">« Prev</a>"#,
            build_view_all_bug_page_url(query, page - 1)
        )
    } else {
        String::new()
    };
    let next_link = if (offset as usize) + bugs.len() < total {
        format!(
            r#"<a class="btn btn-white btn-round btn-sm" href="{}">{i18n_next}</a>"#,
            build_view_all_bug_page_url(query, page + 1),
            i18n_next = crate::views::locale::tr("Next »"),
        )
    } else {
        String::new()
    };

    let sel_reporters = filter.effective_reporter_ids();
    let sel_handlers = filter.effective_handler_ids();
    let sel_monitors = filter.effective_monitored_by_ids();
    let sel_note_users = filter.effective_note_user_ids();
    let sel_categories = filter.effective_category_ids();
    let sel_statuses = filter.effective_statuses();
    let sel_priorities = filter.effective_priorities();
    let sel_severities = filter.effective_severities();
    let sel_tags = filter.effective_tag_ids();
    let sel_resolutions = filter.effective_resolutions();
    let sel_reproducibilities = filter.effective_reproducibilities();
    let sel_versions = filter.effective_versions();
    let sel_target_versions = filter.effective_target_versions();
    let sel_fixed_versions = filter.effective_fixed_in_versions();

    let mut reporter_opts = String::from(r#"<option value="0">[any]</option>"#);
    let mut handler_opts = format!(
        r#"<option value="0">[any]</option><option value="-1" {}>[none]</option>"#,
        if sel_handlers.contains(&-1) {
            "selected"
        } else {
            ""
        }
    );
    let mut monitored_opts = String::from(r#"<option value="0">[any]</option>"#);
    let mut note_user_opts = String::from(r#"<option value="0">[any]</option>"#);
    for u in all_users {
        let rep_sel = if sel_reporters.contains(&u.id) {
            "selected"
        } else {
            ""
        };
        reporter_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            u.id,
            rep_sel,
            html_escape(&u.username)
        ));
        let h_sel = if sel_handlers.contains(&u.id) {
            "selected"
        } else {
            ""
        };
        handler_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            u.id,
            h_sel,
            html_escape(&u.username)
        ));
        let m_sel = if sel_monitors.contains(&u.id) {
            "selected"
        } else {
            ""
        };
        monitored_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            u.id,
            m_sel,
            html_escape(&u.username)
        ));
        let n_sel = if sel_note_users.contains(&u.id) {
            "selected"
        } else {
            ""
        };
        note_user_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            u.id,
            n_sel,
            html_escape(&u.username)
        ));
    }

    let mut cat_opts = String::from(r#"<option value="0">[any]</option>"#);
    for (cid, cname) in all_categories {
        let sel = if sel_categories.contains(cid) {
            "selected"
        } else {
            ""
        };
        cat_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            cid,
            sel,
            html_escape(cname)
        ));
    }

    let mut status_opts = String::from(r#"<option value="0">[any]</option>"#);
    let mut hide_status_opts = String::from(r#"<option value="0">[none]</option>"#);
    for (code, name) in [
        (10, "new"),
        (20, "feedback"),
        (30, "acknowledged"),
        (40, "confirmed"),
        (50, "assigned"),
        (80, "resolved"),
        (90, "closed"),
    ] {
        let s_sel = if sel_statuses.contains(&code) {
            "selected"
        } else {
            ""
        };
        status_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            code, s_sel, name
        ));
        let hs_sel = if filter.hide_status == Some(code) {
            "selected"
        } else {
            ""
        };
        hide_status_opts.push_str(&format!(
            r#"<option value="{}" {}>{} (and above)</option>"#,
            code, hs_sel, name
        ));
    }

    let mut priority_opts = String::from(r#"<option value="0">[any]</option>"#);
    for (code, name) in [
        (10, "none"),
        (20, "low"),
        (30, "normal"),
        (40, "high"),
        (50, "urgent"),
        (60, "immediate"),
    ] {
        let sel = if sel_priorities.contains(&code) {
            "selected"
        } else {
            ""
        };
        priority_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            code,
            sel,
            crate::views::locale::tr(name)
        ));
    }

    let mut severity_opts = String::from(r#"<option value="0">[any]</option>"#);
    for (code, name) in [
        (10, "feature"),
        (20, "trivial"),
        (30, "text"),
        (40, "tweak"),
        (50, "minor"),
        (60, "major"),
        (70, "crash"),
        (80, "block"),
    ] {
        let sel = if sel_severities.contains(&code) {
            "selected"
        } else {
            ""
        };
        severity_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            code,
            sel,
            crate::views::locale::tr(name)
        ));
    }

    let mut resolution_opts = String::from(r#"<option value="0">[any]</option>"#);
    for code in [10, 20, 30, 40, 50, 60, 70, 80, 90] {
        let sel = if sel_resolutions.contains(&code) {
            "selected"
        } else {
            ""
        };
        resolution_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            code,
            sel,
            html_escape(resolution_label(code))
        ));
    }

    let mut repro_opts = String::from(r#"<option value="0">[any]</option>"#);
    for code in [10, 30, 50, 70, 90, 100] {
        let sel = if sel_reproducibilities.contains(&code) {
            "selected"
        } else {
            ""
        };
        repro_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            code,
            sel,
            html_escape(reproducibility_label(code))
        ));
    }

    let mut tag_opts = String::from(r#"<option value="0">[any]</option>"#);
    for t in all_tags {
        let sel = if sel_tags.contains(&t.id) {
            "selected"
        } else {
            ""
        };
        tag_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            t.id,
            sel,
            html_escape(&t.name)
        ));
    }

    let build_version_opts = |selected_list: &[String]| -> String {
        let mut opts = format!(
            r#"<option value="">[any]</option><option value="[none]" {}>[none]</option>"#,
            if selected_list.iter().any(|v| v == "[none]") {
                "selected"
            } else {
                ""
            }
        );
        for v in &meta.versions {
            let sel = if selected_list.contains(v) {
                "selected"
            } else {
                ""
            };
            opts.push_str(&format!(
                r#"<option value="{}" {}>{}</option>"#,
                html_escape(v),
                sel,
                html_escape(v)
            ));
        }
        for v in selected_list {
            if v != "[none]" && !meta.versions.contains(v) {
                opts.push_str(&format!(
                    r#"<option value="{}" selected>{}</option>"#,
                    html_escape(v),
                    html_escape(v)
                ));
            }
        }
        opts
    };
    let version_opts = build_version_opts(&sel_versions);
    let target_version_opts = build_version_opts(&sel_target_versions);
    let fixed_version_opts = build_version_opts(&sel_fixed_versions);

    let view_state_opts = format!(
        r#"<option value="0" {}>[any]</option><option value="10" {}>{i18n_public}</option><option value="50" {}>{i18n_private}</option>"#,
        if filter.view_state.is_none() {
            "selected"
        } else {
            ""
        },
        if filter.view_state == Some(10) {
            "selected"
        } else {
            ""
        },
        if filter.view_state == Some(50) {
            "selected"
        } else {
            ""
        },
        i18n_public = crate::views::locale::tr("public"),
        i18n_private = crate::views::locale::tr("private"),
    );
    let sticky_opts = format!(
        r#"<option value="-1" {}>[any]</option><option value="1" {}>{i18n_yes}</option><option value="0" {}>{i18n_no}</option>"#,
        if filter.sticky.is_none() {
            "selected"
        } else {
            ""
        },
        if filter.sticky == Some(1) {
            "selected"
        } else {
            ""
        },
        if filter.sticky == Some(0) {
            "selected"
        } else {
            ""
        },
        i18n_yes = crate::views::locale::tr("yes"),
        i18n_no = crate::views::locale::tr("no"),
    );

    let mut rel_type_opts = format!(
        r#"<option value="" {}>[none]</option><option value="-1" {}>[any relationship]</option>"#,
        if filter.relationship_type.is_none() {
            "selected"
        } else {
            ""
        },
        if filter.relationship_type == Some(-1) {
            "selected"
        } else {
            ""
        }
    );
    for code in [0, 1, 2, 3, 4, 5, 6] {
        let sel = if filter.relationship_type == Some(code) {
            "selected"
        } else {
            ""
        };
        rel_type_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            code,
            sel,
            html_escape(relationship_label(code))
        ));
    }

    let mut custom_field_cells = String::new();
    for (cf, opts) in &meta.filter_custom_fields {
        let selected_vals = filter
            .custom_fields
            .get(&cf.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        custom_field_cells.push_str(&render_custom_field_filter_cell(cf, opts, selected_vals));
    }

    let mut saved_filters_html = String::new();
    let mut saved_filter_select_opts =
        String::from(r#"<option value="0">-- Load Saved Filter --</option>"#);
    for sf in saved_filters {
        let sf_sel = if query.filter_id == Some(sf.id) {
            "selected"
        } else {
            ""
        };
        saved_filter_select_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            sf.id,
            sf_sel,
            html_escape(&sf.name)
        ));
        let can_del = meta
            .deletable_filter_ids
            .as_ref()
            .map(|ids| ids.contains(&sf.id))
            .unwrap_or_else(|| {
                sf.user_id == ctx.user.id || (sf.is_public != 0 && ctx.user.access_level >= 70)
            });
        let delete_btn = if can_del {
            format!(
                r#"<form method="POST" action="/filter_delete/{}" class="inline-form ml-0.5"><button type="submit" class="btn btn-danger btn-white btn-round btn-sm" data-confirm="Delete filter?" title="Delete filter">{i18n_delete}</button></form>"#,
                sf.id,
                i18n_delete = crate::views::locale::tr("Delete"),
            )
        } else {
            String::new()
        };
        saved_filters_html.push_str(&format!(
            r#"<span class="saved-filter-item inline-flex items-center gap-1 mr-2 mb-1"><a class="btn btn-white btn-round btn-sm" href="/view_all_bug_page?filter_id={}">{}</a>{}</span>"#,
            sf.id,
            html_escape(&sf.name),
            delete_btn
        ));
    }
    let can_save_filter = meta.can_save_filter.unwrap_or(ctx.user.access_level >= 25);
    let can_save_public = meta.can_save_public.unwrap_or(ctx.user.access_level >= 70);
    let manage_filters_btn = if can_save_filter {
        if crate::views::locale::language() == "vi" {
            r#"<a href="/manage_filter_page" class="btn btn-white btn-round btn-sm"><i class="fa fa-sliders" aria-hidden="true"></i> Quản lý bộ lọc</a>"#
        } else {
            r#"<a href="/manage_filter_page" class="btn btn-white btn-round btn-sm"><i class="fa fa-sliders" aria-hidden="true"></i> Manage Filters</a>"#
        }
    } else {
        ""
    };
    let saved_filters_section = if saved_filters.is_empty() && !can_save_filter {
        String::new()
    } else {
        format!(
            r#"<div class="flex flex-wrap items-center gap-2 mb-2">
                <label class="text-xs font-semibold text-gray-700" for="saved_filter_select">{i18n_saved_filters}</label>
                <select id="saved_filter_select" class="!w-auto text-xs">{}</select>
                {}
                <div class="flex flex-wrap items-center">{}</div>
            </div>"#,
            saved_filter_select_opts,
            manage_filters_btn,
            saved_filters_html,
            i18n_saved_filters = crate::views::locale::tr("Saved Filters:"),
        )
    };

    let active_per_page = clamp_per_page(query.per_page.or(filter.per_page));
    let mut per_page_html = String::from(if crate::views::locale::language() == "vi" {
        r#"<span class="text-xs font-medium text-gray-700 mr-1.5">Mỗi trang:</span>"#
    } else {
        r#"<span class="text-xs font-medium text-gray-700 mr-1.5">Per page:</span>"#
    });
    for &cnt in &[10, 25, 50, 100] {
        if cnt == active_per_page {
            per_page_html.push_str(&format!(
                r#"<span class="btn btn-primary btn-sm font-bold pointer-events-none">{}</span> "#,
                cnt
            ));
        } else {
            let mut pp_q = query.clone();
            pp_q.per_page = Some(cnt);
            let url = build_view_all_bug_page_url(&pp_q, 1);
            per_page_html.push_str(&format!(
                r#"<a class="btn btn-white btn-round btn-sm" href="{}">{}</a> "#,
                url, cnt
            ));
        }
    }

    let cur_sort = query.sort.as_deref().unwrap_or("");
    let cur_dir = query.dir.as_deref().unwrap_or("");
    let cur_per_page_str = active_per_page.to_string();

    let mut bulk_proj_opts = String::new();
    for (p, _) in &ctx.visible_projects {
        if p.enabled == 1 {
            bulk_proj_opts.push_str(&format!(
                r#"<option value="{}">{}</option>"#,
                p.id,
                html_escape(&p.name)
            ));
        }
    }

    let mut bulk_handler_opts = format!(
        r#"<option value="0">({})</option>"#,
        crate::views::locale::tr("Unassigned")
    );
    for u in all_users {
        bulk_handler_opts.push_str(&format!(
            r#"<option value="{}">{}</option>"#,
            u.id,
            html_escape(&u.username)
        ));
    }

    let mut bulk_cat_opts = String::new();
    for (cid, cname) in all_categories {
        bulk_cat_opts.push_str(&format!(
            r#"<option value="{}">{}</option>"#,
            cid,
            html_escape(cname)
        ));
    }

    let current_page_url = build_view_all_bug_page_url(query, page);
    let return_query = current_page_url
        .split_once('?')
        .map(|(_, qs)| qs)
        .unwrap_or("");

    let mut thead_cells = String::new();
    for col in &active_columns {
        thead_cells.push_str(&render_buglist_header_cell(
            col,
            query,
            &meta.custom_field_labels,
        ));
    }

    let allowed_cf_ids: HashSet<i64> = meta
        .filter_custom_fields
        .iter()
        .map(|(cf, _)| cf.id)
        .collect();
    let search_val = filter.search.as_deref().unwrap_or("");
    let active_filter_count = count_active_filters(filter, &allowed_cf_ids);
    let active_filter_badge = if active_filter_count > 0 {
        format!(
            r#"<span class="badge badge-filter-active">Active ({})</span>"#,
            active_filter_count
        )
    } else {
        String::new()
    };

    let version_scope_hidden_inputs = if let Some(pid) = query.project_id.filter(|&x| x > 0) {
        format!(r#"<input type="hidden" name="project_id" value="{}">"#, pid)
    } else {
        String::new()
    };
    let mut quick_hidden_inputs = render_filter_hidden_inputs(
        filter,
        cur_sort,
        cur_dir,
        &cur_per_page_str,
        false,
        &allowed_cf_ids,
    );
    quick_hidden_inputs.push_str(&version_scope_hidden_inputs);
    let mut save_hidden_inputs = render_filter_hidden_inputs(
        filter,
        cur_sort,
        cur_dir,
        &cur_per_page_str,
        true,
        &allowed_cf_ids,
    );
    let save_project_hidden_inputs = if let Some(pid) = filter
        .project_id
        .filter(|&x| x > 0)
        .or_else(|| query.project_id.filter(|&x| x > 0))
    {
        format!(r#"<input type="hidden" name="project_id" value="{}">"#, pid)
    } else {
        String::new()
    };
    save_hidden_inputs.push_str(&save_project_hidden_inputs);

    let mut adv_form_hidden_inputs = version_scope_hidden_inputs.clone();
    for v in filter.effective_hide_statuses() {
        adv_form_hidden_inputs.push_str(&format!(
            r#"<input type="hidden" name="hide_statuses" value="{}">"#,
            v
        ));
    }

    let public_checkbox = if can_save_public {
        if crate::views::locale::language() == "vi" {
            r#"<label class="text-xs inline-flex items-center gap-1"><input type="checkbox" name="is_public" value="1"> Công khai</label>"#
        } else {
            r#"<label class="text-xs inline-flex items-center gap-1"><input type="checkbox" name="is_public" value="1"> Public</label>"#
        }
    } else {
        ""
    };
    let save_filter_form = if can_save_filter {
        format!(
            r#"<form method="POST" action="/filter_save" class="flex flex-wrap gap-2 items-center mt-2">
                {}
                <input type="text" name="name" placeholder="Saved filter name" class="!max-w-[180px]" required>
                {}
                <button type="submit" class="btn btn-primary btn-sm">{i18n_save_current_filter}</button>
            </form>"#,
            save_hidden_inputs,
            public_checkbox,
            i18n_save_current_filter = crate::views::locale::tr("Save Current Filter"),
        )
    } else {
        String::new()
    };

    let mut permalink_filter = filter.clone();
    permalink_filter.retain_custom_fields(&allowed_cf_ids);
    let permalink_url = build_filter_permalink_url(&permalink_filter, query.filter_id);
    let permalink_bar = format!(
        r#"<div class="flex flex-wrap items-center gap-2 mt-2">
            <label for="filter_permalink_input" class="text-xs font-semibold text-gray-700"><i class="fa fa-link" aria-hidden="true"></i> {i18n_permalink}</label>
            <input type="text" id="filter_permalink_input" value="{}" readonly class="!w-72 text-xs bg-gray-50">
            <button type="button" class="btn btn-white btn-round btn-sm" data-copy-target="filter_permalink_input">{i18n_copy_link}</button>
        </div>"#,
        html_escape(&permalink_url),
        i18n_permalink = crate::views::locale::tr("Permalink:"),
        i18n_copy_link = crate::views::locale::tr("Copy Link"),
    );

    let match_all_sel = if filter.match_type != FILTER_MATCH_ANY {
        "selected"
    } else {
        ""
    };
    let match_any_sel = if filter.match_type == FILTER_MATCH_ANY {
        "selected"
    } else {
        ""
    };

    let rss_export_url = build_issues_rss_url_for(query, ctx.active_project_id);

    let range_badge = if bugs.is_empty() {
        format!("0 / {}", total)
    } else {
        let start = (offset as usize) + 1;
        let end = (offset as usize) + bugs.len();
        format!("{} - {} / {}", start, end, total)
    };

    let version_scope_bar = render_version_scope_bar(filter, query);

    let filter_caption = crate::views::locale::tr("Filters");
    let quick_search = crate::views::locale::tr("Quick search");
    let search_caption = crate::views::locale::tr("Search...");
    let view_caption = crate::views::locale::tr("Viewing Issues");
    let action_caption = crate::views::locale::tr("Select Action");
    let content = format!(
        r#"{}
        <noscript><style>#filter.collapsed > .widget-body {{ display: block; }}</style></noscript>
        <div id="filter" class="widget-box widget-color-blue2 collapsed" data-widget-id="view_issues_filter">
            <div class="widget-header widget-header-small">
                <h4 class="widget-title lighter">
                    <button type="button" data-action="collapse" aria-expanded="false" title="Toggle Filters" class="bg-transparent border-0 text-white cursor-pointer p-0 mr-1">
                        <i class="fa fa-chevron-down" aria-hidden="true"></i>
                    </button>
                    <i class="fa fa-filter" aria-hidden="true"></i> {filter_caption} {}
                </h4>
                <div class="widget-toolbar flex-wrap">
                    <form method="GET" action="/view_all_bug_page" class="inline-flex items-center gap-1.5 m-0">
                        {}
                        <input type="text" name="q" value="{}" placeholder="{search_caption}" aria-label="{quick_search}" class="!w-36 sm:!w-44 !py-1 !px-2 text-xs text-gray-800 bg-white">
                        <button type="submit" class="btn btn-white btn-round btn-sm">{i18n_apply_filter}</button>
                    </form>
                    <a class="btn btn-white btn-round btn-sm" href="/view_all_bug_page" title="Reset Filter">
                        <i class="fa fa-times" aria-hidden="true"></i> {i18n_reset}
                    </a>
                </div>
            </div>
            {}
            <div class="widget-body">
                <form method="GET" action="/view_all_bug_page">
                    <input type="hidden" name="sort" value="{}">
                    <input type="hidden" name="dir" value="{}">
                    <input type="hidden" name="per_page" value="{}">
                    {}
                    <div class="mb-3 pb-3 border-b border-gray-200">
                        <div class="filter-section-title">
                            <i class="fa fa-users" aria-hidden="true"></i> {i18n_people_amp_status}
                        </div>
                        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_reporter}</span>
                                <select name="reporter_id" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_assigned_to}</span>
                                <select name="handler_id" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_monitored_by}</span>
                                <select name="monitored_by" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_note_author}</span>
                                <select name="note_user_id" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_status}</span>
                                <select name="status" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_hide_status}</span>
                                <select name="hide_status" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_resolution}</span>
                                <select name="resolution" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_match_type}</span>
                                <select name="match_type" class="text-xs" aria-label="Match Type">
                                    <option value="0" {}>{i18n_match_all_and}</option>
                                    <option value="1" {}>{i18n_match_any_or}</option>
                                </select>
                            </div>
                        </div>
                    </div>
                    <div class="mb-3 pb-3 border-b border-gray-200">
                        <div class="filter-section-title">
                            <i class="fa fa-tags" aria-hidden="true"></i> {i18n_classification_amp_versions}
                        </div>
                        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_category}</span>
                                <select name="category_id" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_severity}</span>
                                <select name="severity" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_priority}</span>
                                <select name="priority" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_reproducibility}</span>
                                <select name="reproducibility" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_view_status}</span>
                                <select name="view_state" class="text-xs" aria-label="View Status">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_sticky}</span>
                                <select name="sticky" class="text-xs" aria-label="Sticky">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_version}</span>
                                <select name="version" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_target_version}</span>
                                <select name="target_version" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_fixed_in_version}</span>
                                <select name="fixed_in_version" multiple size="4" class="text-xs">{}</select>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_tag}</span>
                                <select name="tag_id" multiple size="4" class="text-xs">{}</select>
                            </div>
                        </div>
                    </div>
                    <div class="mb-3 pb-3 border-b border-gray-200">
                        <div class="filter-section-title">
                            <i class="fa fa-calendar" aria-hidden="true"></i> {i18n_dates_relationships_amp_custom_fiel}
                        </div>
                        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3">
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_date_submitted_from_to}</span>
                                <div class="flex flex-col gap-1">
                                    <input type="date" name="date_submitted_from" value="{}" class="text-xs" aria-label="Date submitted from">
                                    <input type="date" name="date_submitted_to" value="{}" class="text-xs" aria-label="Date submitted to">
                                </div>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_last_updated_from_to}</span>
                                <div class="flex flex-col gap-1">
                                    <input type="date" name="last_updated_from" value="{}" class="text-xs" aria-label="Last updated from">
                                    <input type="date" name="last_updated_to" value="{}" class="text-xs" aria-label="Last updated to">
                                </div>
                            </div>
                            <div class="filter-cell">
                                <span class="filter-label">{i18n_relationship}</span>
                                <div class="flex flex-col gap-1">
                                    <select name="relationship_type" class="text-xs" aria-label="Relationship type">{}</select>
                                    <input type="number" min="1" name="relationship_bug_id" value="{}" placeholder="Target Issue #" class="text-xs">
                                </div>
                            </div>
                            {}
                        </div>
                    </div>
                    <div class="flex flex-wrap gap-2 items-center justify-between">
                        <div class="flex flex-wrap gap-2 items-center">
                            <label class="inline-flex items-center gap-1.5 font-semibold text-xs text-gray-700">{i18n_search}
                                <input type="text" name="q" value="{}" placeholder="Search summary, description, id..." class="!w-56 sm:!w-64">
                            </label>
                            <button type="submit" class="btn btn-primary btn-sm">{i18n_apply_filter}</button>
                            <a class="btn btn-white btn-round btn-sm" href="/view_all_bug_page">{i18n_reset_filter}</a>
                        </div>
                        <span class="text-[11px] text-gray-500"><i class="fa fa-info-circle" aria-hidden="true"></i> {i18n_ctrl_cmd_click_for_multiple}</span>
                    </div>
                </form>
                <div class="mt-3 pt-2 border-t border-gray-200">
                    {}
                    {}
                    {}
                </div>
            </div>
        </div>

        <div class="widget-box widget-color-blue2">
            <div class="widget-header widget-header-small">
                <h4 class="widget-title lighter">
                    <i class="fa fa-columns" aria-hidden="true"></i>
                    {view_caption} ({})
                    <span class="badge badge-toolbar-count">{}</span>
                </h4>
                <div class="widget-toolbar flex-wrap">
                    <a class="btn btn-white btn-round btn-sm" href="/account_manage_columns_page"><i class="fa fa-columns" aria-hidden="true"></i> {i18n_columns}</a>
                    <a class="btn btn-white btn-round btn-sm" href="{}"><i class="fa fa-print" aria-hidden="true"></i> {i18n_print_reports}</a>
                    <a class="btn btn-white btn-round btn-sm" href="{}"><i class="fa fa-download" aria-hidden="true"></i> {i18n_csv_export}</a>
                    <a class="btn btn-white btn-round btn-sm" href="{}"><i class="fa fa-file-excel-o" aria-hidden="true"></i> {i18n_excel_export}</a>
                    <a class="btn btn-white btn-round btn-sm" href="{}"><i class="fa fa-file-word-o" aria-hidden="true"></i> {i18n_word_export}</a>
                    <a class="btn btn-white btn-round btn-sm" href="{}"><i class="fa fa-rss text-orange-600" aria-hidden="true"></i> RSS</a>
                    <a class="btn btn-success btn-sm" href="/bug_report_page"><i class="fa fa-edit" aria-hidden="true"></i> {i18n_report_issue}</a>
                </div>
            </div>
            <div class="widget-body !p-0">
                <form id="bulk_action_form" method="POST" action="/bug_actiongroup">
                    <input type="hidden" name="return_query" value="{}">
                    <div class="widget-toolbox flex flex-wrap items-center justify-between gap-2">
                        <div class="flex flex-wrap items-center gap-1">
                            {}
                        </div>
                        <div class="flex items-center gap-1.5">
                            {} {}
                        </div>
                    </div>
                    <div class="widget-main !p-0">
                        <div class="table-responsive">
                            <table id="buglist" class="data-table !mb-0 !border-0">
                                <thead>
                                    <tr>
                                        {}
                                    </tr>
                                </thead>
                                <tbody>
                                    {}
                                </tbody>
                            </table>
                        </div>
                    </div>
                    <div class="widget-toolbox flex flex-wrap items-center justify-between gap-3">
                        <div class="bulk-action-bar flex flex-wrap gap-2 items-center">
                            <span class="font-bold text-xs text-gray-700">{i18n_action}</span>
                            <select name="action" id="bulk_action_select" class="!w-auto font-semibold text-xs">
                                <option value="" selected disabled>-- {action_caption} --</option>
                                <option value="MOVE">{i18n_move}</option>
                                <option value="COPY">{i18n_copy}</option>
                                <option value="ASSIGN">{i18n_assign}</option>
                                <option value="CLOSE">{i18n_close}</option>
                                <option value="DELETE">{i18n_delete}</option>
                                <option value="RESOLVE">{i18n_resolve}</option>
                                <option value="UP_STATUS">{i18n_update_status}</option>
                                <option value="UP_PRIOR">{i18n_update_priority}</option>
                                <option value="UP_SEV">{i18n_update_severity}</option>
                                <option value="UP_CATEGORY">{i18n_update_category}</option>
                                <option value="UP_TARGET_VERSION">{i18n_update_target_version}</option>
                                <option value="UP_DUE_DATE">{i18n_update_due_date}</option>
                                <option value="VIEW_STATUS">{i18n_update_view_status}</option>
                                <option value="SET_STICKY">{i18n_set_sticky}</option>
                                <option value="ADD_NOTE">{i18n_add_note}</option>
                                <option value="ATTACH_TAGS">{i18n_attach_tags}</option>
                            </select>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="MOVE,COPY">
                                <span class="text-xs">{i18n_project}</span>
                                <select name="target_project_id" class="!w-auto">{}</select>
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="ASSIGN">
                                <span class="text-xs">{i18n_assign_to}</span>
                                <select name="handler_id" class="!w-auto">{}</select>
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="UP_STATUS">
                                <span class="text-xs">{i18n_status_alt}</span>
                                <select name="status" class="!w-auto">
                                    <option value="10">{i18n_new}</option>
                                    <option value="20">{i18n_feedback}</option>
                                    <option value="30">{i18n_acknowledged}</option>
                                    <option value="40">{i18n_confirmed}</option>
                                    <option value="50">{i18n_assigned}</option>
                                    <option value="80">{i18n_resolved}</option>
                                    <option value="90">{i18n_closed}</option>
                                </select>
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="RESOLVE,UP_STATUS">
                                <span class="text-xs">{i18n_resolution_alt}</span>
                                <select name="resolution" class="!w-auto">
                                    <option value="20" selected>{i18n_fixed}</option>
                                    <option value="10">{i18n_open}</option>
                                    <option value="30">{i18n_reopened}</option>
                                    <option value="40">{i18n_unable_to_reproduce}</option>
                                    <option value="50">{i18n_not_fixable}</option>
                                    <option value="60">{i18n_duplicate}</option>
                                    <option value="70">{i18n_not_a_bug}</option>
                                    <option value="80">{i18n_suspended}</option>
                                    <option value="90">{i18n_won_t_fix}</option>
                                </select>
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="UP_PRIOR">
                                <span class="text-xs">{i18n_priority_alt}</span>
                                <select name="priority" class="!w-auto">
                                    <option value="10">{i18n_none}</option>
                                    <option value="20">{i18n_low}</option>
                                    <option value="30" selected>{i18n_normal}</option>
                                    <option value="40">{i18n_high}</option>
                                    <option value="50">{i18n_urgent}</option>
                                    <option value="60">{i18n_immediate}</option>
                                </select>
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="UP_SEV">
                                <span class="text-xs">{i18n_severity_alt}</span>
                                <select name="severity" class="!w-auto">
                                    <option value="10">{i18n_feature}</option>
                                    <option value="20">{i18n_trivial}</option>
                                    <option value="30">{i18n_text}</option>
                                    <option value="40">{i18n_tweak}</option>
                                    <option value="50" selected>{i18n_minor}</option>
                                    <option value="60">{i18n_major}</option>
                                    <option value="70">{i18n_crash}</option>
                                    <option value="80">{i18n_block}</option>
                                </select>
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="UP_CATEGORY">
                                <span class="text-xs">{i18n_category_alt}</span>
                                <select name="category_id" class="!w-auto">{}</select>
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="UP_TARGET_VERSION">
                                <span class="text-xs">{i18n_target_version_alt}</span>
                                <input type="text" name="target_version" placeholder="Version string" class="!w-[140px]">
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="UP_DUE_DATE">
                                <span class="text-xs">{i18n_due_date}</span>
                                <input type="date" name="due_date" class="!w-[140px]">
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="VIEW_STATUS">
                                <span class="text-xs">{i18n_view_status_alt}</span>
                                <select name="view_state" class="!w-auto">
                                    <option value="10">{i18n_public}</option>
                                    <option value="50">{i18n_private}</option>
                                </select>
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="SET_STICKY">
                                <span class="text-xs">{i18n_sticky_alt}</span>
                                <select name="sticky" class="!w-auto">
                                    <option value="0">{i18n_no}</option>
                                    <option value="1">{i18n_yes}</option>
                                </select>
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="ADD_NOTE">
                                <span class="text-xs">{i18n_note}</span>
                                <input type="text" name="bugnote_text" placeholder="Enter note text..." class="!w-[200px]">
                                <select name="note_view_state" class="!w-auto">
                                    <option value="10">{i18n_public}</option>
                                    <option value="50">{i18n_private}</option>
                                </select>
                            </div>
                            <div class="bulk-input-group hidden items-center gap-1.5" data-actions="ATTACH_TAGS">
                                <span class="text-xs">{i18n_tags}</span>
                                <input type="text" name="tag_string" placeholder="Comma-separated tags" class="!w-[180px]">
                            </div>
                            <button type="submit" class="btn btn-primary btn-sm">{i18n_apply}</button>
                        </div>
                        <div class="flex items-center gap-1.5 ml-auto">
                            {} {}
                        </div>
                    </div>
                </form>
            </div>
        </div>
        {}"#,
        err_banner,
        active_filter_badge,
        quick_hidden_inputs,
        html_escape(search_val),
        version_scope_bar,
        html_escape(cur_sort),
        html_escape(cur_dir),
        cur_per_page_str,
        adv_form_hidden_inputs,
        reporter_opts,
        handler_opts,
        monitored_opts,
        note_user_opts,
        status_opts,
        hide_status_opts,
        resolution_opts,
        match_all_sel,
        match_any_sel,
        cat_opts,
        severity_opts,
        priority_opts,
        repro_opts,
        view_state_opts,
        sticky_opts,
        version_opts,
        target_version_opts,
        fixed_version_opts,
        tag_opts,
        html_escape(filter.date_submitted_from.as_deref().unwrap_or("")),
        html_escape(filter.date_submitted_to.as_deref().unwrap_or("")),
        html_escape(filter.last_updated_from.as_deref().unwrap_or("")),
        html_escape(filter.last_updated_to.as_deref().unwrap_or("")),
        rel_type_opts,
        filter
            .relationship_bug_id
            .map(|id| id.to_string())
            .unwrap_or_default(),
        custom_field_cells,
        html_escape(search_val),
        saved_filters_section,
        save_filter_form,
        permalink_bar,
        total,
        range_badge,
        html_escape(&build_print_all_bug_page_url(query)),
        html_escape(&build_csv_export_url(query)),
        html_escape(&build_excel_export_url(query)),
        html_escape(&build_word_export_url(query)),
        html_escape(&rss_export_url),
        html_escape(return_query),
        per_page_html,
        prev_link,
        next_link,
        thead_cells,
        rows_html,
        bulk_proj_opts,
        bulk_handler_opts,
        bulk_cat_opts,
        prev_link,
        next_link,
        render_status_legend(),
        i18n_apply_filter = crate::views::locale::tr("Apply Filter"),
        i18n_reset = crate::views::locale::tr("Reset"),
        i18n_people_amp_status = crate::views::locale::tr("People &amp; Status"),
        i18n_reporter = crate::views::locale::tr("Reporter"),
        i18n_assigned_to = crate::views::locale::tr("Assigned To"),
        i18n_monitored_by = crate::views::locale::tr("Monitored By"),
        i18n_note_author = crate::views::locale::tr("Note Author"),
        i18n_status = crate::views::locale::tr("Status"),
        i18n_hide_status = crate::views::locale::tr("Hide Status"),
        i18n_resolution = crate::views::locale::tr("Resolution"),
        i18n_match_type = crate::views::locale::tr("Match Type"),
        i18n_match_all_and = crate::views::locale::tr("MATCH ALL (AND)"),
        i18n_match_any_or = crate::views::locale::tr("MATCH ANY (OR)"),
        i18n_classification_amp_versions =
            crate::views::locale::tr("Classification &amp; Versions"),
        i18n_category = crate::views::locale::tr("Category"),
        i18n_severity = crate::views::locale::tr("Severity"),
        i18n_priority = crate::views::locale::tr("Priority"),
        i18n_reproducibility = crate::views::locale::tr("Reproducibility"),
        i18n_view_status = crate::views::locale::tr("View Status"),
        i18n_sticky = crate::views::locale::tr("Sticky"),
        i18n_version = crate::views::locale::tr("Version"),
        i18n_target_version = crate::views::locale::tr("Target Version"),
        i18n_fixed_in_version = crate::views::locale::tr("Fixed in Version"),
        i18n_tag = crate::views::locale::tr("Tag"),
        i18n_dates_relationships_amp_custom_fiel =
            crate::views::locale::tr("Dates, Relationships &amp; Custom Fields"),
        i18n_date_submitted_from_to = crate::views::locale::tr("Date Submitted (From / To)"),
        i18n_last_updated_from_to = crate::views::locale::tr("Last Updated (From / To)"),
        i18n_relationship = crate::views::locale::tr("Relationship"),
        i18n_search = crate::views::locale::tr("Search:"),
        i18n_reset_filter = crate::views::locale::tr("Reset Filter"),
        i18n_ctrl_cmd_click_for_multiple = crate::views::locale::tr("Ctrl/Cmd+Click for multiple"),
        i18n_columns = crate::views::locale::tr("Columns"),
        i18n_print_reports = crate::views::locale::tr("Print Reports"),
        i18n_csv_export = crate::views::locale::tr("CSV Export"),
        i18n_excel_export = crate::views::locale::tr("Excel Export"),
        i18n_word_export = crate::views::locale::tr("Word Export"),
        i18n_report_issue = crate::views::locale::tr("Report Issue"),
        i18n_action = crate::views::locale::tr("Action:"),
        i18n_move = crate::views::locale::tr("Move"),
        i18n_copy = crate::views::locale::tr("Copy"),
        i18n_assign = crate::views::locale::tr("Assign"),
        i18n_close = crate::views::locale::tr("Close"),
        i18n_delete = crate::views::locale::tr("Delete"),
        i18n_resolve = crate::views::locale::tr("Resolve"),
        i18n_update_status = crate::views::locale::tr("Update Status"),
        i18n_update_priority = crate::views::locale::tr("Update Priority"),
        i18n_update_severity = crate::views::locale::tr("Update Severity"),
        i18n_update_category = crate::views::locale::tr("Update Category"),
        i18n_update_target_version = crate::views::locale::tr("Update Target Version"),
        i18n_update_due_date = crate::views::locale::tr("Update Due Date"),
        i18n_update_view_status = crate::views::locale::tr("Update View Status"),
        i18n_set_sticky = crate::views::locale::tr("Set Sticky"),
        i18n_add_note = crate::views::locale::tr("Add Note"),
        i18n_attach_tags = crate::views::locale::tr("Attach Tags"),
        i18n_project = crate::views::locale::tr("Project:"),
        i18n_assign_to = crate::views::locale::tr("Assign To:"),
        i18n_status_alt = crate::views::locale::tr("Status:"),
        i18n_new = crate::views::locale::tr("new"),
        i18n_feedback = crate::views::locale::tr("feedback"),
        i18n_acknowledged = crate::views::locale::tr("acknowledged"),
        i18n_confirmed = crate::views::locale::tr("confirmed"),
        i18n_assigned = crate::views::locale::tr("assigned"),
        i18n_resolved = crate::views::locale::tr("resolved"),
        i18n_closed = crate::views::locale::tr("closed"),
        i18n_resolution_alt = crate::views::locale::tr("Resolution:"),
        i18n_fixed = crate::views::locale::tr("fixed"),
        i18n_open = crate::views::locale::tr("open"),
        i18n_reopened = crate::views::locale::tr("reopened"),
        i18n_unable_to_reproduce = crate::views::locale::tr("unable to reproduce"),
        i18n_not_fixable = crate::views::locale::tr("not fixable"),
        i18n_duplicate = crate::views::locale::tr("duplicate"),
        i18n_not_a_bug = crate::views::locale::tr("not a bug"),
        i18n_suspended = crate::views::locale::tr("suspended"),
        i18n_won_t_fix = crate::views::locale::tr("won't fix"),
        i18n_priority_alt = crate::views::locale::tr("Priority:"),
        i18n_none = crate::views::locale::tr("none"),
        i18n_low = crate::views::locale::tr("low"),
        i18n_normal = crate::views::locale::tr("normal"),
        i18n_high = crate::views::locale::tr("high"),
        i18n_urgent = crate::views::locale::tr("urgent"),
        i18n_immediate = crate::views::locale::tr("immediate"),
        i18n_severity_alt = crate::views::locale::tr("Severity:"),
        i18n_feature = crate::views::locale::tr("feature"),
        i18n_trivial = crate::views::locale::tr("trivial"),
        i18n_text = crate::views::locale::tr("text"),
        i18n_tweak = crate::views::locale::tr("tweak"),
        i18n_minor = crate::views::locale::tr("minor"),
        i18n_major = crate::views::locale::tr("major"),
        i18n_crash = crate::views::locale::tr("crash"),
        i18n_block = crate::views::locale::tr("block"),
        i18n_category_alt = crate::views::locale::tr("Category:"),
        i18n_target_version_alt = crate::views::locale::tr("Target Version:"),
        i18n_due_date = crate::views::locale::tr("Due Date:"),
        i18n_view_status_alt = crate::views::locale::tr("View Status:"),
        i18n_public = crate::views::locale::tr("public"),
        i18n_private = crate::views::locale::tr("private"),
        i18n_sticky_alt = crate::views::locale::tr("Sticky:"),
        i18n_no = crate::views::locale::tr("no"),
        i18n_yes = crate::views::locale::tr("yes"),
        i18n_note = crate::views::locale::tr("Note:"),
        i18n_tags = crate::views::locale::tr("Tags:"),
        i18n_apply = crate::views::locale::tr("Apply"),
    );

    render_layout("View Issues", ctx, flash_msg, &content)
}

#[allow(clippy::too_many_arguments)]
pub fn render_bug_report_page(
    ctx: &AuthContext,
    project_opts: &[(i64, String, bool)],
    categories: &[(i64, String)],
    selected_category_id: Option<i64>,
    versions: &[ProjectVersion],
    assignable_users: &[User],
    custom_fields: &[CustomField],
    effective_access: i32,
    flash_err: Option<&str>,
    flash_msg: Option<&str>,
    created_bug_id: Option<i64>,
    report_stay: bool,
) -> Html<String> {
    let mut proj_opts = String::new();
    for (pid, pname, is_selected) in project_opts {
        let sel = if *is_selected { "selected" } else { "" };
        proj_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            pid,
            sel,
            html_escape(pname)
        ));
    }

    let mut cat_opts = String::new();
    for (cid, cname) in categories {
        let sel = if selected_category_id == Some(*cid) {
            "selected"
        } else {
            ""
        };
        cat_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            cid,
            sel,
            html_escape(cname)
        ));
    }

    let mut ver_opts = format!(
        r#"<option value="">{}</option>"#,
        crate::views::locale::tr("(none)")
    );
    let mut target_ver_opts = format!(
        r#"<option value="">{}</option>"#,
        crate::views::locale::tr("(none)")
    );
    let allow_unreleased = effective_access >= crate::models::ACCESS_DEVELOPER;
    for v in versions {
        if v.obsolete == 0 {
            let escaped = html_escape(&v.version);
            if v.released != 0 || allow_unreleased {
                ver_opts.push_str(&format!(r#"<option value="{0}">{0}</option>"#, escaped));
            }
            if v.released == 0 && allow_unreleased {
                target_ver_opts.push_str(&format!(r#"<option value="{0}">{0}</option>"#, escaped));
            }
        }
    }

    let target_ver_row = if allow_unreleased {
        format!(
            r#"<tr>
                <th class="category"><label for="target_version">{i18n_target_version}</label></th>
                <td class="input-col"><select id="target_version" name="target_version">{}</select></td>
            </tr>"#,
            target_ver_opts,
            i18n_target_version = crate::views::locale::tr("Target Version"),
        )
    } else {
        String::new()
    };

    let assign_to_row = if effective_access >= crate::models::ACCESS_DEVELOPER {
        let mut user_opts = format!(
            r#"<option value="0" selected>{}</option>"#,
            crate::views::locale::tr("(Unassigned / Category Default)")
        );
        for u in assignable_users {
            let display = if !u.realname.trim().is_empty() {
                format!("{} ({})", u.username, u.realname)
            } else {
                u.username.clone()
            };
            user_opts.push_str(&format!(
                r#"<option value="{}">{}</option>"#,
                u.id,
                html_escape(&display)
            ));
        }
        format!(
            r#"<tr>
                <th class="category"><label for="handler_id">{i18n_assign_to}</label></th>
                <td class="input-col"><select id="handler_id" name="handler_id">{}</select></td>
            </tr>"#,
            user_opts,
            i18n_assign_to = crate::views::locale::tr("Assign To"),
        )
    } else {
        String::new()
    };

    let dummy_cats: Vec<Category> = categories
        .iter()
        .map(|(id, name)| Category {
            id: *id,
            project_id: 0,
            user_id: 0,
            name: name.clone(),
            status: 0,
        })
        .collect();
    let empty_vals = HashMap::new();
    let cf_rows_html = crate::views::custom_fields::render_custom_fields_form_rows(
        custom_fields,
        &empty_vals,
        effective_access,
        crate::views::custom_fields::CustomFieldFormMode::Report,
        versions,
        &dummy_cats,
    );

    let err_banner = flash_err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let (created_banner, layout_flash) = if let Some(cid) = created_bug_id {
        (
            format!(
                r#"<div class="flash-message"><i class="fa fa-check-circle" aria-hidden="true"></i> {i18n_issue} <a href="/view_bug_page/{cid}">#{cid:07}</a> {i18n_submitted_successfully}</div>"#,
                cid = cid,
                i18n_issue = crate::views::locale::tr("Issue"),
                i18n_submitted_successfully = crate::views::locale::tr("submitted successfully."),
            ),
            None,
        )
    } else {
        (String::new(), flash_msg)
    };

    let dropzone_html = render_dropzone_html("report", "Drag and drop files here, or");

    let label_check_to_report_more_issues = crate::views::locale::tr("Check to report more issues");
    let label_additional_information = crate::views::locale::tr("Additional Information");
    let label_enter_issue_details = crate::views::locale::tr("Enter Issue Details");
    let label_steps_to_reproduce = crate::views::locale::tr("Steps To Reproduce");
    let label_reproducibility = crate::views::locale::tr("Reproducibility");
    let label_product_version = crate::views::locale::tr("Product Version");
    let label_product_build = crate::views::locale::tr("Product Build");
    let label_issue_summary = crate::views::locale::tr("Issue Summary");
    let label_attach_files = crate::views::locale::tr("Attach Files");
    let label_submit_issue = crate::views::locale::tr("Submit Issue");
    let label_description = crate::views::locale::tr("Description");
    let label_view_status = crate::views::locale::tr("View Status");
    let label_report_stay = crate::views::locale::tr("Report Stay");
    let label_os_version = crate::views::locale::tr("OS Version");
    let label_required = crate::views::locale::tr("* required");
    let label_category = crate::views::locale::tr("Category");
    let label_severity = crate::views::locale::tr("Severity");
    let label_priority = crate::views::locale::tr("Priority");
    let label_platform = crate::views::locale::tr("Platform");
    let label_due_date = crate::views::locale::tr("Due Date");
    let label_project = crate::views::locale::tr("Project");
    let label_private = crate::views::locale::tr("private");
    let label_public = crate::views::locale::tr("public");
    let label_os = crate::views::locale::tr("OS");
    let content = format!(
        r#"{}{}
        <form method="POST" action="/bug_report" enctype="multipart/form-data">
            <div class="widget-box widget-color-blue2">
                <div class="widget-header widget-header-small">
                    <h4 class="widget-title lighter">
                        <i class="ace-icon fa fa-edit" aria-hidden="true"></i>
                        {label_enter_issue_details}
                    </h4>
                </div>
                <div class="widget-body">
                    <div class="widget-main no-padding">
                        <div class="table-responsive">
                            <table class="form-table form-table-left">
                                <tr>
                                    <th class="category"><label for="project_id">{label_project}</label></th>
                                    <td class="input-col"><select id="project_id" name="project_id" data-reload-url="/bug_report_page">{}</select></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="category_id">{label_category}</label></th>
                                    <td class="input-col"><select id="category_id" name="category_id">{}</select></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="reproducibility">{label_reproducibility}</label></th>
                                    <td class="input-col">
                                        <select id="reproducibility" name="reproducibility">
                                            <option value="10">{i18n_always}</option>
                                            <option value="30">{i18n_sometimes}</option>
                                            <option value="50">{i18n_random}</option>
                                            <option value="70" selected>{i18n_have_not_tried}</option>
                                            <option value="90">{i18n_unable_to_reproduce}</option>
                                            <option value="100">{i18n_n_a}</option>
                                        </select>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="severity">{label_severity}</label></th>
                                    <td class="input-col">
                                        <select id="severity" name="severity">
                                            <option value="10">{i18n_feature}</option>
                                            <option value="20">{i18n_trivial}</option>
                                            <option value="30">{i18n_text}</option>
                                            <option value="40">{i18n_tweak}</option>
                                            <option value="50" selected>{i18n_minor}</option>
                                            <option value="60">{i18n_major}</option>
                                            <option value="70">{i18n_crash}</option>
                                            <option value="80">{i18n_block}</option>
                                        </select>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="priority">{label_priority}</label></th>
                                    <td class="input-col">
                                        <select id="priority" name="priority">
                                            <option value="10">{i18n_none}</option>
                                            <option value="20">{i18n_low}</option>
                                            <option value="30" selected>{i18n_normal}</option>
                                            <option value="40">{i18n_high}</option>
                                            <option value="50">{i18n_urgent}</option>
                                            <option value="60">{i18n_immediate}</option>
                                        </select>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="platform">{label_platform}</label></th>
                                    <td class="input-col"><input type="text" id="platform" name="platform" placeholder="e.g. x86_64, arm64"></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="os">{label_os}</label></th>
                                    <td class="input-col"><input type="text" id="os" name="os" placeholder="e.g. Linux, macOS, Windows"></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="os_build">{label_os_version}</label></th>
                                    <td class="input-col"><input type="text" id="os_build" name="os_build" placeholder="e.g. 14.5, 22.04 LTS"></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="version">{label_product_version}</label></th>
                                    <td class="input-col"><select id="version" name="version">{}</select></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="build">{label_product_build}</label></th>
                                    <td class="input-col"><input type="text" id="build" name="build" placeholder="Product Build" class="input-w-220"></td>
                                </tr>
                                {}
                                {}
                                <tr>
                                    <th class="category"><label for="due_date">{label_due_date}</label></th>
                                    <td class="input-col"><input type="date" id="due_date" name="due_date" class="input-w-220"></td>
                                </tr>
                                <tr>
                                    <th class="category"><span class="required">*</span> <label for="summary">{label_issue_summary}</label></th>
                                    <td class="input-col"><input type="text" id="summary" name="summary" required></td>
                                </tr>
                                <tr>
                                    <th class="category"><span class="required">*</span> <label for="description">{label_description}</label></th>
                                    <td class="input-col"><textarea id="description" name="description" rows="6"></textarea></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="steps_to_reproduce">{label_steps_to_reproduce}</label></th>
                                    <td class="input-col"><textarea id="steps_to_reproduce" name="steps_to_reproduce" rows="4"></textarea></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="additional_information">{label_additional_information}</label></th>
                                    <td class="input-col"><textarea id="additional_information" name="additional_information" rows="4"></textarea></td>
                                </tr>
                                {}
                                <tr>
                                    <th class="category">{label_attach_files}</th>
                                    <td class="input-col">{}</td>
                                </tr>
                                <tr>
                                    <th class="category">{label_view_status}</th>
                                    <td class="input-col">
                                        <label class="inline-label">
                                            <input type="radio" name="view_state" value="10" checked> {label_public}
                                        </label>
                                        <label class="inline-label">
                                            <input type="radio" name="view_state" value="50"> {label_private}
                                        </label>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="report_stay">{label_report_stay}</label></th>
                                    <td class="input-col">
                                        <label class="inline-label">
                                            <input type="checkbox" id="report_stay" name="report_stay" value="1"{}>
                                            <span>{label_check_to_report_more_issues}</span>
                                        </label>
                                    </td>
                                </tr>
                            </table>
                        </div>
                    </div>
                    <div class="widget-toolbox toolbox-split">
                        <button type="submit" class="btn btn-primary btn-white btn-round">
                            <i class="fa fa-check" aria-hidden="true"></i> {label_submit_issue}
                        </button>
                        <span class="required">{label_required}</span>
                    </div>
                </div>
            </div>
        </form>"#,
        err_banner,
        created_banner,
        proj_opts,
        cat_opts,
        ver_opts,
        target_ver_row,
        assign_to_row,
        cf_rows_html,
        dropzone_html,
        if report_stay { " checked" } else { "" },
        i18n_always = crate::views::locale::tr("always"),
        i18n_sometimes = crate::views::locale::tr("sometimes"),
        i18n_random = crate::views::locale::tr("random"),
        i18n_have_not_tried = crate::views::locale::tr("have not tried"),
        i18n_unable_to_reproduce = crate::views::locale::tr("unable to reproduce"),
        i18n_n_a = crate::views::locale::tr("N/A"),
        i18n_feature = crate::views::locale::tr("feature"),
        i18n_trivial = crate::views::locale::tr("trivial"),
        i18n_text = crate::views::locale::tr("text"),
        i18n_tweak = crate::views::locale::tr("tweak"),
        i18n_minor = crate::views::locale::tr("minor"),
        i18n_major = crate::views::locale::tr("major"),
        i18n_crash = crate::views::locale::tr("crash"),
        i18n_block = crate::views::locale::tr("block"),
        i18n_none = crate::views::locale::tr("none"),
        i18n_low = crate::views::locale::tr("low"),
        i18n_normal = crate::views::locale::tr("normal"),
        i18n_high = crate::views::locale::tr("high"),
        i18n_urgent = crate::views::locale::tr("urgent"),
        i18n_immediate = crate::views::locale::tr("immediate"),
    );

    render_layout("Report Issue", ctx, layout_flash, &content)
}

pub fn render_status_change_form(
    bug: &Bug,
    effective_access: i32,
    custom_fields: &[CustomField],
    cf_values: &[CustomFieldValue],
    versions: &[ProjectVersion],
    categories: &[Category],
) -> String {
    render_status_change_form_with_workflow(
        bug,
        effective_access,
        custom_fields,
        cf_values,
        versions,
        categories,
        &crate::models::WorkflowThresholds::default(),
        &crate::models::WorkflowTransitions::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_status_change_form_with_workflow(
    bug: &Bug,
    effective_access: i32,
    custom_fields: &[CustomField],
    cf_values: &[CustomFieldValue],
    versions: &[ProjectVersion],
    categories: &[Category],
    thresholds: &crate::models::WorkflowThresholds,
    transitions: &crate::models::WorkflowTransitions,
) -> String {
    let mut status_opts = String::new();
    for &(code, name) in crate::models::ALL_STATUSES {
        let is_current = bug.status == code;
        if !is_current {
            if !transitions.is_transition_allowed(bug.status, code) {
                continue;
            }
            let min_acc = transitions.min_access_for_status(bug.status, code, thresholds);
            if effective_access < min_acc {
                continue;
            }
        }
        let sel = if is_current { "selected" } else { "" };
        status_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            code,
            sel,
            crate::views::locale::tr(name)
        ));
    }

    let mut res_opts = String::new();
    for (code, name) in [
        (10, "open"),
        (20, "fixed"),
        (30, "reopened"),
        (40, "unable to reproduce"),
        (50, "not fixable"),
        (60, "duplicate"),
        (70, "not a bug"),
        (80, "suspended"),
        (90, "won't fix"),
    ] {
        let sel = if bug.resolution == code {
            "selected"
        } else {
            ""
        };
        res_opts.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            code,
            sel,
            crate::views::locale::tr(name)
        ));
    }

    let mut val_map = HashMap::new();
    for v in cf_values {
        val_map.insert(v.field_id, v.value.clone());
    }

    let mut cf_inputs = String::new();
    for cf in custom_fields {
        if effective_access < cf.access_level_r {
            continue;
        }
        let is_resolve_disp = cf.display_resolved != 0 && effective_access >= 55;
        let is_close_disp = cf.display_closed != 0 && effective_access >= 70;
        let qualifies = if bug.status < 80 {
            is_resolve_disp || is_close_disp
        } else if bug.status < 90 {
            is_close_disp
        } else {
            false
        };

        if qualifies {
            let is_req = (is_resolve_disp && cf.require_resolved != 0)
                || (is_close_disp && cf.require_closed != 0);
            let can_write = effective_access >= cf.access_level_rw;
            let current_val = val_map
                .get(&cf.id)
                .map(|s| s.as_str())
                .unwrap_or(cf.default_value.as_str());
            // Do not set HTML required attribute on the status form input: the status form handles
            // multiple transition targets (e.g. assigning or resolving), so client-side required
            // attributes would block intermediate non-resolve status changes. The server validates
            // requirements based on the chosen target status.
            let input_html = crate::views::custom_fields::render_custom_field_input(
                cf,
                current_val,
                false,
                !can_write,
                versions,
                categories,
            );
            let req_star = if is_req { " *" } else { "" };
            cf_inputs.push_str(&format!(
                r#"<label class="m-0 text-xs font-bold text-[#555]">{}{}: {}</label>"#,
                html_escape(&cf.name),
                req_star,
                input_html
            ));
        }
    }

    format!(
        r#"<form method="POST" action="/bug_change_status/{}" class="inline-flex gap-1.5 items-center flex-wrap">
            <label class="m-0 text-xs font-bold text-[#555]">{i18n_status} <select name="new_status" title="Status" class="!w-auto font-normal">{}</select></label>
            <label class="m-0 text-xs font-bold text-[#555]">{i18n_resolution} <select name="resolution" title="Resolution" class="!w-auto font-normal">{}</select></label>
            <input type="text" name="note" placeholder="{note_placeholder}" class="!w-[150px]">
            {}
            <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-exchange" aria-hidden="true"></i> {i18n_change_status}</button>
        </form>"#,
        bug.id,
        status_opts,
        res_opts,
        cf_inputs,
        i18n_status = crate::views::locale::tr("Status:"),
        i18n_resolution = crate::views::locale::tr("Resolution:"),
        note_placeholder = crate::views::locale::tr("Optional status note"),
        i18n_change_status = crate::views::locale::tr("Change Status"),
    )
}

pub fn render_dropzone_html(id_suffix: &str, prompt: &str) -> String {
    let id = html_escape(id_suffix);
    let prompt = html_escape(crate::views::locale::tr(prompt));
    format!(
        r#"<div id="dropzone-{id}" class="mantis-dropzone" data-dropzone data-dropzone-input="file-input-{id}" data-dropzone-list="file-list-{id}">
            <input type="file" name="file" id="file-input-{id}" class="mantis-dropzone-input" multiple>
            <p class="mantis-dropzone-prompt">{prompt} <span class="mantis-dropzone-browse">{i18n_browse}</span></p>
            <div id="file-list-{id}" class="mantis-dropzone-list"></div>
        </div>"#,
        i18n_browse = crate::views::locale::tr("browse"),
    )
}

pub fn render_upload_form_html(bug_id: i64) -> String {
    let dropzone = render_dropzone_html("view", "Drag and drop files here to attach, or");
    format!(
        r#"<form method="POST" action="/bug_file_add/{}" enctype="multipart/form-data" class="mt-2.5">
            {}
            <div class="mt-2">
                <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-upload" aria-hidden="true"></i> {i18n_upload_files}</button>
            </div>
        </form>"#,
        bug_id,
        dropzone,
        i18n_upload_files = crate::views::locale::tr("Upload Files"),
    )
}

pub fn render_monitors_html(monitors: &[User], bug_id: i64) -> String {
    if monitors.is_empty() {
        return format!(
            "<p>{}</p>",
            crate::views::locale::tr("No users monitoring this issue.")
        );
    }
    let mut out = String::from(r#"<div class="monitor-pill-list">"#);
    for m in monitors {
        let display_name = if !m.realname.trim().is_empty() {
            format!(
                "{} ({})",
                html_escape(&m.username),
                html_escape(&m.realname)
            )
        } else {
            html_escape(&m.username)
        };
        let remove_btn = format!(
            r#"<form method="POST" action="/bug_monitor_delete/{}" class="inline-form">
                <input type="hidden" name="user_id" value="{}">
                <button type="submit" class="btn btn-danger btn-white btn-round btn-sm" title="Remove monitor" aria-label="Remove {}"><i class="fa fa-times" aria-hidden="true"></i></button>
            </form>"#,
            bug_id,
            m.id,
            html_escape(&m.username)
        );
        out.push_str(&format!(
            r#"<span class="monitor-pill"><i class="fa fa-user" aria-hidden="true"></i> <span>{}</span> {}</span>"#,
            display_name, remove_btn
        ));
    }
    out.push_str("</div>");
    out
}

pub fn render_monitor_form_html(bug_id: i64) -> String {
    format!(
        r#"<form method="POST" action="/bug_monitor_add/{}" class="mt-2.5 flex gap-2 items-center flex-wrap">
            <input type="text" name="username" placeholder="Username" class="!max-w-[200px]" required>
            <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-user-plus" aria-hidden="true"></i> {i18n_add_monitor}</button>
        </form>"#,
        bug_id,
        i18n_add_monitor = crate::views::locale::tr("Add Monitor"),
    )
}

pub fn render_file_preview_html(
    file_id: i64,
    filename: &str,
    is_safe_image: bool,
    text_content: Option<&str>,
) -> String {
    if is_safe_image {
        format!(
            r#"<div class="mt-1.5">
                <a href="/file/bug/{}/{}">
                    <img src="/file/bug/{}/{}?inline=1" alt="{}" class="file-preview-img">
                </a>
            </div>"#,
            file_id,
            html_escape(filename),
            file_id,
            html_escape(filename),
            html_escape(filename)
        )
    } else if let Some(text) = text_content {
        format!(
            r#"<details class="mt-1.5">
                <summary class="cursor-pointer text-[#0052cc] text-xs">{i18n_preview}</summary>
                <pre class="file-preview-pre">{}</pre>
            </details>"#,
            html_escape(text),
            i18n_preview = crate::views::locale::tr("Preview"),
        )
    } else {
        String::new()
    }
}

pub fn render_reminder_badge(note_type: i32) -> &'static str {
    if note_type == 1 {
        if crate::views::locale::language() == "vi" {
            r#" <span class="badge badge-reminder">Lời nhắc</span>"#
        } else {
            r#" <span class="badge badge-reminder">Reminder</span>"#
        }
    } else {
        ""
    }
}

fn priority_icon_html(priority: i32) -> &'static str {
    match priority {
        60 => r#"<i class="fa fa-exclamation-circle prio-immediate" aria-hidden="true"></i> "#,
        50 => r#"<i class="fa fa-arrow-up prio-urgent" aria-hidden="true"></i> "#,
        40 => r#"<i class="fa fa-chevron-up prio-high" aria-hidden="true"></i> "#,
        30 => r#"<i class="fa fa-minus prio-normal" aria-hidden="true"></i> "#,
        20 => r#"<i class="fa fa-chevron-down prio-low" aria-hidden="true"></i> "#,
        10 => r#"<i class="fa fa-circle-o prio-none" aria-hidden="true"></i> "#,
        _ => "",
    }
}

fn render_formatted_block(
    raw: &str,
    format_ctx: &crate::views::formatting::FormatContext,
) -> String {
    if format_ctx.enabled {
        crate::views::formatting::format_text(raw, format_ctx)
    } else {
        format!(
            r#"<div class="whitespace-pre-wrap">{}</div>"#,
            html_escape(raw)
        )
    }
}

fn render_collapsible_widget_box(
    widget_id: &str,
    anchor_id: Option<&str>,
    icon_class: &str,
    title: &str,
    extra_toolbar_html: &str,
    body_html: &str,
    toolbox_html: Option<&str>,
) -> String {
    let id_attr = anchor_id
        .map(|a| format!(r#" id="{}""#, html_escape(a)))
        .unwrap_or_default();
    let toolbox = toolbox_html
        .filter(|t| !t.trim().is_empty())
        .map(|t| format!(r#"<div class="widget-toolbox action-toolbar">{}</div>"#, t))
        .unwrap_or_default();
    format!(
        r#"<div{id_attr} class="widget-box widget-color-blue2" data-widget-id="{wid}">
            <div class="widget-header widget-header-small">
                <h4 class="widget-title lighter">
                    <i class="ace-icon fa {icon}" aria-hidden="true"></i>
                    {title}
                </h4>
                <div class="widget-toolbar">
                    {extra_toolbar}
                    <button type="button" data-action="collapse" aria-expanded="true" aria-controls="widget-body-{wid}" aria-label="Toggle {title_attr}">
                        <i class="ace-icon fa fa-chevron-up" aria-hidden="true"></i>
                    </button>
                </div>
            </div>
            <div class="widget-body" id="widget-body-{wid}">
                {body}
                {toolbox}
            </div>
        </div>"#,
        id_attr = id_attr,
        wid = html_escape(widget_id),
        icon = html_escape(icon_class),
        title = html_escape(crate::views::locale::tr(title)),
        title_attr = html_escape(crate::views::locale::tr(title)),
        extra_toolbar = extra_toolbar_html,
        body = body_html,
        toolbox = toolbox
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_bug_action_toolbar(
    bug: &Bug,
    eff: i32,
    current_user_id: i64,
    handler_name: &str,
    users: &[User],
    is_monitoring: bool,
    can_clone: bool,
    can_move: bool,
    custom_fields: &[CustomField],
    cf_values: &[CustomFieldValue],
    versions: &[ProjectVersion],
    cats: &[Category],
) -> String {
    render_bug_action_toolbar_with_workflow(
        bug,
        eff,
        current_user_id,
        handler_name,
        users,
        is_monitoring,
        can_clone,
        can_move,
        custom_fields,
        cf_values,
        versions,
        cats,
        &crate::models::WorkflowThresholds::default(),
        &crate::models::WorkflowTransitions::default(),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_bug_action_toolbar_with_workflow(
    bug: &Bug,
    eff: i32,
    current_user_id: i64,
    handler_name: &str,
    users: &[User],
    is_monitoring: bool,
    can_clone: bool,
    can_move: bool,
    custom_fields: &[CustomField],
    cf_values: &[CustomFieldValue],
    versions: &[ProjectVersion],
    cats: &[Category],
    thresholds: &crate::models::WorkflowThresholds,
    transitions: &crate::models::WorkflowTransitions,
) -> String {
    let mut actions_html = String::new();
    let can_edit = eff >= thresholds.update_bug
        || (eff >= thresholds.report_bug && bug.reporter_id == current_user_id);
    if can_edit {
        actions_html.push_str(&format!(
            r#"<a class="btn btn-primary btn-white btn-round btn-sm" href="/update_bug_page/{}"><i class="fa fa-pencil" aria-hidden="true"></i> {i18n_edit}</a>"#,
            bug.id
        ,
        i18n_edit = crate::views::locale::tr("Edit"),
));
    }

    if eff >= thresholds.assign_bug {
        let mut user_opts = format!(
            r#"<option value="0">({})</option>"#,
            crate::views::locale::tr("Unassigned")
        );
        let mut found_handler = bug.handler_id <= 0;
        for u in users {
            let sel = if u.id == bug.handler_id {
                found_handler = true;
                "selected"
            } else {
                ""
            };
            user_opts.push_str(&format!(
                r#"<option value="{}" {}>{}</option>"#,
                u.id,
                sel,
                html_escape(&u.username)
            ));
        }
        if !found_handler {
            user_opts.push_str(&format!(
                r#"<option value="{}" selected>{}</option>"#,
                bug.handler_id,
                html_escape(handler_name)
            ));
        }
        actions_html.push_str(&format!(
            r#"<form method="POST" action="/bug_assign/{}" class="inline-flex-form">
                <select name="handler_id" class="select-auto">{}</select>
                <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-user" aria-hidden="true"></i> {i18n_assign_to}</button>
            </form>"#,
            bug.id, user_opts
        ,
        i18n_assign_to = crate::views::locale::tr("Assign To"),
));
    }

    if eff >= thresholds.update_bug_status {
        let status_form = render_status_change_form_with_workflow(
            bug,
            eff,
            custom_fields,
            cf_values,
            versions,
            cats,
            thresholds,
            transitions,
        );
        actions_html.push_str(&status_form);
    }

    if is_monitoring {
        actions_html.push_str(&format!(
            r#"<form method="POST" action="/bug_monitor_delete/{}" class="inline-form">
                <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-eye-slash" aria-hidden="true"></i> {i18n_end_monitoring}</button>
            </form>"#,
            bug.id
        ,
        i18n_end_monitoring = crate::views::locale::tr("End Monitoring"),
));
    } else if eff >= thresholds.monitor_bug {
        actions_html.push_str(&format!(
            r#"<form method="POST" action="/bug_monitor_add/{}" class="inline-form">
                <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-eye" aria-hidden="true"></i> {i18n_monitor}</button>
            </form>"#,
            bug.id
        ,
        i18n_monitor = crate::views::locale::tr("Monitor"),
));
    }

    if eff >= thresholds.set_bug_sticky {
        let (stick_label, stick_cls) = if bug.sticky == 1 {
            ("Unstick", "btn btn-warning btn-white btn-round btn-sm")
        } else {
            ("Stick", "btn btn-white btn-round btn-sm")
        };
        actions_html.push_str(&format!(
            r#"<form method="POST" action="/bug_stick/{}" class="inline-form">
                <button type="submit" class="{}"><i class="fa fa-thumb-tack" aria-hidden="true"></i> {}</button>
            </form>"#,
            bug.id, stick_cls, stick_label
        ));
    }

    if can_clone {
        actions_html.push_str(&format!(
            r#"<a class="btn btn-white btn-round btn-sm" href="/bug_clone_page/{}"><i class="fa fa-clone" aria-hidden="true"></i> {i18n_clone}</a>"#,
            bug.id
        ,
        i18n_clone = crate::views::locale::tr("Clone"),
));
    }

    if can_move {
        actions_html.push_str(&format!(
            r#"<a class="btn btn-white btn-round btn-sm" href="/bug_move_page/{}"><i class="fa fa-arrows" aria-hidden="true"></i> {i18n_move}</a>"#,
            bug.id
        ,
        i18n_move = crate::views::locale::tr("Move"),
));
    }

    let can_close = eff >= transitions.min_access_for_status(bug.status, 90, thresholds)
        && transitions.is_transition_allowed(bug.status, 90);
    if can_close && bug.status < 90 {
        let close_res = if bug.resolution > 10 {
            bug.resolution
        } else {
            20
        };
        actions_html.push_str(&format!(
            r#"<form method="POST" action="/bug_change_status/{}" class="inline-form" data-confirm="Close this issue?">
                <input type="hidden" name="new_status" value="90">
                <input type="hidden" name="resolution" value="{}">
                <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-check-square-o" aria-hidden="true"></i> {i18n_close}</button>
            </form>"#,
            bug.id, close_res
        ,
        i18n_close = crate::views::locale::tr("Close"),
));
    }

    actions_html.push_str(&format!(
        r#"<a class="btn btn-white btn-round btn-sm" href="/bug_revision_view_page/{}"><i class="fa fa-history" aria-hidden="true"></i> {i18n_revisions}</a>"#,
        bug.id
    ,
        i18n_revisions = crate::views::locale::tr("Revisions"),
));

    if eff >= thresholds.delete_bug {
        actions_html.push_str(&format!(
            r#"<form method="POST" action="/bug_delete/{}" class="inline-form" data-confirm="Delete this issue? This action cannot be undone.">
                <button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_delete_issue}</button>
            </form>"#,
            bug.id
        ,
        i18n_delete_issue = crate::views::locale::tr("Delete Issue"),
));
    }

    actions_html
}

pub fn render_bugnote_add_form(bug_id: i64, eff: i32) -> String {
    if eff < 25 {
        return String::new();
    }
    let priv_opt = if eff >= 55 {
        if crate::views::locale::language() == "vi" {
            r#"<option value="50">riêng tư</option>"#
        } else {
            r#"<option value="50">private</option>"#
        }
    } else {
        ""
    };
    let time_row = if eff >= 55 {
        if crate::views::locale::language() == "vi" {
            r#"<tr>
                <th class="category">Thời gian (giờ:phút hoặc số phút)</th>
                <td class="input-col"><input type="text" name="time_tracking" placeholder="00:00 or minutes" class="input-w-160"></td>
            </tr>"#
        } else {
            r#"<tr>
                <th class="category">Time Tracking (HH:MM or mins)</th>
                <td class="input-col"><input type="text" name="time_tracking" placeholder="00:00 or minutes" class="input-w-160"></td>
            </tr>"#
        }
    } else {
        ""
    };
    format!(
        r#"<form method="POST" action="/bugnote_add/{}">
                <div class="table-responsive">
                    <table class="form-table form-table-left">
                        <tr>
                            <th class="category">{i18n_note}</th>
                            <td class="input-col"><textarea name="note" rows="5" required></textarea></td>
                        </tr>
                        <tr>
                            <th class="category">{i18n_view_status}</th>
                            <td class="input-col">
                                <select name="view_state" class="select-auto">
                                    <option value="10">{i18n_public}</option>
                                    {}
                                </select>
                            </td>
                        </tr>
                        {}
                    </table>
                </div>
                <div class="widget-toolbox mt-8">
                    <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-comment" aria-hidden="true"></i> {i18n_add_note}</button>
                </div>
            </form>"#,
        bug_id,
        priv_opt,
        time_row,
        i18n_note = crate::views::locale::tr("Note"),
        i18n_view_status = crate::views::locale::tr("View Status"),
        i18n_public = crate::views::locale::tr("public"),
        i18n_add_note = crate::views::locale::tr("Add Note"),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn render_view_bug_page(
    ctx: &AuthContext,
    full: &BugFull,
    proj_name: &str,
    cat_name: &str,
    reporter_name: &str,
    handler_name: &str,
    eff: i32,
    cf_values: &[CustomFieldValue],
    actions_html: &str,
    tags_html: &str,
    rels_html: &str,
    rel_form_html: &str,
    files_html: &str,
    upload_form_html: &str,
    notes_html: &str,
    note_form_html: &str,
    monitors_html: &str,
    monitor_form_html: &str,
    history_html: &str,
    jira_link: Option<&JiraLink>,
    jira_section_html: &str,
    flash_msg: Option<&str>,
    flash_err: Option<&str>,
    format_ctx: &crate::views::formatting::FormatContext,
) -> Html<String> {
    let bug = &full.bug;
    // Note: flash_msg is rendered once by render_layout; only render flash_err here.
    let err_banner = if let Some(e) = flash_err {
        format!(r#"<div class="flash-error">{}</div>"#, html_escape(e))
    } else {
        String::new()
    };

    let jira_badge = if let Some(jl) = jira_link {
        format!(
            r#"<a href="{}" target="_blank" class="badge badge-jira">Jira: {} &nearr;</a>"#,
            html_escape(&jl.jira_url),
            html_escape(&jl.jira_key)
        )
    } else {
        String::new()
    };

    let mut cf_rows_html = String::new();
    for cfv in cf_values {
        let is_multi = matches!(
            crate::models::CustomFieldType::from_i32(cfv.field_type),
            Some(crate::models::CustomFieldType::Checkbox)
                | Some(crate::models::CustomFieldType::Multilist)
        );
        let display_value = if is_multi && cfv.value.contains('|') {
            cfv.value.replace('|', ", ")
        } else {
            cfv.value.clone()
        };
        cf_rows_html.push_str(&format!(
            r#"<tr>
                <th class="category">{}</th>
                <td class="input-col" colspan="5">{}</td>
            </tr>"#,
            html_escape(&cfv.field_name),
            html_escape(&display_value)
        ));
    }

    let view_state_str = ViewState::from_i32(bug.view_state)
        .map(|v| v.as_str())
        .unwrap_or("public");

    let sticky_badge = if bug.sticky == 1 {
        r#" <span class="badge badge-sticky">[Sticky]</span>"#
    } else {
        ""
    };

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let due_date_html = if bug.due_date > 0 {
        let d = format_date(bug.due_date);
        let overdue = if bug.status < 80 && bug.due_date < now {
            if crate::views::locale::language() == "vi" {
                r#" <span class="badge badge-danger badge-overdue">Quá hạn</span>"#
            } else {
                r#" <span class="badge badge-danger badge-overdue">Overdue</span>"#
            }
        } else {
            ""
        };
        format!("{}{}", html_escape(&d), overdue)
    } else {
        "-".to_string()
    };
    let build_str = if bug.build.trim().is_empty() {
        "-".to_string()
    } else {
        html_escape(&bug.build)
    };

    let status_badge = render_status_badge(bug.status, status_label(bug.status));
    let priority_html = format!(
        "{}{}",
        priority_icon_html(bug.priority),
        html_escape(priority_label(bug.priority))
    );

    let mut jump_toolbar = String::new();
    if eff >= crate::models::ACCESS_DEVELOPER {
        jump_toolbar.push_str(&format!(
            r#"<a class="btn btn-white btn-round btn-sm" href="/bug_reminder_page/{}"><i class="fa fa-bell" aria-hidden="true"></i> {i18n_send_a_reminder}</a>"#,
            bug.id
        ,
        i18n_send_a_reminder = crate::views::locale::tr("Send a Reminder"),
));
    }
    jump_toolbar.push_str(&format!(
        r##"<a class="btn btn-white btn-round btn-sm" href="#bugnotes"><i class="fa fa-comments" aria-hidden="true"></i> {notes_jump}</a>
        <a class="btn btn-white btn-round btn-sm" href="#history"><i class="fa fa-history" aria-hidden="true"></i> {history_jump}</a>"##,notes_jump=crate::views::locale::tr("Jump to Notes"),history_jump=crate::views::locale::tr("Jump to History")),
    );

    let details_body = format!(
        r#"<div class="table-responsive">
            <table class="form-table form-table-left bug-view-table mb-0">
                <thead>
                    <tr class="bug-header">
                        <th class="category">ID</th>
                        <th class="category">{i18n_project}</th>
                        <th class="category">{i18n_category}</th>
                        <th class="category">{i18n_view_status}</th>
                        <th class="category">{i18n_date_submitted}</th>
                        <th class="category">{i18n_last_update}</th>
                    </tr>
                </thead>
                <tbody>
                    <tr>
                        <td>{:07}{}{}</td>
                        <td>{}</td>
                        <td>{}</td>
                        <td>{}</td>
                        <td>{}</td>
                        <td>{}</td>
                    </tr>
                    <tr class="spacer-row"><td colspan="6"></td></tr>
                    <tr>
                        <th class="category">{i18n_reporter}</th>
                        <td class="input-col">{}</td>
                        <th class="category">{i18n_assigned_to}</th>
                        <td class="input-col">{}</td>
                        <th class="category">{i18n_due_date}</th>
                        <td class="input-col">{}</td>
                    </tr>
                    <tr>
                        <th class="category">{i18n_priority}</th>
                        <td class="input-col">{}</td>
                        <th class="category">{i18n_severity}</th>
                        <td class="input-col">{}</td>
                        <th class="category">{i18n_reproducibility}</th>
                        <td class="input-col">{}</td>
                    </tr>
                    <tr>
                        <th class="category">{i18n_status}</th>
                        <td class="input-col">{}</td>
                        <th class="category">{i18n_resolution}</th>
                        <td class="input-col" colspan="3">{}</td>
                    </tr>
                    <tr>
                        <th class="category">{i18n_platform}</th>
                        <td class="input-col">{}</td>
                        <th class="category">{i18n_os}</th>
                        <td class="input-col">{}</td>
                        <th class="category">{i18n_os_version}</th>
                        <td class="input-col">{}</td>
                    </tr>
                    <tr>
                        <th class="category">{i18n_product_version}</th>
                        <td class="input-col">{}</td>
                        <th class="category">{i18n_target_version}</th>
                        <td class="input-col">{}</td>
                        <th class="category">{i18n_fixed_in_version}</th>
                        <td class="input-col">{}</td>
                    </tr>
                    <tr>
                        <th class="category">{i18n_product_build}</th>
                        <td class="input-col" colspan="5">{}</td>
                    </tr>
                    <tr class="spacer-row"><td colspan="6"></td></tr>
                    <tr>
                        <th class="category">{i18n_summary}</th>
                        <td class="input-col" colspan="5"><strong>{:07}: {}</strong>{}</td>
                    </tr>
                    <tr>
                        <th class="category">{i18n_description}</th>
                        <td class="input-col" colspan="5">{}</td>
                    </tr>
                    <tr>
                        <th class="category">{i18n_steps_to_reproduce}</th>
                        <td class="input-col" colspan="5">{}</td>
                    </tr>
                    <tr>
                        <th class="category">{i18n_additional_information}</th>
                        <td class="input-col" colspan="5">{}</td>
                    </tr>
                    <tr>
                        <th class="category">{i18n_tags}</th>
                        <td class="input-col" colspan="5">{}</td>
                    </tr>
                    {}
                </tbody>
            </table>
        </div>"#,
        bug.id,
        jira_badge,
        sticky_badge,
        html_escape(proj_name),
        html_escape(cat_name),
        html_escape(crate::views::locale::tr(view_state_str)),
        format_timestamp(bug.date_submitted),
        format_timestamp(bug.last_updated),
        html_escape(reporter_name),
        html_escape(handler_name),
        due_date_html,
        priority_html,
        html_escape(severity_label(bug.severity)),
        html_escape(reproducibility_label(bug.reproducibility)),
        status_badge,
        html_escape(resolution_label(bug.resolution)),
        html_escape(&bug.platform),
        html_escape(&bug.os),
        html_escape(&bug.os_build),
        html_escape(&bug.version),
        html_escape(&bug.target_version),
        html_escape(&bug.fixed_in_version),
        build_str,
        bug.id,
        html_escape(&bug.summary),
        sticky_badge,
        render_formatted_block(&full.description, format_ctx),
        render_formatted_block(&full.steps_to_reproduce, format_ctx),
        render_formatted_block(&full.additional_information, format_ctx),
        tags_html,
        cf_rows_html,
        i18n_project = crate::views::locale::tr("Project"),
        i18n_category = crate::views::locale::tr("Category"),
        i18n_view_status = crate::views::locale::tr("View Status"),
        i18n_date_submitted = crate::views::locale::tr("Date Submitted"),
        i18n_last_update = crate::views::locale::tr("Last Update"),
        i18n_reporter = crate::views::locale::tr("Reporter"),
        i18n_assigned_to = crate::views::locale::tr("Assigned To"),
        i18n_due_date = crate::views::locale::tr("Due Date"),
        i18n_priority = crate::views::locale::tr("Priority"),
        i18n_severity = crate::views::locale::tr("Severity"),
        i18n_reproducibility = crate::views::locale::tr("Reproducibility"),
        i18n_status = crate::views::locale::tr("Status"),
        i18n_resolution = crate::views::locale::tr("Resolution"),
        i18n_platform = crate::views::locale::tr("Platform"),
        i18n_os = crate::views::locale::tr("OS"),
        i18n_os_version = crate::views::locale::tr("OS Version"),
        i18n_product_version = crate::views::locale::tr("Product Version"),
        i18n_target_version = crate::views::locale::tr("Target Version"),
        i18n_fixed_in_version = crate::views::locale::tr("Fixed in Version"),
        i18n_product_build = crate::views::locale::tr("Product Build"),
        i18n_summary = crate::views::locale::tr("Issue Summary"),
        i18n_description = crate::views::locale::tr("Description"),
        i18n_steps_to_reproduce = crate::views::locale::tr("Steps To Reproduce"),
        i18n_additional_information = crate::views::locale::tr("Additional Information"),
        i18n_tags = crate::views::locale::tr("Tags"),
    );

    let details_box = render_collapsible_widget_box(
        "view_bug_details",
        None,
        "fa-bars",
        &format!(
            "{} [#{:07}]",
            crate::views::locale::tr("View Issue Details"),
            bug.id
        ),
        &jump_toolbar,
        &details_body,
        Some(actions_html),
    );

    let files_box = render_collapsible_widget_box(
        "attachments",
        Some("attachments"),
        "fa-paperclip",
        "Attached Files",
        "",
        &format!(
            r#"<div class="table-responsive">{}{}</div>"#,
            files_html, upload_form_html
        ),
        None,
    );

    let rels_box = render_collapsible_widget_box(
        "relationships",
        Some("relationships"),
        "fa-sitemap",
        "Relationships",
        "",
        &format!(
            r#"<div class="table-responsive">{}{}</div>"#,
            rels_html, rel_form_html
        ),
        None,
    );

    let monitors_box = if !monitors_html.is_empty() || !monitor_form_html.is_empty() {
        render_collapsible_widget_box(
            "monitors",
            Some("monitors"),
            "fa-users",
            "Users Monitoring This Issue",
            "",
            &format!("{}{}", monitors_html, monitor_form_html),
            None,
        )
    } else {
        String::new()
    };

    let notes_box = render_collapsible_widget_box(
        "bugnotes",
        Some("bugnotes"),
        "fa-comments",
        "Activities / Bugnotes",
        "",
        notes_html,
        None,
    );

    let add_note_box = if !note_form_html.trim().is_empty() {
        render_collapsible_widget_box(
            "bugnote_add",
            Some("addbugnote"),
            "fa-comment",
            "Add Note",
            "",
            note_form_html,
            None,
        )
    } else {
        String::new()
    };

    let history_box = render_collapsible_widget_box(
        "history",
        Some("history"),
        "fa-history",
        "Issue History",
        "",
        &format!(r#"<div class="table-responsive">{}</div>"#, history_html),
        None,
    );

    let content = format!(
        r#"{}
        {}
        {}
        {}
        {}
        {}
        {}
        {}
        {}"#,
        err_banner,
        details_box,
        files_box,
        rels_box,
        monitors_box,
        jira_section_html,
        notes_box,
        add_note_box,
        history_box
    );

    render_layout(
        &format!("{} #{:07}", crate::views::locale::tr("Issue"), bug.id),
        ctx,
        flash_msg,
        &content,
    )
}

fn render_version_select_options(
    versions: &[ProjectVersion],
    current_value: &str,
    unreleased_only: bool,
) -> String {
    let none_label = crate::views::locale::tr("(none)");
    let mut out = format!(
        r#"<option value="" {}>{none_label}</option>"#,
        if current_value.is_empty() {
            "selected"
        } else {
            ""
        }
    );
    let mut found_current = current_value.is_empty();
    for v in versions {
        let is_current = v.version == current_value;
        if !is_current && (v.obsolete != 0 || (unreleased_only && v.released != 0)) {
            continue;
        }
        let sel = if is_current {
            found_current = true;
            "selected"
        } else {
            ""
        };
        let escaped = html_escape(&v.version);
        out.push_str(&format!(
            r#"<option value="{0}" {1}>{0}</option>"#,
            escaped, sel
        ));
    }
    if !found_current {
        let escaped = html_escape(current_value);
        out.push_str(&format!(
            r#"<option value="{0}" selected>{0}</option>"#,
            escaped
        ));
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_update_bug_page(
    ctx: &AuthContext,
    full: &BugFull,
    cat_opts: &str,
    custom_fields: &[CustomField],
    cf_values: &[CustomFieldValue],
    effective_access: i32,
    versions: &[ProjectVersion],
    categories: &[Category],
) -> Html<String> {
    let bug = &full.bug;
    let mut val_map = HashMap::new();
    for v in cf_values {
        val_map.insert(v.field_id, v.value.clone());
    }
    let cf_rows_html = crate::views::custom_fields::render_custom_fields_form_rows(
        custom_fields,
        &val_map,
        effective_access,
        crate::views::custom_fields::CustomFieldFormMode::Update,
        versions,
        categories,
    );
    let product_ver_opts = render_version_select_options(versions, &bug.version, false);
    let fixed_ver_opts = render_version_select_options(versions, &bug.fixed_in_version, false);
    let target_ver_opts = render_version_select_options(versions, &bug.target_version, true);

    let required_caption = crate::views::locale::tr("* required");
    let update_caption = crate::views::locale::tr("Update Issue");
    let content = format!(
        r#"<form method="POST" action="/update_bug/{}">
            <input type="hidden" name="last_updated" value="{}">
            <div class="widget-box widget-color-blue2">
                <div class="widget-header widget-header-small">
                    <h4 class="widget-title lighter">
                        <i class="ace-icon fa fa-pencil" aria-hidden="true"></i>
                        {update_caption} #{:07}
                    </h4>
                    <div class="widget-toolbar">
                        <a class="btn btn-white btn-round btn-sm" href="/view_bug_page/{}"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back_to_issue}</a>
                    </div>
                </div>
                <div class="widget-body">
                    <div class="widget-main no-padding">
                        <div class="table-responsive">
                            <table class="form-table form-table-left">
                                <tr>
                                    <th class="category"><label for="category_id">{i18n_category}</label></th>
                                    <td class="input-col"><select id="category_id" name="category_id">{}</select></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="priority">{i18n_priority}</label></th>
                                    <td class="input-col">
                                        <select id="priority" name="priority">
                                            <option value="10" {}>{i18n_none}</option>
                                            <option value="20" {}>{i18n_low}</option>
                                            <option value="30" {}>{i18n_normal}</option>
                                            <option value="40" {}>{i18n_high}</option>
                                            <option value="50" {}>{i18n_urgent}</option>
                                            <option value="60" {}>{i18n_immediate}</option>
                                        </select>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="severity">{i18n_severity}</label></th>
                                    <td class="input-col">
                                        <select id="severity" name="severity">
                                            <option value="10" {}>{i18n_feature}</option>
                                            <option value="20" {}>{i18n_trivial}</option>
                                            <option value="30" {}>{i18n_text}</option>
                                            <option value="40" {}>{i18n_tweak}</option>
                                            <option value="50" {}>{i18n_minor}</option>
                                            <option value="60" {}>{i18n_major}</option>
                                            <option value="70" {}>{i18n_crash}</option>
                                            <option value="80" {}>{i18n_block}</option>
                                        </select>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="reproducibility">{i18n_reproducibility}</label></th>
                                    <td class="input-col">
                                        <select id="reproducibility" name="reproducibility">
                                            <option value="10" {}>{i18n_always}</option>
                                            <option value="30" {}>{i18n_sometimes}</option>
                                            <option value="50" {}>{i18n_random}</option>
                                            <option value="70" {}>{i18n_have_not_tried}</option>
                                            <option value="90" {}>{i18n_unable_to_reproduce}</option>
                                            <option value="100" {}>{i18n_n_a}</option>
                                        </select>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="version">{i18n_product_version}</label></th>
                                    <td class="input-col"><select id="version" name="version">{}</select></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="fixed_in_version">{i18n_fixed_in_version}</label></th>
                                    <td class="input-col"><select id="fixed_in_version" name="fixed_in_version">{}</select></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="target_version">{i18n_target_version}</label></th>
                                    <td class="input-col"><select id="target_version" name="target_version">{}</select></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="platform">{i18n_platform}</label></th>
                                    <td class="input-col"><input type="text" id="platform" name="platform" value="{}"></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="os">{i18n_os}</label></th>
                                    <td class="input-col"><input type="text" id="os" name="os" value="{}"></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="os_build">{i18n_os_version}</label></th>
                                    <td class="input-col"><input type="text" id="os_build" name="os_build" value="{}"></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="build">{i18n_product_build}</label></th>
                                    <td class="input-col"><input type="text" id="build" name="build" value="{}"></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="due_date">{i18n_due_date}</label></th>
                                    <td class="input-col"><input type="date" id="due_date" name="due_date" value="{}"></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="view_state">{i18n_view_status}</label></th>
                                    <td class="input-col">
                                        <select id="view_state" name="view_state">
                                            <option value="10" {}>{i18n_public}</option>
                                            <option value="50" {}>{i18n_private}</option>
                                        </select>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category"><span class="required">*</span> <label for="summary">{i18n_summary}</label></th>
                                    <td class="input-col"><input type="text" id="summary" name="summary" value="{}" required></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="description">{i18n_description}</label></th>
                                    <td class="input-col"><textarea id="description" name="description" rows="6">{}</textarea></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="steps_to_reproduce">{i18n_steps_to_reproduce}</label></th>
                                    <td class="input-col"><textarea id="steps_to_reproduce" name="steps_to_reproduce" rows="4">{}</textarea></td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="additional_information">{i18n_additional_information}</label></th>
                                    <td class="input-col"><textarea id="additional_information" name="additional_information" rows="4">{}</textarea></td>
                                </tr>
                                {}
                            </table>
                        </div>
                    </div>
                    <div class="widget-toolbox toolbox-split">
                        <div class="flex gap-2 items-center">
                            <button type="submit" class="btn btn-primary btn-white btn-round"><i class="fa fa-check" aria-hidden="true"></i> {i18n_update_information}</button>
                            <a href="/view_bug_page/{}" class="btn btn-white btn-round">{i18n_back_to_issue}</a>
                        </div>
                        <span class="required">{required_caption}</span>
                    </div>
                </div>
            </div>
        </form>"#,
        bug.id,
        bug.last_updated,
        bug.id,
        bug.id,
        cat_opts,
        if bug.priority == 10 { "selected" } else { "" },
        if bug.priority == 20 { "selected" } else { "" },
        if bug.priority == 30 { "selected" } else { "" },
        if bug.priority == 40 { "selected" } else { "" },
        if bug.priority == 50 { "selected" } else { "" },
        if bug.priority == 60 { "selected" } else { "" },
        if bug.severity == 10 { "selected" } else { "" },
        if bug.severity == 20 { "selected" } else { "" },
        if bug.severity == 30 { "selected" } else { "" },
        if bug.severity == 40 { "selected" } else { "" },
        if bug.severity == 50 { "selected" } else { "" },
        if bug.severity == 60 { "selected" } else { "" },
        if bug.severity == 70 { "selected" } else { "" },
        if bug.severity == 80 { "selected" } else { "" },
        if bug.reproducibility == 10 {
            "selected"
        } else {
            ""
        },
        if bug.reproducibility == 30 {
            "selected"
        } else {
            ""
        },
        if bug.reproducibility == 50 {
            "selected"
        } else {
            ""
        },
        if bug.reproducibility == 70 {
            "selected"
        } else {
            ""
        },
        if bug.reproducibility == 90 {
            "selected"
        } else {
            ""
        },
        if bug.reproducibility == 100 {
            "selected"
        } else {
            ""
        },
        product_ver_opts,
        fixed_ver_opts,
        target_ver_opts,
        html_escape(&bug.platform),
        html_escape(&bug.os),
        html_escape(&bug.os_build),
        html_escape(&bug.build),
        html_escape(&format_date(bug.due_date)),
        if bug.view_state == 10 { "selected" } else { "" },
        if bug.view_state == 50 { "selected" } else { "" },
        html_escape(&bug.summary),
        html_escape(&full.description),
        html_escape(&full.steps_to_reproduce),
        html_escape(&full.additional_information),
        cf_rows_html,
        bug.id,
        i18n_back_to_issue = crate::views::locale::tr("Back To Issue"),
        i18n_category = crate::views::locale::tr("Category"),
        i18n_priority = crate::views::locale::tr("Priority"),
        i18n_none = crate::views::locale::tr("none"),
        i18n_low = crate::views::locale::tr("low"),
        i18n_normal = crate::views::locale::tr("normal"),
        i18n_high = crate::views::locale::tr("high"),
        i18n_urgent = crate::views::locale::tr("urgent"),
        i18n_immediate = crate::views::locale::tr("immediate"),
        i18n_severity = crate::views::locale::tr("Severity"),
        i18n_feature = crate::views::locale::tr("feature"),
        i18n_trivial = crate::views::locale::tr("trivial"),
        i18n_text = crate::views::locale::tr("text"),
        i18n_tweak = crate::views::locale::tr("tweak"),
        i18n_minor = crate::views::locale::tr("minor"),
        i18n_major = crate::views::locale::tr("major"),
        i18n_crash = crate::views::locale::tr("crash"),
        i18n_block = crate::views::locale::tr("block"),
        i18n_reproducibility = crate::views::locale::tr("Reproducibility"),
        i18n_always = crate::views::locale::tr("always"),
        i18n_sometimes = crate::views::locale::tr("sometimes"),
        i18n_random = crate::views::locale::tr("random"),
        i18n_have_not_tried = crate::views::locale::tr("have not tried"),
        i18n_unable_to_reproduce = crate::views::locale::tr("unable to reproduce"),
        i18n_n_a = crate::views::locale::tr("N/A"),
        i18n_product_version = crate::views::locale::tr("Product Version"),
        i18n_fixed_in_version = crate::views::locale::tr("Fixed in Version"),
        i18n_target_version = crate::views::locale::tr("Target Version"),
        i18n_platform = crate::views::locale::tr("Platform"),
        i18n_os = crate::views::locale::tr("OS"),
        i18n_os_version = crate::views::locale::tr("OS Version"),
        i18n_product_build = crate::views::locale::tr("Product Build"),
        i18n_due_date = crate::views::locale::tr("Due Date"),
        i18n_view_status = crate::views::locale::tr("View Status"),
        i18n_public = crate::views::locale::tr("public"),
        i18n_private = crate::views::locale::tr("private"),
        i18n_summary = crate::views::locale::tr("Issue Summary"),
        i18n_description = crate::views::locale::tr("Description"),
        i18n_steps_to_reproduce = crate::views::locale::tr("Steps To Reproduce"),
        i18n_additional_information = crate::views::locale::tr("Additional Information"),
        i18n_update_information = crate::views::locale::tr("Update Information"),
    );

    render_layout(
        &format!(
            "{} #{:07}",
            crate::views::locale::tr("Update Issue"),
            bug.id
        ),
        ctx,
        None,
        &content,
    )
}

pub fn render_bug_tags_html(
    bug_id: i64,
    bug_tags: &[BugTag],
    eff: i32,
    current_user_id: i64,
) -> String {
    let mut tags_html = String::new();
    if bug_tags.is_empty() {
        tags_html.push_str("<span>No tags attached.</span>");
    } else {
        for bt in bug_tags {
            let can_detach = eff >= 55 || (eff >= 25 && bt.user_id == current_user_id);
            let detach_form = if can_detach {
                format!(
                    r#" <form method="POST" action="/bug_tag_detach/{}/{}" class="inline-form"><button type="submit" class="btn btn-danger btn-sm">x</button></form>"#,
                    bug_id, bt.tag_id
                )
            } else {
                String::new()
            };
            tags_html.push_str(&format!(
                r#"<span class="badge badge-success badge-tag"><a href="/view_all_bug_page?tag_id={}">{}</a>{}</span>"#,
                bt.tag_id,
                html_escape(&bt.tag_name),
                detach_form
            ));
        }
    }
    if eff >= 25 {
        tags_html.push_str(&format!(
            r#"<form method="POST" action="/bug_tag_attach/{}" class="inline-flex-row mt-8">
                <input type="text" name="tag_string" placeholder="Attach tags (comma-separated)" class="input-w-240">
                <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-tag" aria-hidden="true"></i> {i18n_attach_tags}</button>
            </form>"#,
            bug_id
        ,
        i18n_attach_tags = crate::views::locale::tr("Attach Tags"),
));
    }
    tags_html
}

pub fn render_bug_files_html(files_with_previews: &[(&BugFile, String)], eff: i32) -> String {
    if files_with_previews.is_empty() {
        return "<p>No attachments.</p>".to_string();
    }
    let mut files_html = String::from(if crate::views::locale::language() == "vi" {
        r#"<table class="data-table"><thead><tr><th>Tên tệp</th><th>Kích thước</th><th>Loại</th><th>Thao tác</th></tr></thead><tbody>"#
    } else {
        r#"<table class="data-table"><thead><tr><th>Filename</th><th>Size</th><th>Type</th><th>Actions</th></tr></thead><tbody>"#
    });
    for (f, preview_html) in files_with_previews {
        let del_btn = if eff >= 70 {
            format!(
                r#"<form method="POST" action="/bug_file_delete/{}" class="inline-form"><button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_delete}</button></form>"#,
                f.id,
                i18n_delete = crate::views::locale::tr("Delete"),
            )
        } else {
            String::new()
        };
        files_html.push_str(&format!(
            r#"<tr>
                    <td>
                        <a href="/file/bug/{}/{}">{}</a>
                        {}
                    </td>
                    <td>{} bytes</td>
                    <td>{}</td>
                    <td>{}</td>
                </tr>"#,
            f.id,
            html_escape(&f.filename),
            html_escape(&f.filename),
            preview_html,
            f.filesize,
            html_escape(&f.file_type),
            del_btn
        ));
    }
    files_html.push_str("</tbody></table>");
    files_html
}

pub fn render_bug_relationships_html(rels: &[BugRelationship], eff: i32) -> String {
    if rels.is_empty() {
        return format!("<p>{}</p>", crate::views::locale::tr("No relationships."));
    }
    let mut rels_html = String::from(if crate::views::locale::language() == "vi" {
        r#"<table class="data-table"><thead><tr><th>Quan hệ</th><th>Vấn đề đích</th><th>Thao tác</th></tr></thead><tbody>"#
    } else {
        r#"<table class="data-table"><thead><tr><th>Relationship</th><th>Target Issue</th><th>Actions</th></tr></thead><tbody>"#
    });
    for r in rels {
        let del_btn = if eff >= 55 {
            format!(
                r#"<form method="POST" action="/bug_relationship_delete/{}" class="inline-form"><button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_delete}</button></form>"#,
                r.id,
                i18n_delete = crate::views::locale::tr("Delete"),
            )
        } else {
            String::new()
        };
        rels_html.push_str(&format!(
            r#"<tr>
                    <td>{}</td>
                    <td><a href="/view_bug_page/{}">{:07}</a></td>
                    <td>{}</td>
                </tr>"#,
            html_escape(relationship_label(r.relationship_type)),
            r.destination_bug_id,
            r.destination_bug_id,
            del_btn
        ));
    }
    rels_html.push_str("</tbody></table>");
    rels_html
}

pub fn render_bug_relationship_add_form(bug_id: i64, eff: i32) -> String {
    if eff < 55 {
        return String::new();
    }
    format!(
        r#"<form method="POST" action="/bug_relationship_add/{}" class="inline-flex-row mt-10">
                <select name="relationship_type" class="select-auto">
                    <option value="0">{i18n_related_to}</option>
                    <option value="1">{i18n_duplicate_of}</option>
                    <option value="2">{i18n_has_duplicate}</option>
                    <option value="3">{i18n_blocks}</option>
                    <option value="4">{i18n_blocked_by}</option>
                    <option value="5">{i18n_parent_of}</option>
                    <option value="6">{i18n_child_of}</option>
                </select>
                <input type="text" name="dest_bug_id" placeholder="Target Bug ID" class="input-w-140" required>
                <button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa fa-plus" aria-hidden="true"></i> {i18n_add_relationship}</button>
            </form>"#,
        bug_id,
        i18n_related_to = crate::views::locale::tr("related to"),
        i18n_duplicate_of = crate::views::locale::tr("duplicate of"),
        i18n_has_duplicate = crate::views::locale::tr("has duplicate"),
        i18n_blocks = crate::views::locale::tr("blocks"),
        i18n_blocked_by = crate::views::locale::tr("blocked by"),
        i18n_parent_of = crate::views::locale::tr("parent of"),
        i18n_child_of = crate::views::locale::tr("child of"),
        i18n_add_relationship = crate::views::locale::tr("Add Relationship"),
    )
}

pub fn render_bugnotes_section_html(
    notes: &[Bugnote],
    users_map: &HashMap<i64, String>,
    users_access_map: &HashMap<i64, i32>,
    eff: i32,
    current_user_id: i64,
    format_ctx: &crate::views::formatting::FormatContext,
) -> String {
    let total_time_minutes: i32 = notes.iter().map(|n| n.time_tracking.max(0)).sum();
    let mut html = if total_time_minutes > 0 {
        format!(
            r#"<p class="mb-8"><strong>{i18n_total_time_spent}</strong> {:02}:{:02} ({} mins)</p>"#,
            total_time_minutes / 60,
            total_time_minutes % 60,
            total_time_minutes,
            i18n_total_time_spent = crate::views::locale::tr("Total Time Spent:"),
        )
    } else {
        String::new()
    };
    html.push_str(&render_bugnotes_cards(
        notes,
        users_map,
        users_access_map,
        eff,
        current_user_id,
        format_ctx,
    ));
    html
}

pub fn render_bugnotes_cards(
    notes: &[Bugnote],
    users_map: &HashMap<i64, String>,
    users_access_map: &HashMap<i64, i32>,
    eff: i32,
    current_user_id: i64,
    format_ctx: &crate::views::formatting::FormatContext,
) -> String {
    if notes.is_empty() {
        return "<p>No notes attached to this issue.</p>".to_string();
    }
    let mut html =
        String::from(r#"<div class="table-responsive"><table class="bugnote-timeline"><tbody>"#);
    for n in notes {
        let author = users_map
            .get(&n.reporter_id)
            .cloned()
            .unwrap_or_else(|| format!("user#{}", n.reporter_id));
        let access_badge = users_access_map
            .get(&n.reporter_id)
            .and_then(|&lvl| crate::models::AccessLevel::label_for_level(lvl))
            .map(|lbl| format!(r#" <span class="badge badge-info">{}</span>"#, lbl))
            .unwrap_or_default();

        let private_class = if n.view_state == 50 {
            " bugnote-private"
        } else {
            ""
        };
        let private_badge = if n.view_state == 50 {
            if crate::views::locale::language() == "vi" {
                r#" <span class="badge badge-warning"><i class="fa fa-lock" aria-hidden="true"></i> riêng tư</span>"#
            } else {
                r#" <span class="badge badge-warning"><i class="fa fa-lock" aria-hidden="true"></i> private</span>"#
            }
        } else {
            ""
        };
        let time_badge = if n.time_tracking > 0 {
            format!(
                r#" <span class="badge badge-info"><i class="fa fa-clock-o" aria-hidden="true"></i> {:02}:{:02}</span>"#,
                n.time_tracking / 60,
                n.time_tracking % 60
            )
        } else {
            String::new()
        };

        let can_edit_note = eff >= 70 || (eff >= 25 && n.reporter_id == current_user_id);
        let can_del_note = can_edit_note;
        let can_toggle_vs = eff >= 55;

        let mut actions = Vec::new();

        if can_edit_note {
            actions.push(format!(
                r#"<a href="/bugnote_edit_page/{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-pencil" aria-hidden="true"></i> {i18n_edit}</a>"#,
                n.id
            ,
        i18n_edit = crate::views::locale::tr("Edit"),
));
        }

        if can_toggle_vs {
            let (btn_label, next_vs, lock_icon) = if n.view_state == 50 {
                ("Make Public", 10, "fa-unlock")
            } else {
                ("Make Private", 50, "fa-lock")
            };
            actions.push(format!(
                r#"<form method="POST" action="/bugnote_set_view_state/{}" class="inline-form"><input type="hidden" name="view_state" value="{}"><button type="submit" class="btn btn-white btn-round btn-sm"><i class="fa {}" aria-hidden="true"></i> {}</button></form>"#,
                n.id, next_vs, lock_icon, crate::views::locale::tr(btn_label)
            ));
        }

        actions.push(format!(
            r#"<a href="/bug_revision_view_page/{}?bugnote_id={}" class="btn btn-white btn-round btn-sm"><i class="fa fa-history" aria-hidden="true"></i> {i18n_revisions}</a>"#,
            n.bug_id, n.id
        ,
        i18n_revisions = crate::views::locale::tr("Revisions"),
));

        if can_del_note {
            actions.push(format!(
                r#"<form method="POST" action="/bugnote_delete/{}" class="inline-form" data-confirm="Delete this note?"><button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_delete}</button></form>"#,
                n.id
            ,
        i18n_delete = crate::views::locale::tr("Delete"),
));
        }

        let actions_html = actions.join(" ");
        let reminder_badge = render_reminder_badge(n.note_type);
        let formatted_note = render_formatted_block(&n.note, format_ctx);

        html.push_str(&format!(
            r#"<tr id="c{nid}" class="bugnote-card{priv_cls}">
                <td class="bugnote-meta">
                    <div class="bugnote-meta-header">
                        <span class="bugnote-avatar"><i class="fa fa-user" aria-hidden="true"></i></span>
                        <strong>{author}</strong>{access_badge}
                    </div>
                    <div class="bugnote-meta-time">
                        <i class="fa fa-clock-o" aria-hidden="true"></i> {ts}
                    </div>
                    <div class="bugnote-meta-links">
                        <a rel="bookmark" href="/view_bug_page/{bid}#c{nid}" title="Direct link to note">
                            <i class="fa fa-link" aria-hidden="true"></i> ~{nid:07}
                        </a>
                        {reminder_badge}{private_badge}{time_badge}
                    </div>
                    <div class="bugnote-actions">
                        {actions}
                    </div>
                </td>
                <td class="bugnote-content">
                    {body}
                </td>
            </tr>"#,
            nid = n.id,
            bid = n.bug_id,
            priv_cls = private_class,
            author = html_escape(&author),
            access_badge = access_badge,
            ts = format_timestamp(n.date_submitted),
            reminder_badge = reminder_badge,
            private_badge = private_badge,
            time_badge = time_badge,
            actions = actions_html,
            body = formatted_note
        ));
    }
    html.push_str("</tbody></table></div>");
    html
}

pub fn render_bugnote_edit_page(
    ctx: &AuthContext,
    bug: &Bug,
    note: &Bugnote,
    flash_err: Option<&str>,
) -> Html<String> {
    let banner = if let Some(e) = flash_err {
        format!(r#"<div class="flash-error">{}</div>"#, html_escape(e))
    } else {
        String::new()
    };

    let content = format!(
        r#"{}
        <form method="POST" action="/bugnote_update/{}">
            <div class="widget-box widget-color-blue2">
                <div class="widget-header widget-header-small">
                    <h4 class="widget-title lighter">
                        <i class="ace-icon fa fa-pencil" aria-hidden="true"></i>
                        Edit Bugnote #{:07} (Issue #{:07})
                    </h4>
                    <div class="widget-toolbar">
                        <a class="btn btn-white btn-round btn-sm" href="/view_bug_page/{}"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back_to_issue}</a>
                    </div>
                </div>
                <div class="widget-body">
                    <div class="widget-main no-padding">
                        <div class="table-responsive">
                            <table class="form-table form-table-left">
                                <tr>
                                    <th class="category"><span class="required">*</span> <label for="note">{i18n_bugnote}</label></th>
                                    <td class="input-col"><textarea id="note" name="note" rows="8" class="w-full" required>{}</textarea></td>
                                </tr>
                            </table>
                        </div>
                    </div>
                    <div class="widget-toolbox flex gap-2 items-center">
                        <button type="submit" class="btn btn-primary btn-white btn-round"><i class="fa fa-check" aria-hidden="true"></i> {i18n_update_information}</button>
                        <a href="/view_bug_page/{}" class="btn btn-white btn-round">{i18n_cancel}</a>
                    </div>
                </div>
            </div>
        </form>"#,
        banner,
        note.id,
        note.id,
        bug.id,
        bug.id,
        html_escape(&note.note),
        bug.id,
        i18n_back_to_issue = crate::views::locale::tr("Back To Issue"),
        i18n_bugnote = crate::views::locale::tr("Bugnote"),
        i18n_update_information = crate::views::locale::tr("Update Information"),
        i18n_cancel = crate::views::locale::tr("Cancel"),
    );

    render_layout(
        &format!("Edit Bugnote #{:07}", note.id),
        ctx,
        None,
        &content,
    )
}

pub fn render_bug_reminder_page(
    ctx: &AuthContext,
    bug: &Bug,
    eligible_users: &[User],
    flash_err: Option<&str>,
    flash_msg: Option<&str>,
) -> Html<String> {
    let err_banner = flash_err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let mut user_options = String::new();
    for u in eligible_users {
        let display = if !u.realname.trim().is_empty() {
            format!("{} ({})", u.username, u.realname)
        } else {
            u.username.clone()
        };
        user_options.push_str(&format!(
            r#"<option value="{}">{}</option>"#,
            u.id,
            html_escape(&display)
        ));
    }

    let content = format!(
        r#"{}
        <form method="POST" action="/bug_reminder/{}">
            <div class="widget-box widget-color-blue2">
                <div class="widget-header widget-header-small">
                    <h4 class="widget-title lighter">
                        <i class="ace-icon fa fa-bell" aria-hidden="true"></i>
                        Send a Reminder for Issue #{:07}: {}
                    </h4>
                    <div class="widget-toolbar">
                        <a class="btn btn-white btn-round btn-sm" href="/view_bug_page/{}"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back_to_issue}</a>
                    </div>
                </div>
                <div class="widget-body">
                    <div class="widget-main no-padding">
                        <div class="table-responsive">
                            <table class="form-table form-table-left">
                                <tr>
                                    <th class="category"><span class="required">*</span> <label for="to">{i18n_recipient_s}</label></th>
                                    <td class="input-col">
                                        <select id="to" name="to" multiple size="8" class="min-w-[280px] w-full" required>
                                            {}
                                        </select>
                                        <span class="text-[11px] text-[#666] block mt-1">{i18n_hold_ctrl_cmd_to_select_multiple_re}</span>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category"><span class="required">*</span> <label for="body">{i18n_reminder_message}</label></th>
                                    <td class="input-col">
                                        <textarea id="body" name="body" rows="6" class="w-full" required placeholder="Enter reminder message here..."></textarea>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category">{i18n_store_as_note}</th>
                                    <td class="input-col">
                                        <label class="inline-label">
                                            <input type="hidden" name="store_as_note" value="0">
                                            <input type="checkbox" name="store_as_note" value="1" checked>
                                            <span>{i18n_store_reminder_as_an_issue_note}</span>
                                        </label>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category"><label for="view_state">{i18n_view_status}</label></th>
                                    <td class="input-col">
                                        <select id="view_state" name="view_state" class="!w-auto">
                                            <option value="10" selected>{i18n_public}</option>
                                            <option value="50">{i18n_private}</option>
                                        </select>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category">{i18n_add_to_monitors}</th>
                                    <td class="input-col">
                                        <label class="inline-label">
                                            <input type="hidden" name="add_monitors" value="0">
                                            <input type="checkbox" name="add_monitors" value="1" checked>
                                            <span>{i18n_add_recipients_to_monitoring_list}</span>
                                        </label>
                                    </td>
                                </tr>
                            </table>
                        </div>
                    </div>
                    <div class="widget-toolbox flex gap-2 items-center">
                        <button type="submit" class="btn btn-primary btn-white btn-round"><i class="fa fa-bell" aria-hidden="true"></i> {i18n_send_reminder}</button>
                        <a href="/view_bug_page/{}" class="btn btn-white btn-round">{i18n_cancel}</a>
                    </div>
                </div>
            </div>
        </form>"#,
        err_banner,
        bug.id,
        bug.id,
        html_escape(&bug.summary),
        bug.id,
        user_options,
        bug.id,
        i18n_back_to_issue = crate::views::locale::tr("Back To Issue"),
        i18n_recipient_s = crate::views::locale::tr("Recipient(s)"),
        i18n_hold_ctrl_cmd_to_select_multiple_re =
            crate::views::locale::tr("Hold Ctrl/Cmd to select multiple recipients."),
        i18n_reminder_message = crate::views::locale::tr("Reminder Message"),
        i18n_store_as_note = crate::views::locale::tr("Store as Note"),
        i18n_store_reminder_as_an_issue_note =
            crate::views::locale::tr("Store reminder as an issue note"),
        i18n_view_status = crate::views::locale::tr("View Status"),
        i18n_public = crate::views::locale::tr("public"),
        i18n_private = crate::views::locale::tr("private"),
        i18n_add_to_monitors = crate::views::locale::tr("Add to Monitors"),
        i18n_add_recipients_to_monitoring_list =
            crate::views::locale::tr("Add recipients to monitoring list"),
        i18n_send_reminder = crate::views::locale::tr("Send Reminder"),
        i18n_cancel = crate::views::locale::tr("Cancel"),
    );

    render_layout(
        &format!("Send Reminder for Issue #{:07}", bug.id),
        ctx,
        flash_msg,
        &content,
    )
}

pub fn render_bug_revision_view_page(
    ctx: &AuthContext,
    bug: &Bug,
    revisions: &[BugRevision],
    users_map: &HashMap<i64, String>,
    can_drop: bool,
    bugnote_id: Option<i64>,
    flash_err: Option<&str>,
) -> Html<String> {
    let banner = if let Some(e) = flash_err {
        format!(r#"<div class="flash-error">{}</div>"#, html_escape(e))
    } else {
        String::new()
    };

    let title_suffix = if let Some(nid) = bugnote_id {
        format!("for Bugnote #{:07} (Issue #{:07})", nid, bug.id)
    } else {
        format!("for Issue #{:07}", bug.id)
    };

    let revs_html = if revisions.is_empty() {
        "<p>No revisions found.</p>".to_string()
    } else {
        let mut table = String::from(if crate::views::locale::language() == "vi" {
            r#"<div class="table-responsive"><table class="data-table"><thead><tr><th>Thời điểm</th><th>Tên đăng nhập</th><th>Loại chỉnh sửa</th><th>Nội dung trước đó</th>"#
        } else {
            r#"<div class="table-responsive"><table class="data-table"><thead><tr><th>Timestamp</th><th>Username</th><th>Revision Type</th><th>Previous Content</th>"#
        });
        if can_drop {
            table.push_str("<th>Actions</th>");
        }
        table.push_str("</tr></thead><tbody>");

        for r in revisions {
            let author = users_map
                .get(&r.user_id)
                .cloned()
                .unwrap_or_else(|| format!("user#{}", r.user_id));

            let type_label = r.type_label();

            let drop_btn = if can_drop {
                format!(
                    r#"<td class="w-[140px]"><form method="POST" action="/bug_revision_drop/{}" class="inline-form" data-confirm="Are you sure you want to drop this revision?"><button type="submit" class="btn btn-danger btn-white btn-round btn-sm"><i class="fa fa-trash-o" aria-hidden="true"></i> {i18n_drop_revision}</button></form></td>"#,
                    r.id,
                    i18n_drop_revision = crate::views::locale::tr("Drop Revision"),
                )
            } else {
                String::new()
            };

            table.push_str(&format!(
                r#"<tr>
                    <td class="w-[160px] whitespace-nowrap">{}</td>
                    <td class="w-[140px]">{}</td>
                    <td class="w-[160px]"><span class="badge badge-info">{}</span></td>
                    <td class="whitespace-pre-wrap break-words">{}</td>
                    {}
                </tr>"#,
                format_timestamp(r.timestamp),
                html_escape(&author),
                html_escape(type_label),
                html_escape(&r.value),
                drop_btn
            ));
        }

        table.push_str("</tbody></table></div>");
        table
    };

    let content = format!(
        r#"{}
        <div class="widget-box widget-color-blue2">
            <div class="widget-header widget-header-small">
                <h4 class="widget-title lighter">
                    <i class="ace-icon fa fa-history" aria-hidden="true"></i>
                    Revisions {}
                </h4>
                <div class="widget-toolbar">
                    <a href="/view_bug_page/{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back_to_issue}</a>
                </div>
            </div>
            <div class="widget-body">
                {}
            </div>
        </div>"#,
        banner,
        title_suffix,
        bug.id,
        revs_html,
        i18n_back_to_issue = crate::views::locale::tr("Back to Issue"),
    );

    render_layout(&format!("Revisions {}", title_suffix), ctx, None, &content)
}

pub fn render_conflict_page(ctx: &AuthContext, bug_id: i64, message: &str) -> Html<String> {
    let content = format!(
        r#"<div class="flash-error mb-4"><strong>{i18n_conflict}</strong> {}</div>
        <div class="widget-box widget-color-blue2">
            <div class="widget-header widget-header-small">
                <h4 class="widget-title lighter">
                    <i class="ace-icon fa fa-exclamation-triangle" aria-hidden="true"></i>
                    Edit Conflict - Issue #{:07}
                </h4>
            </div>
            <div class="widget-body">
                <p>{i18n_this_issue_has_been_modified_by_ano}</p>
            </div>
            <div class="widget-toolbox flex gap-2 flex-wrap">
                <a href="/view_bug_page/{}" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-refresh" aria-hidden="true"></i> {i18n_reload_issue_details}</a>
                <a href="/update_bug_page/{}" class="btn btn-white btn-round btn-sm"><i class="fa fa-pencil" aria-hidden="true"></i> {i18n_return_to_edit_page}</a>
            </div>
        </div>"#,
        html_escape(message),
        bug_id,
        bug_id,
        bug_id,

        i18n_conflict = crate::views::locale::tr("Conflict:"),
        i18n_this_issue_has_been_modified_by_ano = crate::views::locale::tr("This issue has been modified by another user or session since you loaded the update page. Please reload the issue to review the latest changes and re-apply your updates."),
        i18n_reload_issue_details = crate::views::locale::tr("Reload Issue Details"),
        i18n_return_to_edit_page = crate::views::locale::tr("Return to Edit Page"),
);

    render_layout(
        &format!("Conflict - Issue {:07}", bug_id),
        ctx,
        None,
        &content,
    )
}

pub fn render_bug_clone_page(
    ctx: &AuthContext,
    full: &BugFull,
    source_proj_name: &str,
    target_projects: &[(i64, String, bool)],
    flash_err: Option<&str>,
    flash_msg: Option<&str>,
) -> Html<String> {
    let bug = &full.bug;
    let mut proj_options = String::new();
    for (pid, pname, is_sel) in target_projects {
        let sel = if *is_sel { "selected" } else { "" };
        proj_options.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            pid,
            sel,
            html_escape(pname)
        ));
    }

    let err_banner = flash_err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let content = format!(
        r#"{}
        <form method="POST" action="/bug_clone/{}">
            <div class="widget-box widget-color-blue2">
                <div class="widget-header widget-header-small">
                    <h4 class="widget-title lighter">
                        <i class="ace-icon fa fa-clone" aria-hidden="true"></i>
                        Clone Issue #{:07}: {}
                    </h4>
                    <div class="widget-toolbar">
                        <a class="btn btn-white btn-round btn-sm" href="/view_bug_page/{}"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back_to_issue}</a>
                    </div>
                </div>
                <div class="widget-body">
                    <div class="widget-main no-padding">
                        <div class="table-responsive">
                            <table class="form-table form-table-left">
                                <tr>
                                    <th class="category">{i18n_source_project}</th>
                                    <td class="input-col">{}</td>
                                </tr>
                                <tr>
                                    <th class="category"><span class="required">*</span> <label for="target_project_id">{i18n_target_project}</label></th>
                                    <td class="input-col">
                                        <select id="target_project_id" name="target_project_id" class="!max-w-[320px]" required>
                                            {}
                                        </select>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category">{i18n_summary}</th>
                                    <td class="input-col">{}</td>
                                </tr>
                                <tr>
                                    <th class="category">{i18n_priority_severity}</th>
                                    <td class="input-col">{} / {}</td>
                                </tr>
                                <tr>
                                    <th class="category">{i18n_copy_options}</th>
                                    <td class="input-col">
                                        <div class="flex flex-col gap-1.5">
                                            <label class="inline-label">
                                                <input type="checkbox" name="copy_relationships" value="1" checked> {i18n_copy_relationships}
                                            </label>
                                            <label class="inline-label">
                                                <input type="checkbox" name="copy_files" value="1" checked> {i18n_copy_file_attachments}
                                            </label>
                                        </div>
                                    </td>
                                </tr>
                            </table>
                        </div>
                    </div>
                    <div class="widget-toolbox flex gap-2 items-center">
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-clone" aria-hidden="true"></i> {i18n_clone_issue}</button>
                        <a class="btn btn-white btn-round btn-sm" href="/view_bug_page/{}">{i18n_cancel}</a>
                    </div>
                </div>
            </div>
        </form>"#,
        err_banner,
        bug.id,
        bug.id,
        html_escape(&bug.summary),
        bug.id,
        html_escape(source_proj_name),
        proj_options,
        html_escape(&bug.summary),
        html_escape(priority_label(bug.priority)),
        html_escape(severity_label(bug.severity)),
        bug.id,
        i18n_back_to_issue = crate::views::locale::tr("Back To Issue"),
        i18n_source_project = crate::views::locale::tr("Source Project"),
        i18n_target_project = crate::views::locale::tr("Target Project"),
        i18n_summary = crate::views::locale::tr("Issue Summary"),
        i18n_priority_severity = crate::views::locale::tr("Priority / Severity"),
        i18n_copy_options = crate::views::locale::tr("Copy Options"),
        i18n_copy_relationships = crate::views::locale::tr("Copy Relationships"),
        i18n_copy_file_attachments = crate::views::locale::tr("Copy File Attachments"),
        i18n_clone_issue = crate::views::locale::tr("Clone Issue"),
        i18n_cancel = crate::views::locale::tr("Cancel"),
    );

    render_layout(
        &format!("Clone Issue #{:07}", bug.id),
        ctx,
        flash_msg,
        &content,
    )
}

pub fn render_bug_move_page(
    ctx: &AuthContext,
    full: &BugFull,
    source_proj_name: &str,
    target_projects: &[(i64, String, bool)],
    flash_err: Option<&str>,
    flash_msg: Option<&str>,
) -> Html<String> {
    let bug = &full.bug;
    let mut proj_options = String::new();
    for (pid, pname, is_sel) in target_projects {
        let sel = if *is_sel { "selected" } else { "" };
        proj_options.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            pid,
            sel,
            html_escape(pname)
        ));
    }

    let err_banner = flash_err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let content = format!(
        r#"{}
        <form method="POST" action="/bug_move/{}">
            <div class="widget-box widget-color-blue2">
                <div class="widget-header widget-header-small">
                    <h4 class="widget-title lighter">
                        <i class="ace-icon fa fa-arrows" aria-hidden="true"></i>
                        Move Issue #{:07}: {}
                    </h4>
                    <div class="widget-toolbar">
                        <a class="btn btn-white btn-round btn-sm" href="/view_bug_page/{}"><i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back_to_issue}</a>
                    </div>
                </div>
                <div class="widget-body">
                    <div class="widget-main no-padding">
                        <div class="table-responsive">
                            <table class="form-table form-table-left">
                                <tr>
                                    <th class="category">{i18n_current_project}</th>
                                    <td class="input-col">{}</td>
                                </tr>
                                <tr>
                                    <th class="category"><span class="required">*</span> <label for="target_project_id">{i18n_target_project}</label></th>
                                    <td class="input-col">
                                        <select id="target_project_id" name="target_project_id" class="!max-w-[320px]" required>
                                            {}
                                        </select>
                                        <div class="mt-1.5 text-[#666] text-xs">
                                            {i18n_if_the_issue_s_current_category_is_}
                                        </div>
                                    </td>
                                </tr>
                                <tr>
                                    <th class="category">{i18n_summary}</th>
                                    <td class="input-col">{}</td>
                                </tr>
                            </table>
                        </div>
                    </div>
                    <div class="widget-toolbox flex gap-2 items-center">
                        <button type="submit" class="btn btn-primary btn-white btn-round btn-sm"><i class="fa fa-arrows" aria-hidden="true"></i> {i18n_move_issue}</button>
                        <a class="btn btn-white btn-round btn-sm" href="/view_bug_page/{}">{i18n_cancel}</a>
                    </div>
                </div>
            </div>
        </form>"#,
        err_banner,
        bug.id,
        bug.id,
        html_escape(&bug.summary),
        bug.id,
        html_escape(source_proj_name),
        proj_options,
        html_escape(&bug.summary),
        bug.id
    ,
        i18n_back_to_issue = crate::views::locale::tr("Back To Issue"),
        i18n_current_project = crate::views::locale::tr("Current Project"),
        i18n_target_project = crate::views::locale::tr("Target Project"),
        i18n_if_the_issue_s_current_category_is_ = crate::views::locale::tr("If the issue's current category is not available in the target project, it will be automatically reset to the target project's default category."),
        i18n_summary = crate::views::locale::tr("Issue Summary"),
        i18n_move_issue = crate::views::locale::tr("Move Issue"),
        i18n_cancel = crate::views::locale::tr("Cancel"),
);

    render_layout(
        &format!("Move Issue #{:07}", bug.id),
        ctx,
        flash_msg,
        &content,
    )
}

#[derive(Debug, Clone)]
pub struct WordBugnoteEntry {
    pub id: i64,
    pub reporter_name: String,
    pub date_submitted: i64,
    pub view_state: i32,
    pub note: String,
}

#[derive(Debug, Clone)]
pub struct WordIssueEntry {
    pub bug: Bug,
    pub project_name: String,
    pub category_name: String,
    pub reporter_name: String,
    pub handler_name: String,
    pub description: String,
    pub steps_to_reproduce: String,
    pub additional_information: String,
    pub tags: Vec<String>,
    pub custom_fields: Vec<(String, String)>,
    pub notes: Vec<WordBugnoteEntry>,
}

fn sanitize_excel_worksheet_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| {
            if matches!(c, ':' | '\\' | '/' | '?' | '*' | '[' | ']') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Issues".to_string()
    } else {
        trimmed.chars().take(31).collect()
    }
}

pub fn render_excel_xml(
    project_title: &str,
    headers: &[String],
    col_keys: &[String],
    rows: &[Vec<String>],
    truncated_from: Option<usize>,
) -> String {
    let sheet_name = sanitize_excel_worksheet_name(project_title);
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <?mso-application progid=\"Excel.Sheet\"?>\n\
         <Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\"\n\
          xmlns:o=\"urn:schemas-microsoft-com:office:office\"\n\
          xmlns:x=\"urn:schemas-microsoft-com:office:excel\"\n\
          xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\">\n",
    );
    out.push_str(&format!(
        "  <Worksheet ss:Name=\"{}\">\n    <Table>\n      <Row>\n",
        xml_escape(&sheet_name)
    ));

    for h in headers {
        let safe = sanitize_spreadsheet_cell(h);
        out.push_str(&format!(
            "        <Cell><Data ss:Type=\"String\">{}</Data></Cell>\n",
            xml_escape(&safe)
        ));
    }
    out.push_str("      </Row>\n");

    for row in rows {
        out.push_str("      <Row>\n");
        for (idx, cell) in row.iter().enumerate() {
            let col_key = col_keys.get(idx).map(String::as_str).unwrap_or("");
            let is_numeric_col = matches!(col_key, "bugnotes_count" | "attachment_count");
            if is_numeric_col && cell.trim().parse::<i64>().is_ok() {
                out.push_str(&format!(
                    "        <Cell><Data ss:Type=\"Number\">{}</Data></Cell>\n",
                    cell.trim()
                ));
            } else {
                let safe = sanitize_spreadsheet_cell(cell);
                let escaped = xml_escape(&safe).replace('\n', "&#10;");
                out.push_str(&format!(
                    "        <Cell><Data ss:Type=\"String\">{}</Data></Cell>\n",
                    escaped
                ));
            }
        }
        out.push_str("      </Row>\n");
    }

    out.push_str("    </Table>\n  </Worksheet>\n");
    if let Some(total) = truncated_from {
        let msg = format!(
            "Export capped at {} of {} matching issues (MANTIS_EXPORT_MAX_ROWS).",
            rows.len(),
            total
        );
        out.push_str(&format!(
            "  <Worksheet ss:Name=\"Notice\">\n    <Table>\n      <Row>\n        <Cell><Data ss:Type=\"String\">{}</Data></Cell>\n      </Row>\n    </Table>\n  </Worksheet>\n",
            xml_escape(&sanitize_spreadsheet_cell(&msg))
        ));
    }
    out.push_str("</Workbook>\n");
    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_print_all_bug_page(
    ctx: &AuthContext,
    project_title: &str,
    query: &ListBugsQuery,
    headers: &[String],
    col_keys: &[String],
    bugs: &[Bug],
    rows: &[Vec<String>],
    truncated_from: Option<usize>,
) -> Html<String> {
    let asset_ver = env!("CARGO_PKG_VERSION");
    let rss_url = build_issues_rss_url_for(query, ctx.active_project_id);
    let truncated_notice = truncated_from
        .map(|total| {
            format!(
                r#"<div class="flash-error mb-3"><i class="fa fa-exclamation-triangle" aria-hidden="true"></i> Export capped at {} of {} matching issues (<code>MANTIS_EXPORT_MAX_ROWS</code>).</div>"#,
                rows.len(),
                total
            )
        })
        .unwrap_or_default();

    let mut th_html = String::new();
    for (index, h) in headers.iter().enumerate() {
        let h = match col_keys.get(index).map(String::as_str) {
            Some("summary") => crate::views::locale::tr("Issue Summary"),
            Some(key) if standard_column_label(key).is_some() => crate::views::locale::tr(h),
            _ => h,
        };
        th_html.push_str(&format!(
            r#"<th class="whitespace-nowrap">{}</th>"#,
            html_escape(h)
        ));
    }

    let mut tbody_html = String::new();
    if rows.is_empty() {
        let colspan = headers.len().max(1);
        tbody_html.push_str(&format!(
            r#"<tr><td colspan="{}" class="text-center py-6 text-gray-500">{i18n_no_matching_issues_to_print}</td></tr>"#,
            colspan
        ,
        i18n_no_matching_issues_to_print = crate::views::locale::tr("No matching issues to print."),
));
    } else {
        for (idx, row) in rows.iter().enumerate() {
            let bug_opt = bugs.get(idx);
            let row_cls = if idx % 2 == 0 {
                "zebra-odd"
            } else {
                "zebra-even"
            };
            let mut tds = String::new();
            for (cidx, val) in row.iter().enumerate() {
                let col_key = col_keys.get(cidx).map(String::as_str).unwrap_or("");
                let cell_html = if col_key == "id" {
                    if let Some(b) = bug_opt {
                        format!(
                            r#"<td class="whitespace-nowrap font-bold"><a href="/view_bug_page/{}">{}</a></td>"#,
                            b.id,
                            html_escape(val)
                        )
                    } else {
                        format!(r#"<td class="whitespace-nowrap">{}</td>"#, html_escape(val))
                    }
                } else if col_key == "status" {
                    if let Some(b) = bug_opt {
                        format!(
                            r#"<td class="whitespace-nowrap"><span class="inline-flex items-center gap-1.5">{}<span>{}</span></span></td>"#,
                            render_status_square(b.status),
                            html_escape(val)
                        )
                    } else {
                        format!(r#"<td class="whitespace-nowrap">{}</td>"#, html_escape(val))
                    }
                } else if matches!(
                    col_key,
                    "description" | "steps_to_reproduce" | "additional_information"
                ) {
                    let formatted = html_escape(val).replace('\n', "<br>");
                    format!(r#"<td class="text-xs">{}</td>"#, formatted)
                } else {
                    format!(r#"<td>{}</td>"#, html_escape(val))
                };
                tds.push_str(&cell_html);
            }
            tbody_html.push_str(&format!(r#"<tr class="{}">{}</tr>"#, row_cls, tds));
        }
    }

    let lang = crate::views::locale::language();
    let report_title = crate::views::locale::tr("MantisBT Issue Report");
    let user_caption = crate::views::locale::tr("User");
    let total_caption = crate::views::locale::tr("Total Issues");
    let print_caption = crate::views::locale::tr("Print Reports");
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="{lang}">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>{print_caption} ({project_title}) - MantisBT</title>
    <link rel="icon" type="image/png" href="/images/mantis_logo.png">
    <link rel="stylesheet" href="/assets/tailwind.css?v={asset_ver}">
    <link rel="stylesheet" href="/assets/font-awesome.min.css?v={asset_ver}">
    <script src="/assets/mantis.js?v={asset_ver}" defer></script>
</head>
<body class="bg-white text-gray-900 p-4">
    <div class="no-print flex flex-wrap items-center justify-between gap-2 mb-4 pb-3 border-b border-gray-300">
        <div class="flex flex-wrap items-center gap-2">
            <button type="button" class="btn btn-primary btn-sm" data-action="print">
                <i class="fa fa-print" aria-hidden="true"></i> {i18n_print}
            </button>
            <a class="btn btn-white btn-round btn-sm" href="{csv_url}"><i class="fa fa-download" aria-hidden="true"></i> CSV</a>
            <a class="btn btn-white btn-round btn-sm" href="{excel_url}"><i class="fa fa-file-excel-o" aria-hidden="true"></i> Excel</a>
            <a class="btn btn-white btn-round btn-sm" href="{word_url}"><i class="fa fa-file-word-o" aria-hidden="true"></i> Word</a>
            <a class="btn btn-white btn-round btn-sm" href="{rss_url}"><i class="fa fa-rss text-orange-600" aria-hidden="true"></i> RSS</a>
        </div>
        <a class="btn btn-white btn-round btn-sm" href="{back_url}">
            <i class="fa fa-arrow-left" aria-hidden="true"></i> {i18n_back_to_view_issues}
        </a>
    </div>
    <div class="mb-3 flex flex-wrap items-baseline justify-between gap-2">
        <h1 class="text-lg font-bold m-0">{report_title} — {project_title}</h1>
        <span class="text-xs text-gray-600">{user_caption}: {username} | {total_caption}: {count}</span>
    </div>
    {truncated_notice}
    <div class="table-responsive">
        <table id="print-buglist" class="data-table w-full text-xs">
            <thead>
                <tr>{th_html}</tr>
            </thead>
            <tbody>
                {tbody_html}
            </tbody>
        </table>
    </div>
</body>
</html>"#,
        project_title = html_escape(project_title),
        asset_ver = asset_ver,
        csv_url = html_escape(&build_csv_export_url(query)),
        excel_url = html_escape(&build_excel_export_url(query)),
        word_url = html_escape(&build_word_export_url(query)),
        rss_url = html_escape(&rss_url),
        back_url = html_escape(&build_view_all_bug_page_url(query, 1)),
        username = html_escape(&ctx.user.username),
        count = rows.len(),
        th_html = th_html,
        tbody_html = tbody_html,
        truncated_notice = truncated_notice,
        i18n_print = crate::views::locale::tr("Print"),
        i18n_back_to_view_issues = crate::views::locale::tr("Back to View Issues"),
    );

    Html(html)
}

fn format_multiline_html(s: &str) -> String {
    if s.trim().is_empty() {
        return "-".to_string();
    }
    html_escape(s).replace('\n', "<br>\n")
}

pub fn render_word_export_doc(
    project_title: &str,
    entries: &[WordIssueEntry],
    truncated_from: Option<usize>,
) -> String {
    let mut blocks = String::new();
    if let Some(total) = truncated_from {
        blocks.push_str(&format!(
            r#"<p><strong>{i18n_notice}</strong> Word export truncated to {} of {} matching issues (MANTIS_EXPORT_MAX_ROWS limit).</p>"#,
            entries.len(),
            total
        ,
        i18n_notice = crate::views::locale::tr("Notice:"),
));
    }
    if entries.is_empty() {
        blocks.push_str("<p>No matching issues found.</p>");
    } else {
        for (idx, entry) in entries.iter().enumerate() {
            let b = &entry.bug;
            let handler_display = if entry.handler_name.is_empty() {
                "-".to_string()
            } else {
                html_escape(&entry.handler_name)
            };
            let tags_display = if entry.tags.is_empty() {
                "-".to_string()
            } else {
                entry
                    .tags
                    .iter()
                    .map(|t| html_escape(t))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let view_state_label = if b.view_state == 50 {
                "private"
            } else {
                "public"
            };

            let mut cf_rows = String::new();
            for (cf_name, cf_val) in &entry.custom_fields {
                cf_rows.push_str(&format!(
                    "<tr><th class=\"lbl\">{}</th><td colspan=\"3\">{}</td></tr>\n",
                    html_escape(cf_name),
                    html_escape(cf_val)
                ));
            }

            let mut notes_rows = String::new();
            for n in &entry.notes {
                let priv_tag = if n.view_state == 50 { " [private]" } else { "" };
                notes_rows.push_str(&format!(
                    "<div class=\"note-block\"><div class=\"note-meta\">(#{:07}) {} — {}{}</div><div>{}</div></div>\n",
                    n.id,
                    html_escape(&n.reporter_name),
                    html_escape(&format_timestamp(n.date_submitted)),
                    priv_tag,
                    format_multiline_html(&n.note)
                ));
            }
            let notes_section = if notes_rows.is_empty() {
                String::new()
            } else {
                format!(
                    "<tr><th class=\"lbl\">Notes ({})</th><td colspan=\"3\">{}</td></tr>\n",
                    entry.notes.len(),
                    notes_rows
                )
            };

            let page_break = if idx > 0 { r#" print-page-break"# } else { "" };
            blocks.push_str(&format!(
                r#"<div class="issue-block{page_break}">
<h2>#{bug_id:07}: {summary}</h2>
<table class="meta-table">
<tr><th class="lbl">{i18n_project}</th><td>{project}</td><th class="lbl">{i18n_category}</th><td>{category}</td></tr>
<tr><th class="lbl">{i18n_reporter}</th><td>{reporter}</td><th class="lbl">{i18n_assigned_to}</th><td>{handler}</td></tr>
<tr><th class="lbl">{i18n_status}</th><td>{status}</td><th class="lbl">{i18n_resolution}</th><td>{resolution}</td></tr>
<tr><th class="lbl">{i18n_priority}</th><td>{priority}</td><th class="lbl">{i18n_severity}</th><td>{severity}</td></tr>
<tr><th class="lbl">{i18n_reproducibility}</th><td>{reproducibility}</td><th class="lbl">{i18n_view_status}</th><td>{view_state}</td></tr>
<tr><th class="lbl">{i18n_product_version}</th><td>{version}</td><th class="lbl">{i18n_target_version}</th><td>{target_version}</td></tr>
<tr><th class="lbl">{i18n_fixed_in_version}</th><td>{fixed_in_version}</td><th class="lbl">{i18n_build}</th><td>{build}</td></tr>
<tr><th class="lbl">{i18n_platform_os}</th><td>{platform} / {os} {os_build}</td><th class="lbl">{i18n_date_submitted_updated}</th><td>{submitted} / {updated}</td></tr>
<tr><th class="lbl">{i18n_tags}</th><td colspan="3">{tags}</td></tr>
<tr><th class="lbl">{i18n_description}</th><td colspan="3">{description}</td></tr>
<tr><th class="lbl">{i18n_steps_to_reproduce}</th><td colspan="3">{steps}</td></tr>
<tr><th class="lbl">{i18n_additional_info}</th><td colspan="3">{additional}</td></tr>
{cf_rows}{notes_section}</table>
</div>
"#,
                page_break = page_break,
                bug_id = b.id,
                summary = html_escape(&b.summary),
                project = html_escape(&entry.project_name),
                category = html_escape(&entry.category_name),
                reporter = html_escape(&entry.reporter_name),
                handler = handler_display,
                status = html_escape(status_label(b.status)),
                resolution = html_escape(resolution_label(b.resolution)),
                priority = html_escape(priority_label(b.priority)),
                severity = html_escape(severity_label(b.severity)),
                reproducibility = html_escape(reproducibility_label(b.reproducibility)),
                view_state = view_state_label,
                version = html_escape(&b.version),
                target_version = html_escape(&b.target_version),
                fixed_in_version = html_escape(&b.fixed_in_version),
                build = html_escape(&b.build),
                platform = html_escape(&b.platform),
                os = html_escape(&b.os),
                os_build = html_escape(&b.os_build),
                submitted = html_escape(&format_timestamp(b.date_submitted)),
                updated = html_escape(&format_timestamp(b.last_updated)),
                tags = tags_display,
                description = format_multiline_html(&entry.description),
                steps = format_multiline_html(&entry.steps_to_reproduce),
                additional = format_multiline_html(&entry.additional_information),
                cf_rows = cf_rows,
                notes_section = notes_section,

        i18n_project = crate::views::locale::tr("Project"),
        i18n_category = crate::views::locale::tr("Category"),
        i18n_reporter = crate::views::locale::tr("Reporter"),
        i18n_assigned_to = crate::views::locale::tr("Assigned To"),
        i18n_status = crate::views::locale::tr("Status"),
        i18n_resolution = crate::views::locale::tr("Resolution"),
        i18n_priority = crate::views::locale::tr("Priority"),
        i18n_severity = crate::views::locale::tr("Severity"),
        i18n_reproducibility = crate::views::locale::tr("Reproducibility"),
        i18n_view_status = crate::views::locale::tr("View Status"),
        i18n_product_version = crate::views::locale::tr("Product Version"),
        i18n_target_version = crate::views::locale::tr("Target Version"),
        i18n_fixed_in_version = crate::views::locale::tr("Fixed in Version"),
        i18n_build = crate::views::locale::tr("Build"),
        i18n_platform_os = crate::views::locale::tr("Platform / OS"),
        i18n_date_submitted_updated = crate::views::locale::tr("Date Submitted / Updated"),
        i18n_tags = crate::views::locale::tr("Tags"),
        i18n_description = crate::views::locale::tr("Description"),
        i18n_steps_to_reproduce = crate::views::locale::tr("Steps To Reproduce"),
        i18n_additional_info = crate::views::locale::tr("Additional Info"),
));
        }
    }

    format!(
        r#"<!DOCTYPE html>
<html xmlns:o="urn:schemas-microsoft-com:office:office"
      xmlns:w="urn:schemas-microsoft-com:office:word"
      xmlns="http://www.w3.org/TR/REC-html40">
<head>
<meta http-equiv="Content-Type" content="text/html; charset=utf-8">
<title>MantisBT Word Export - {title}</title>
<style>
body {{ font-family: Arial, Helvetica, sans-serif; font-size: 10pt; color: #222; }}
h1 {{ font-size: 15pt; border-bottom: 2px solid #307ecc; padding-bottom: 4px; }}
h2 {{ font-size: 12pt; color: #1d4ed8; margin-top: 16px; margin-bottom: 6px; }}
table.meta-table {{ width: 100%; border-collapse: collapse; margin-bottom: 14px; }}
table.meta-table th, table.meta-table td {{ border: 1px solid #999; padding: 4px 6px; text-align: left; vertical-align: top; }}
table.meta-table th.lbl {{ background: #edf3f4; font-weight: bold; width: 16%; }}
.note-block {{ border-top: 1px dashed #ccc; padding-top: 4px; margin-top: 4px; }}
.note-meta {{ font-weight: bold; font-size: 9pt; color: #444; margin-bottom: 2px; }}
.print-page-break {{ page-break-before: always; }}
</style>
</head>
<body>
<h1>MantisBT Issues Report — {title} ({count} issue(s))</h1>
{blocks}
</body>
</html>
"#,
        title = html_escape(project_title),
        count = entries.len(),
        blocks = blocks,
    )
}

pub fn inject_refresh_meta(mut html: Html<String>, refresh_delay: i32) -> Html<String> {
    if refresh_delay > 0 {
        let clamped = refresh_delay.clamp(5, 3600);
        let meta = format!(r#"<meta http-equiv="refresh" content="{}">"#, clamped);
        if let Some(pos) = html.0.find("</head>") {
            html.0.insert_str(pos, &format!("    {}\n", meta));
        }
    }
    html
}

pub fn inject_profile_selector(
    mut html: Html<String>,
    profiles: &[crate::models::UserProfile],
) -> Html<String> {
    if profiles.is_empty() {
        return html;
    }
    let mut opts = String::from(r#"<option value="0">(Select Profile)</option>"#);
    for p in profiles {
        let scope = if p.user_id == 0 { " [Global]" } else { "" };
        opts.push_str(&format!(
            r#"<option value="{}" data-platform="{}" data-os="{}" data-os-build="{}">{} / {} / {}{}</option>"#,
            p.id,
            html_escape(&p.platform),
            html_escape(&p.os),
            html_escape(&p.os_build),
            html_escape(&p.platform),
            html_escape(&p.os),
            html_escape(&p.os_build),
            scope,
        ));
    }
    let row = format!(
        r#"<tr>
                                    <th class="category"><label for="profile_id">{i18n_select_profile}</label></th>
                                    <td class="input-col"><select id="profile_id" name="profile_id" data-profile-select class="!w-auto">{}</select></td>
                                </tr>
                                "#,
        opts,
        i18n_select_profile = crate::views::locale::tr("Select Profile"),
    );
    let marker = if crate::views::locale::language() == "vi" {
        r#"<tr>
                                    <th class="category"><label for="platform">Nền tảng</label></th>"#
    } else {
        r#"<tr>
                                    <th class="category"><label for="platform">Platform</label></th>"#
    };
    if let Some(pos) = html.0.find(marker) {
        html.0.insert_str(pos, &row);
    }
    html
}

#[cfg(test)]
#[path = "bugs_test.rs"]
mod tests;
