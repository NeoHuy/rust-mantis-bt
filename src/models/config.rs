use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const CONFIG_TYPE_INT: i32 = 1;
pub const CONFIG_TYPE_STRING: i32 = 2;
pub const CONFIG_TYPE_COMPLEX: i32 = 3;

pub const CONFIG_WORKFLOW_THRESHOLDS: &str = "workflow_thresholds";
pub const CONFIG_WORKFLOW_TRANSITIONS: &str = "workflow_transitions";
pub const CONFIG_EMAIL_NOTIFICATIONS: &str = "email_notifications";

pub const ALL_STATUSES: &[(i32, &str)] = &[
    (10, "new"),
    (20, "feedback"),
    (30, "acknowledged"),
    (40, "confirmed"),
    (50, "assigned"),
    (80, "resolved"),
    (90, "closed"),
];

pub const ALL_ACCESS_LEVELS: &[(i32, &str)] = &[
    (10, "viewer"),
    (25, "reporter"),
    (40, "updater"),
    (55, "developer"),
    (70, "manager"),
    (90, "administrator"),
];

pub const EMAIL_NOTIFICATION_EVENTS: &[(&str, &str)] = &[
    ("new", "Issue Created (new)"),
    ("assigned", "Issue Assigned"),
    ("feedback", "Status: Feedback"),
    ("acknowledged", "Status: Acknowledged"),
    ("confirmed", "Status: Confirmed"),
    ("resolved", "Status: Resolved"),
    ("closed", "Status: Closed"),
    ("reopened", "Issue Reopened"),
    ("bugnote", "Bugnote Added"),
    ("status", "Any Status Change"),
    ("deleted", "Issue Deleted"),
    ("relationship", "Relationship Changed"),
];

/// Returns true for config keys that hold secrets/credentials and must never be
/// displayed in plaintext in the Configuration Report UI.
pub fn is_sensitive_config_key(config_id: &str) -> bool {
    let lower = config_id.trim().to_ascii_lowercase();
    lower.contains("password")
        || lower.contains("secret")
        || lower.contains("token")
        || lower.contains("api_key")
        || lower.contains("apikey")
}

/// Hierarchical workflow capability thresholds (minimum access level per action).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkflowThresholds {
    pub report_bug: i32,
    pub update_bug: i32,
    pub update_bug_status: i32,
    pub resolve_bug: i32,
    pub close_bug: i32,
    pub reopen_bug: i32,
    pub handle_bug: i32,
    pub assign_bug: i32,
    pub monitor_bug: i32,
    pub bugnote_add: i32,
    pub update_bugnote: i32,
    pub delete_bugnote: i32,
    pub delete_bug: i32,
    pub move_bug: i32,
    pub set_view_status: i32,
    pub set_bug_sticky: i32,
    pub view_private_bug: i32,
    pub view_private_bugnote: i32,
    pub manage_project: i32,
}

impl Default for WorkflowThresholds {
    fn default() -> Self {
        Self {
            report_bug: crate::models::ACCESS_REPORTER,
            update_bug: crate::models::ACCESS_UPDATER,
            update_bug_status: crate::models::ACCESS_UPDATER,
            resolve_bug: crate::models::ACCESS_DEVELOPER,
            close_bug: crate::models::ACCESS_MANAGER,
            reopen_bug: crate::models::ACCESS_DEVELOPER,
            handle_bug: crate::models::ACCESS_DEVELOPER,
            assign_bug: crate::models::ACCESS_DEVELOPER,
            monitor_bug: crate::models::ACCESS_VIEWER,
            bugnote_add: crate::models::ACCESS_REPORTER,
            update_bugnote: crate::models::ACCESS_MANAGER,
            delete_bugnote: crate::models::ACCESS_MANAGER,
            delete_bug: crate::models::ACCESS_MANAGER,
            move_bug: crate::models::ACCESS_DEVELOPER,
            set_view_status: crate::models::ACCESS_UPDATER,
            set_bug_sticky: crate::models::ACCESS_MANAGER,
            view_private_bug: crate::models::ACCESS_DEVELOPER,
            view_private_bugnote: crate::models::ACCESS_DEVELOPER,
            manage_project: crate::models::ACCESS_MANAGER,
        }
    }
}

pub struct ThresholdDescriptor {
    pub key: &'static str,
    pub label: &'static str,
    pub getter: fn(&WorkflowThresholds) -> i32,
    pub setter: fn(&mut WorkflowThresholds, i32),
}

impl WorkflowThresholds {
    pub fn descriptors() -> &'static [ThresholdDescriptor] {
        &[
            ThresholdDescriptor {
                key: "report_bug",
                label: "Report an issue",
                getter: |t| t.report_bug,
                setter: |t, v| t.report_bug = v,
            },
            ThresholdDescriptor {
                key: "update_bug",
                label: "Update an issue",
                getter: |t| t.update_bug,
                setter: |t, v| t.update_bug = v,
            },
            ThresholdDescriptor {
                key: "update_bug_status",
                label: "Update issue status",
                getter: |t| t.update_bug_status,
                setter: |t, v| t.update_bug_status = v,
            },
            ThresholdDescriptor {
                key: "resolve_bug",
                label: "Resolve an issue",
                getter: |t| t.resolve_bug,
                setter: |t, v| t.resolve_bug = v,
            },
            ThresholdDescriptor {
                key: "close_bug",
                label: "Close an issue",
                getter: |t| t.close_bug,
                setter: |t, v| t.close_bug = v,
            },
            ThresholdDescriptor {
                key: "reopen_bug",
                label: "Reopen an issue",
                getter: |t| t.reopen_bug,
                setter: |t, v| t.reopen_bug = v,
            },
            ThresholdDescriptor {
                key: "handle_bug",
                label: "Handle / be assigned an issue",
                getter: |t| t.handle_bug,
                setter: |t, v| t.handle_bug = v,
            },
            ThresholdDescriptor {
                key: "assign_bug",
                label: "Assign an issue",
                getter: |t| t.assign_bug,
                setter: |t, v| t.assign_bug = v,
            },
            ThresholdDescriptor {
                key: "monitor_bug",
                label: "Monitor an issue",
                getter: |t| t.monitor_bug,
                setter: |t, v| t.monitor_bug = v,
            },
            ThresholdDescriptor {
                key: "bugnote_add",
                label: "Add bugnote",
                getter: |t| t.bugnote_add,
                setter: |t, v| t.bugnote_add = v,
            },
            ThresholdDescriptor {
                key: "update_bugnote",
                label: "Update others' bugnotes",
                getter: |t| t.update_bugnote,
                setter: |t, v| t.update_bugnote = v,
            },
            ThresholdDescriptor {
                key: "delete_bugnote",
                label: "Delete others' bugnotes",
                getter: |t| t.delete_bugnote,
                setter: |t, v| t.delete_bugnote = v,
            },
            ThresholdDescriptor {
                key: "delete_bug",
                label: "Delete an issue",
                getter: |t| t.delete_bug,
                setter: |t, v| t.delete_bug = v,
            },
            ThresholdDescriptor {
                key: "move_bug",
                label: "Move an issue",
                getter: |t| t.move_bug,
                setter: |t, v| t.move_bug = v,
            },
            ThresholdDescriptor {
                key: "set_view_status",
                label: "Set issue view status (public/private)",
                getter: |t| t.set_view_status,
                setter: |t, v| t.set_view_status = v,
            },
            ThresholdDescriptor {
                key: "set_bug_sticky",
                label: "Set issue sticky",
                getter: |t| t.set_bug_sticky,
                setter: |t, v| t.set_bug_sticky = v,
            },
            ThresholdDescriptor {
                key: "view_private_bug",
                label: "View private issues",
                getter: |t| t.view_private_bug,
                setter: |t, v| t.view_private_bug = v,
            },
            ThresholdDescriptor {
                key: "view_private_bugnote",
                label: "View private bugnotes",
                getter: |t| t.view_private_bugnote,
                setter: |t, v| t.view_private_bugnote = v,
            },
            ThresholdDescriptor {
                key: "manage_project",
                label: "Manage project settings",
                getter: |t| t.manage_project,
                setter: |t, v| t.manage_project = v,
            },
        ]
    }
}

/// Allowed status transitions, minimum access per target status, and dependency-blocking flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkflowTransitions {
    pub transitions: BTreeMap<i32, Vec<i32>>,
    pub status_min_access: BTreeMap<i32, i32>,
    pub allow_close_with_open_children: bool,
}

impl Default for WorkflowTransitions {
    fn default() -> Self {
        let mut transitions = BTreeMap::new();
        let all_open_and_close = [10, 20, 30, 40, 50, 80, 90];
        for s in [10, 20, 30, 40, 50, 80] {
            let targets: Vec<i32> = all_open_and_close
                .iter()
                .copied()
                .filter(|&t| t != s)
                .collect();
            transitions.insert(s, targets);
        }
        transitions.insert(90, vec![20]);

        let mut status_min_access = BTreeMap::new();
        status_min_access.insert(10, crate::models::ACCESS_UPDATER);
        status_min_access.insert(20, crate::models::ACCESS_UPDATER);
        status_min_access.insert(30, crate::models::ACCESS_UPDATER);
        status_min_access.insert(40, crate::models::ACCESS_UPDATER);
        status_min_access.insert(50, crate::models::ACCESS_UPDATER);
        status_min_access.insert(80, crate::models::ACCESS_DEVELOPER);
        status_min_access.insert(90, crate::models::ACCESS_MANAGER);

        Self {
            transitions,
            status_min_access,
            allow_close_with_open_children: true,
        }
    }
}

impl WorkflowTransitions {
    pub fn is_transition_allowed(&self, from_status: i32, to_status: i32) -> bool {
        if from_status == to_status {
            return true;
        }
        self.transitions
            .get(&from_status)
            .map(|allowed| allowed.contains(&to_status))
            .unwrap_or(false)
    }

    pub fn min_access_for_status(
        &self,
        from_status: i32,
        to_status: i32,
        thresholds: &WorkflowThresholds,
    ) -> i32 {
        let base = if let Some(&lvl) = self.status_min_access.get(&to_status) {
            lvl
        } else {
            thresholds.update_bug_status
        };
        if to_status == 90 {
            base.max(thresholds.close_bug)
                .max(thresholds.update_bug_status)
        } else if to_status == 80 {
            base.max(thresholds.resolve_bug)
                .max(thresholds.update_bug_status)
        } else if from_status >= 80 && to_status < 80 {
            base.max(thresholds.reopen_bug)
                .max(thresholds.update_bug_status)
        } else {
            base.max(thresholds.update_bug_status)
        }
    }
}

/// Per-event email notification recipient rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmailEventRule {
    pub reporter: bool,
    pub handler: bool,
    pub monitor: bool,
    pub bugnotes: bool,
    pub threshold_min: i32,
    pub threshold_max: i32,
}

impl Default for EmailEventRule {
    fn default() -> Self {
        Self {
            reporter: true,
            handler: true,
            monitor: true,
            bugnotes: false,
            threshold_min: 100, // > 90 means no blanket access-level broadcast by default
            threshold_max: 90,
        }
    }
}

/// Project-scoped matrix of email notification rules per event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmailNotificationMatrix {
    pub events: BTreeMap<String, EmailEventRule>,
}

impl Default for EmailNotificationMatrix {
    fn default() -> Self {
        let mut events = BTreeMap::new();
        for &(key, _) in EMAIL_NOTIFICATION_EVENTS {
            let rule = if key == "priority" {
                EmailEventRule {
                    reporter: false,
                    handler: false,
                    monitor: false,
                    bugnotes: false,
                    threshold_min: 100,
                    threshold_max: 90,
                }
            } else {
                EmailEventRule::default()
            };
            events.insert(key.to_string(), rule);
        }
        Self { events }
    }
}

impl EmailNotificationMatrix {
    pub fn rule_for(&self, event: &str) -> EmailEventRule {
        self.events.get(event).cloned().unwrap_or_else(|| {
            if event == "priority" {
                EmailEventRule {
                    reporter: false,
                    handler: false,
                    monitor: false,
                    bugnotes: false,
                    threshold_min: 100,
                    threshold_max: 90,
                }
            } else {
                EmailEventRule::default()
            }
        })
    }
}
