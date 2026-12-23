use serde::{Deserialize, Serialize};

pub const CURATED_TIMEZONES: &[&str] = &[
    "UTC",
    "America/New_York",
    "America/Chicago",
    "America/Denver",
    "America/Los_Angeles",
    "America/Sao_Paulo",
    "Europe/London",
    "Europe/Paris",
    "Europe/Berlin",
    "Europe/Warsaw",
    "Asia/Dubai",
    "Asia/Kolkata",
    "Asia/Bangkok",
    "Asia/Ho_Chi_Minh",
    "Asia/Singapore",
    "Asia/Shanghai",
    "Asia/Tokyo",
    "Asia/Seoul",
    "Australia/Sydney",
    "Pacific/Auckland",
];

pub fn is_valid_timezone(tz: &str) -> bool {
    CURATED_TIMEZONES.contains(&tz.trim())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserPref {
    pub id: i64,
    pub user_id: i64,
    pub project_id: i64,
    pub default_project: i64,
    pub refresh_delay: i32,
    pub redirect_delay: i32,
    pub bugnote_order: String,
    pub email_on_new: i32,
    pub email_on_assigned: i32,
    pub email_on_feedback: i32,
    pub email_on_resolved: i32,
    pub email_on_closed: i32,
    pub email_on_reopened: i32,
    pub email_on_bugnote: i32,
    pub email_on_status: i32,
    pub email_on_priority: i32,
    pub email_on_new_min_severity: i32,
    pub email_on_assigned_min_severity: i32,
    pub email_on_feedback_min_severity: i32,
    pub email_on_resolved_min_severity: i32,
    pub email_on_closed_min_severity: i32,
    pub email_on_reopened_min_severity: i32,
    pub email_on_bugnote_min_severity: i32,
    pub email_on_status_min_severity: i32,
    pub email_on_priority_min_severity: i32,
    pub email_bugnote_limit: i32,
    pub timezone: String,
}

impl Default for UserPref {
    fn default() -> Self {
        Self {
            id: 0,
            user_id: 0,
            project_id: 0,
            default_project: 0,
            refresh_delay: 0,
            redirect_delay: 2,
            bugnote_order: "ASC".to_string(),
            email_on_new: 1,
            email_on_assigned: 1,
            email_on_feedback: 1,
            email_on_resolved: 1,
            email_on_closed: 1,
            email_on_reopened: 1,
            email_on_bugnote: 1,
            email_on_status: 1,
            email_on_priority: 1,
            email_on_new_min_severity: 10,
            email_on_assigned_min_severity: 10,
            email_on_feedback_min_severity: 10,
            email_on_resolved_min_severity: 10,
            email_on_closed_min_severity: 10,
            email_on_reopened_min_severity: 10,
            email_on_bugnote_min_severity: 10,
            email_on_status_min_severity: 10,
            email_on_priority_min_severity: 10,
            email_bugnote_limit: 0,
            timezone: "UTC".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserProfile {
    pub id: i64,
    pub user_id: i64,
    pub platform: String,
    pub os: String,
    pub os_build: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserToken {
    pub id: i64,
    pub user_id: i64,
    pub purpose: String,
    pub token_hash: String,
    pub payload: String,
    pub expires_at: i64,
    pub used_at: i64,
    pub date_created: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpersonatorInfo {
    pub id: i64,
    pub username: String,
}
