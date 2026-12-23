use crate::auth::AuthContext;
use crate::models::{
    custom_field_column_id, default_columns_for_context, ColumnContext, CustomField,
    STANDARD_COLUMNS,
};
use crate::views::html_escape;
use crate::views::layout::render_layout;
use axum::response::Html;

#[allow(clippy::too_many_arguments)]
pub fn render_manage_columns_page(
    ctx: &AuthContext,
    selected_project_id: i64,
    accessible_custom_fields: &[CustomField],
    view_cols: &[String],
    print_cols: &[String],
    csv_cols: &[String],
    excel_cols: &[String],
    msg: Option<&str>,
    err: Option<&str>,
) -> Html<String> {
    let err_banner = err
        .map(|e| format!(r#"<div class="flash-error">{}</div>"#, html_escape(e)))
        .unwrap_or_default();

    let mut proj_opts = format!(
        r#"<option value="0" {}>{i18n_all_projects_my_default}</option>"#,
        if selected_project_id == 0 {
            "selected"
        } else {
            ""
        },
        i18n_all_projects_my_default = crate::views::locale::tr("All Projects (My Default)"),
    );
    for (proj, depth) in &ctx.visible_projects {
        let sel = if proj.id == selected_project_id {
            "selected"
        } else {
            ""
        };
        let indent = "&nbsp;&nbsp;".repeat(*depth);
        let prefix = if *depth > 0 { "» " } else { "" };
        proj_opts.push_str(&format!(
            r#"<option value="{}" {}>{}{}{}</option>"#,
            proj.id,
            sel,
            indent,
            prefix,
            html_escape(&proj.name)
        ));
    }

    let mut available_chips = String::new();
    let mut all_ids_preview = Vec::new();
    for (id, label) in STANDARD_COLUMNS {
        all_ids_preview.push((*id).to_string());
        available_chips.push_str(&format!(
            r#"<button type="button" class="reminder-badge cursor-pointer hover:bg-[#dcebf7] transition-colors" data-append-col="{}" title="Click to add {} to focused column list"><code>{}</code> <span class="text-gray-600">({})</span></button>"#,
            html_escape(id),
            html_escape(label),
            html_escape(id),
            html_escape(label)
        ));
    }
    for cf in accessible_custom_fields {
        let cf_col = custom_field_column_id(cf.id);
        all_ids_preview.push(cf_col.clone());
        available_chips.push_str(&format!(
            r#"<button type="button" class="reminder-badge cursor-pointer hover:bg-[#dcebf7] transition-colors" data-append-col="{}" title="Click to add Custom Field {} to focused column list"><code>{}</code> <span class="text-gray-600">({})</span></button>"#,
            html_escape(&cf_col),
            html_escape(&cf.name),
            html_escape(&cf_col),
            html_escape(&cf.name)
        ));
    }

    let def_view = default_columns_for_context(ColumnContext::View, selected_project_id).join(", ");
    let def_print =
        default_columns_for_context(ColumnContext::Print, selected_project_id).join(", ");
    let def_csv = default_columns_for_context(ColumnContext::Csv, selected_project_id).join(", ");
    let def_excel =
        default_columns_for_context(ColumnContext::Excel, selected_project_id).join(", ");
    let content = format!(
        r#"{err_banner}
        <div class="widget-box widget-color-blue2 mb-4">
            <div class="widget-header widget-header-small">
                <h4 class="widget-title lighter">
                    <i class="fa fa-columns" aria-hidden="true"></i> {i18n_manage_columns}
                </h4>
                <div class="widget-toolbar">
                    <a href="/view_all_bug_page" class="btn btn-white btn-round btn-sm">
                        <i class="fa fa-list-alt" aria-hidden="true"></i> {i18n_back_to_view_issues}
                    </a>
                </div>
            </div>
            <div class="widget-body">
                <div class="mb-3 pb-3 border-b border-gray-200 flex flex-wrap items-center gap-3">
                    <label for="columns_project_select" class="text-xs font-bold text-[#336199]">{i18n_project_scope}</label>
                    <select id="columns_project_select" data-reload-url="/account_manage_columns_page" class="select-auto">
                        {proj_opts}
                    </select>
                    <span class="text-xs text-gray-600">{i18n_configure_column_order_as_comma_sep}</span>
                </div>

                <div class="mb-4 p-3 bg-[#f9fbfc] border border-[#dcebf7] rounded-sm">
                    <div class="text-xs font-bold text-[#336199] mb-2">{i18n_available_column_ids} <span class="font-normal text-gray-500">(click any chip to append to focused field)</span></div>
                    <div class="flex flex-wrap gap-1.5 mb-2">{available_chips}</div>
                    <textarea readonly rows="2" class="w-full text-xs bg-white text-gray-700" aria-label="All available column IDs">{all_ids}</textarea>
                </div>

                <form id="manage-columns-form" method="POST" action="/account_manage_columns_update">
                    <input type="hidden" name="project_id" value="{selected_project_id}">
                    <table class="form-table form-table-left">
                        <tr>
                            <td class="label-col">{i18n_view_issues_columns}</td>
                            <td class="input-col">
                                <textarea name="view_issues_columns" id="view_issues_columns" rows="3" class="w-full text-xs" required>{view_cols}</textarea>
                                <div class="flex flex-wrap items-center justify-between gap-2 mt-1">
                                    <span class="text-xs text-gray-500">{i18n_displayed_in_the_view_issues_table}<code>#buglist</code>).</span>
                                    <button type="button" class="btn btn-white btn-round btn-sm" data-reset-cols-target="view_issues_columns" data-default-cols="{def_view}"><i class="fa fa-undo" aria-hidden="true"></i> {i18n_reset_to_defaults}</button>
                                </div>
                            </td>
                        </tr>
                        <tr>
                            <td class="label-col">{i18n_print_issues_columns}</td>
                            <td class="input-col">
                                <textarea name="print_issues_columns" id="print_issues_columns" rows="3" class="w-full text-xs" required>{print_cols}</textarea>
                                <div class="flex flex-wrap items-center justify-between gap-2 mt-1">
                                    <span class="text-xs text-gray-500">{i18n_saved_for_the_printer_friendly_view}</span>
                                    <button type="button" class="btn btn-white btn-round btn-sm" data-reset-cols-target="print_issues_columns" data-default-cols="{def_print}"><i class="fa fa-undo" aria-hidden="true"></i> {i18n_reset_to_defaults}</button>
                                </div>
                            </td>
                        </tr>
                        <tr>
                            <td class="label-col">{i18n_csv_export_columns}</td>
                            <td class="input-col">
                                <textarea name="csv_columns" id="csv_columns" rows="3" class="w-full text-xs" required>{csv_cols}</textarea>
                                <div class="flex flex-wrap items-center justify-between gap-2 mt-1">
                                    <span class="text-xs text-gray-500">{i18n_included_in} <code>/csv_export</code> {i18n_downloads}</span>
                                    <button type="button" class="btn btn-white btn-round btn-sm" data-reset-cols-target="csv_columns" data-default-cols="{def_csv}"><i class="fa fa-undo" aria-hidden="true"></i> {i18n_reset_to_defaults}</button>
                                </div>
                            </td>
                        </tr>
                        <tr>
                            <td class="label-col">{i18n_excel_export_columns}</td>
                            <td class="input-col">
                                <textarea name="excel_columns" id="excel_columns" rows="3" class="w-full text-xs" required>{excel_cols}</textarea>
                                <div class="flex flex-wrap items-center justify-between gap-2 mt-1">
                                    <span class="text-xs text-gray-500">{i18n_saved_for_excel_spreadsheetml_xml_e}</span>
                                    <button type="button" class="btn btn-white btn-round btn-sm" data-reset-cols-target="excel_columns" data-default-cols="{def_excel}"><i class="fa fa-undo" aria-hidden="true"></i> {i18n_reset_to_defaults}</button>
                                </div>
                            </td>
                        </tr>
                    </table>
                    <div class="mt-3 flex flex-wrap items-center gap-2">
                        <button type="submit" class="btn btn-primary btn-sm">
                            <i class="fa fa-save" aria-hidden="true"></i> {i18n_update_columns}
                        </button>
                    </div>
                </form>

                <div class="mt-3 pt-3 border-t border-gray-200">
                    <form method="POST" action="/account_manage_columns_reset" class="inline-form">
                        <input type="hidden" name="project_id" value="{selected_project_id}">
                        <button type="submit" class="btn btn-white btn-round btn-sm" data-confirm="Reset all column settings for this project scope to defaults?">
                            <i class="fa fa-undo" aria-hidden="true"></i> {i18n_reset_all_to_defaults}
                        </button>
                    </form>
                </div>
            </div>
        </div>"#,
        err_banner = err_banner,
        proj_opts = proj_opts,
        available_chips = available_chips,
        all_ids = html_escape(&all_ids_preview.join(", ")),
        selected_project_id = selected_project_id,
        view_cols = html_escape(&view_cols.join(", ")),
        print_cols = html_escape(&print_cols.join(", ")),
        csv_cols = html_escape(&csv_cols.join(", ")),
        excel_cols = html_escape(&excel_cols.join(", ")),
        def_view = html_escape(&def_view),
        def_print = html_escape(&def_print),
        def_csv = html_escape(&def_csv),
        def_excel = html_escape(&def_excel),
        i18n_manage_columns = crate::views::locale::tr("Manage Columns"),
        i18n_back_to_view_issues = crate::views::locale::tr("Back to View Issues"),
        i18n_project_scope = crate::views::locale::tr("Project Scope:"),
        i18n_configure_column_order_as_comma_sep = crate::views::locale::tr(
            "Configure column order as comma-separated IDs per output context."
        ),
        i18n_available_column_ids = crate::views::locale::tr("Available Column IDs"),
        i18n_view_issues_columns = crate::views::locale::tr("View Issues Columns"),
        i18n_displayed_in_the_view_issues_table =
            crate::views::locale::tr("Displayed in the View Issues table ("),
        i18n_reset_to_defaults = crate::views::locale::tr("Reset to Defaults"),
        i18n_print_issues_columns = crate::views::locale::tr("Print Issues Columns"),
        i18n_saved_for_the_printer_friendly_view =
            crate::views::locale::tr("Saved for the printer-friendly View Issues report."),
        i18n_csv_export_columns = crate::views::locale::tr("CSV Export Columns"),
        i18n_included_in = crate::views::locale::tr("Included in"),
        i18n_downloads = crate::views::locale::tr("downloads."),
        i18n_excel_export_columns = crate::views::locale::tr("Excel Export Columns"),
        i18n_saved_for_excel_spreadsheetml_xml_e =
            crate::views::locale::tr("Saved for Excel SpreadsheetML XML exports."),
        i18n_update_columns = crate::views::locale::tr("Update Columns"),
        i18n_reset_all_to_defaults = crate::views::locale::tr("Reset All to Defaults"),
    );

    render_layout("Manage Columns", ctx, msg, &content)
}

#[cfg(test)]
#[path = "columns_test.rs"]
mod tests;
