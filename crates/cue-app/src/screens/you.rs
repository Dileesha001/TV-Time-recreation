//! You tab: settings, JSON/CSV export & import preview, delete all data, credits, and dev seed.

use dioxus::prelude::*;

use cue_core::{
    CueExport, ImportMode, ImportReport, ThemePreference, export_store_to_csv,
    export_store_to_json, import_into_store, parse_export_json, preview_import,
};

use crate::app::Route;
use crate::clock::{local_today, now_utc};
use crate::components::status_banner::{ErrorBanner, OfflineBanner};
use crate::import_session::has_resumable_import_session;
use crate::pwa::{InstallStatus, trigger_install_prompt};
use crate::state::AppState;
use crate::transfer::{csv_backup_filename, json_backup_filename, trigger_download};

const REGIONS: [(&str, &str); 15] = [
    ("US", "United States (US)"),
    ("GB", "United Kingdom (GB)"),
    ("CA", "Canada (CA)"),
    ("AU", "Australia (AU)"),
    ("LK", "Sri Lanka (LK)"),
    ("DE", "Germany (DE)"),
    ("FR", "France (FR)"),
    ("IN", "India (IN)"),
    ("JP", "Japan (JP)"),
    ("BR", "Brazil (BR)"),
    ("ES", "Spain (ES)"),
    ("IT", "Italy (IT)"),
    ("NL", "Netherlands (NL)"),
    ("SE", "Sweden (SE)"),
    ("NZ", "New Zealand (NZ)"),
];

#[derive(Clone, PartialEq)]
struct PendingImport {
    filename: String,
    export: CueExport,
    mode: ImportMode,
    report: ImportReport,
}

#[component]
pub fn YouScreen() -> Element {
    let mut state = use_context::<AppState>();
    let settings = state.settings.read().clone();
    let tracked_count = state.tracked.read().len();
    let watched_count = state.watched.read().len();
    let global_error = state.last_error.read().clone();

    let mut transfer_status = use_signal(|| None::<String>);
    let mut transfer_error = use_signal(|| None::<String>);
    let mut pending_import = use_signal(|| None::<PendingImport>);
    let mut confirm_delete = use_signal(|| false);

    #[cfg(debug_assertions)]
    let mut seeding_demo = use_signal(|| false);

    let export_json = move |_| {
        transfer_error.set(None);
        transfer_status.set(None);
        let store = state.store.read().clone();
        spawn(async move {
            match export_store_to_json(&store, now_utc()).await {
                Ok(json) => {
                    let filename = json_backup_filename(local_today());
                    match trigger_download(&filename, "application/json", &json) {
                        Ok(()) => {
                            state.record_export_now();
                            transfer_status.set(Some(format!("Saved {filename}.")));
                        }
                        Err(err) => transfer_error.set(Some(err)),
                    }
                }
                Err(err) => transfer_error.set(Some(format!("Couldn’t export JSON ({err})."))),
            }
        });
    };

    let export_csv = move |_| {
        transfer_error.set(None);
        transfer_status.set(None);
        let store = state.store.read().clone();
        spawn(async move {
            match export_store_to_csv(&store).await {
                Ok(csv) => {
                    let filename = csv_backup_filename(local_today());
                    match trigger_download(&filename, "text/csv;charset=utf-8", &csv) {
                        Ok(()) => {
                            state.record_export_now();
                            transfer_status.set(Some(format!("Saved {filename}.")));
                        }
                        Err(err) => transfer_error.set(Some(err)),
                    }
                }
                Err(err) => transfer_error.set(Some(format!("Couldn’t export CSV ({err})."))),
            }
        });
    };

    let on_pick_import = move |evt: FormEvent| {
        transfer_error.set(None);
        transfer_status.set(None);
        let files = evt.files();
        let Some(file) = files.into_iter().next() else {
            return;
        };
        let filename = file.name();
        let store = state.store.read().clone();
        spawn(async move {
            let content = match file.read_string().await {
                Ok(text) => text,
                Err(err) => {
                    transfer_error.set(Some(format!("Couldn’t read “{filename}” ({err}).")));
                    return;
                }
            };
            let parsed = match parse_export_json(&content) {
                Ok(data) => data,
                Err(err) => {
                    transfer_error.set(Some(format!(
                        "Couldn’t open “{filename}”: {err}. Select a Cue JSON backup file."
                    )));
                    return;
                }
            };
            let mode = ImportMode::MergeKeepExisting;
            match preview_import(&store, &parsed, mode).await {
                Ok(report) => {
                    pending_import.set(Some(PendingImport {
                        filename,
                        export: parsed,
                        mode,
                        report,
                    }));
                }
                Err(err) => {
                    transfer_error.set(Some(format!("Couldn’t preview import ({err}).")));
                }
            }
        });
    };

    let switch_import_mode = move |new_mode: ImportMode| {
        let Some(current) = pending_import.peek().clone() else {
            return;
        };
        let store = state.store.read().clone();
        let export = current.export.clone();
        let filename = current.filename;
        spawn(async move {
            match preview_import(&store, &export, new_mode).await {
                Ok(report) => {
                    pending_import.set(Some(PendingImport {
                        filename,
                        export,
                        mode: new_mode,
                        report,
                    }));
                }
                Err(err) => transfer_error.set(Some(format!("Couldn’t update preview ({err})."))),
            }
        });
    };

    let apply_pending_import = move |_| {
        let Some(pending) = pending_import.peek().clone() else {
            return;
        };
        transfer_error.set(None);
        let store = state.store.read().clone();
        let mut st = state;
        spawn(async move {
            match import_into_store(&store, &pending.export, pending.mode).await {
                Ok(report) => {
                    st.reload_from_store().await;
                    pending_import.set(None);
                    transfer_status.set(Some(format!(
                        "Imported {} titles and {} watch entries ({} skipped).",
                        report.titles_added,
                        report.watched_added,
                        report.titles_skipped + report.watched_skipped
                    )));
                }
                Err(err) => {
                    transfer_error.set(Some(format!("Couldn’t complete import ({err}).")));
                }
            }
        });
    };

    let current_theme = settings.theme;
    let current_region = settings.region.clone();
    let quiet_mode = settings.quiet_mode;
    let last_exported_label = settings
        .last_exported_at
        .map(|ts| format!("Last backup: {}.", ts.format("%Y-%m-%d")));
    let pwa_status = *state.pwa.read();
    let storage_health = *state.storage_health.read();
    let storage_persisted_label = match storage_health.persisted {
        Some(true) => "Persistent device storage: enabled.",
        Some(false) => "Browser storage is temporary; export backups periodically.",
        None => "Stored locally in browser IndexedDB.",
    };

    rsx! {
        header { class: "cue-top-bar",
            h1 { class: "cue-page-title", "You" }
            Link { to: Route::About {}, class: "cue-text-link", "About" }
        }

        OfflineBanner {}

        if let Some(err) = global_error {
            ErrorBanner {
                message: err,
                on_dismiss: move |_| state.clear_error(),
            }
        }

        section { style: "margin-bottom: 24px;",
            h2 { class: "cue-section-heading", "Appearance" }
            div { style: "display: flex; gap: 8px; flex-wrap: wrap;",
                for (pref, label) in [
                    (ThemePreference::System, "System"),
                    (ThemePreference::Dark, "Dark (Harbor)"),
                    (ThemePreference::Light, "Light (Paper)"),
                ] {
                    {
                        let active = current_theme == pref;
                        let class = if active { "cue-btn cue-btn-accent" } else { "cue-btn" };
                        rsx! {
                            button {
                                key: "{label}",
                                r#type: "button",
                                aria_pressed: if active { "true" } else { "false" },
                                class: "{class}",
                                onclick: move |_| state.set_theme(pref),
                                "{label}"
                            }
                        }
                    }
                }
            }
        }

        section { style: "margin-bottom: 24px;",
            h2 { class: "cue-section-heading", "Preferences" }
            div { style: "display: flex; flex-direction: column; gap: 14px;",
                label { style: "display: flex; flex-direction: column; gap: 6px;",
                    span { class: "cue-page-sub", style: "margin-top: 0;", "Region" }
                    select {
                        class: "cue-select",
                        aria_label: "Region",
                        value: "{current_region}",
                        onchange: move |evt| state.set_region(evt.value()),
                        for (code, label) in REGIONS {
                            option {
                                key: "{code}",
                                value: "{code}",
                                selected: current_region == code,
                                "{label}"
                            }
                        }
                    }
                }

                div { class: "cue-setting-row",
                    div {
                        div { style: "font-weight: 600;", "Quiet mode" }
                        p { class: "cue-page-sub", style: "margin-top: 2px;",
                            "Hides all optional prompts and hints."
                        }
                    }
                    button {
                        r#type: "button",
                        role: "switch",
                        aria_checked: if quiet_mode { "true" } else { "false" },
                        aria_label: "Quiet mode",
                        class: if quiet_mode { "cue-switch is-on" } else { "cue-switch" },
                        onclick: move |_| state.set_quiet_mode(!quiet_mode),
                        if quiet_mode { "On" } else { "Off" }
                    }
                }
            }
        }

        section { style: "margin-bottom: 24px;",
            h2 { class: "cue-section-heading", "Backup & restore" }
            if tracked_count == 0 && watched_count == 0 {
                p { class: "cue-page-sub", style: "margin-bottom: 8px;",
                    "Nothing saved on this device yet. Export anytime once you add shows, or import a Cue JSON backup."
                }
            } else {
                p { class: "cue-page-sub cue-num", style: "margin-bottom: 8px;",
                    "{tracked_count} tracked titles · {watched_count} watched entries stored locally."
                }
            }
            p { class: "cue-page-sub", style: "margin-bottom: 12px;",
                "{storage_persisted_label}"
                if let Some(ref exported_line) = last_exported_label {
                    " {exported_line}"
                }
            }

            div { style: "display: flex; gap: 8px; flex-wrap: wrap; align-items: center;",
                button {
                    r#type: "button",
                    class: "cue-btn",
                    onclick: export_json,
                    "Export JSON"
                }
                button {
                    r#type: "button",
                    class: "cue-btn",
                    onclick: export_csv,
                    "Export CSV"
                }
                label { class: "cue-btn cue-file-label",
                    "Import JSON"
                    input {
                        r#type: "file",
                        accept: ".json,application/json",
                        class: "cue-sr-only",
                        onchange: on_pick_import,
                    }
                }
            }

            if let Some(msg) = transfer_status.read().clone() {
                div { class: "cue-notice", role: "status", "{msg}" }
            }
            if let Some(err) = transfer_error.read().clone() {
                ErrorBanner {
                    message: err,
                    on_dismiss: move |_| transfer_error.set(None),
                }
            }

            if let Some(pending) = pending_import.read().clone() {
                div { class: "cue-card-box", style: "margin-top: 12px;",
                    div { style: "font-weight: 600; margin-bottom: 8px;",
                        "Import preview: {pending.filename}"
                    }
                    div { style: "display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 10px;",
                        button {
                            r#type: "button",
                            class: if pending.mode == ImportMode::MergeKeepExisting { "cue-btn cue-btn-accent cue-btn-sm" } else { "cue-btn cue-btn-sm" },
                            onclick: move |_| switch_import_mode(ImportMode::MergeKeepExisting),
                            "Merge (keep existing)"
                        }
                        button {
                            r#type: "button",
                            class: if pending.mode == ImportMode::Overwrite { "cue-btn cue-btn-accent cue-btn-sm" } else { "cue-btn cue-btn-sm" },
                            onclick: move |_| switch_import_mode(ImportMode::Overwrite),
                            "Replace all"
                        }
                    }
                    ul { class: "cue-preview-list cue-num",
                        li { "Titles: {pending.report.titles_added} to add, {pending.report.titles_skipped} skipped" }
                        li { "Episodes: {pending.report.episodes_added} to add, {pending.report.episodes_skipped} skipped" }
                        li { "Tracked list: {pending.report.tracked_added} to add, {pending.report.tracked_skipped} skipped" }
                        li { "Watch history: {pending.report.watched_added} to add, {pending.report.watched_skipped} skipped" }
                        if pending.report.feedback_added > 0 || pending.report.feedback_skipped > 0 {
                            li { "Episode notes & ratings: {pending.report.feedback_added} to add, {pending.report.feedback_skipped} skipped" }
                        }
                        if pending.report.season_feedback_added > 0 || pending.report.season_feedback_skipped > 0 {
                            li { "Season ratings: {pending.report.season_feedback_added} to add, {pending.report.season_feedback_skipped} skipped" }
                        }
                        if pending.report.lists_added > 0 || pending.report.lists_skipped > 0 {
                            li { "Custom lists: {pending.report.lists_added} to add, {pending.report.lists_skipped} skipped" }
                        }
                    }
                    div { style: "display: flex; gap: 8px; margin-top: 12px;",
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-accent",
                            onclick: apply_pending_import,
                            "Import now"
                        }
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-ghost",
                            onclick: move |_| pending_import.set(None),
                            "Cancel"
                        }
                    }
                }
            }
        }

        if !quiet_mode && matches!(pwa_status.install, InstallStatus::Available | InstallStatus::IosHint) {
            section { style: "margin-bottom: 24px;",
                h2 { class: "cue-section-heading", "Install app" }
                div { class: "cue-card-box",
                    if pwa_status.install == InstallStatus::Available {
                        p { class: "cue-page-sub", style: "margin-bottom: 10px;",
                            "Add Cue to your home screen for quick launch and offline access."
                        }
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-accent",
                            onclick: move |_| trigger_install_prompt(),
                            "Install Cue"
                        }
                    } else {
                        p { class: "cue-page-sub",
                            "To install Cue on iPhone or iPad, open Safari’s Share menu and choose “Add to Home Screen”."
                        }
                    }
                }
            }
        }

        section { style: "margin-bottom: 24px;",
            h2 { class: "cue-section-heading", "Tools & insights" }
            div { style: "display: flex; gap: 8px; flex-wrap: wrap;",
                Link { to: Route::Stats {}, class: "cue-btn", style: "display: inline-flex; align-items: center;",
                    "Watch stats"
                }
                Link { to: Route::Calendar {}, class: "cue-btn", style: "display: inline-flex; align-items: center;",
                    "Calendar"
                }
                Link { to: Route::Lists {}, class: "cue-btn", style: "display: inline-flex; align-items: center;",
                    "Custom lists"
                }
                Link { to: Route::Import {}, class: "cue-btn", style: "display: inline-flex; align-items: center;",
                    if has_resumable_import_session() {
                        "Resume import"
                    } else {
                        "Import history (TV Time, Trakt, CSV)"
                    }
                }
                Link { to: Route::Sync {}, class: "cue-btn", style: "display: inline-flex; align-items: center;",
                    "Encrypted sync & devices"
                }
            }
            if let Some(sync_badge) = state.sync_status.read().format_status_badge(
                crate::clock::now_utc().timestamp_millis(),
                *state.is_offline.read(),
                state.settings.read().quiet_mode,
            ) {
                p { class: "cue-page-sub", style: "margin-top: 8px;", role: "status",
                    "Sync status: {sync_badge}"
                }
            }
        }

        section { style: "margin-bottom: 24px;",
            h2 { class: "cue-section-heading", "Credits" }
            Link { to: Route::About {}, class: "cue-btn", style: "display: inline-flex; align-items: center;",
                "About & TMDB credits"
            }
        }

        {
            #[cfg(debug_assertions)]
            {
                let busy = *seeding_demo.read();
                rsx! {
                    section { style: "margin-bottom: 24px;",
                        h2 { class: "cue-section-heading", "Developer tools" }
                        button {
                            r#type: "button",
                            class: "cue-btn",
                            disabled: busy,
                            onclick: move |_| {
                                seeding_demo.set(true);
                                transfer_status.set(None);
                                transfer_error.set(None);
                                let mut st = state;
                                spawn(async move {
                                    match st.seed_demo_500().await {
                                        Ok(count) => transfer_status.set(Some(format!("Seeded {count} demo titles."))),
                                        Err(err) => transfer_error.set(Some(err)),
                                    }
                                    seeding_demo.set(false);
                                });
                            },
                            if busy { "Seeding 500 demo titles…" } else { "Seed 500 demo titles (dev)" }
                        }
                    }
                }
            }
            #[cfg(not(debug_assertions))]
            {
                rsx! {}
            }
        }

        section {
            h2 { class: "cue-section-heading", "Danger zone" }
            if !*confirm_delete.read() {
                button {
                    r#type: "button",
                    class: "cue-btn cue-btn-danger",
                    onclick: move |_| confirm_delete.set(true),
                    "Delete all data"
                }
            } else {
                div { class: "cue-card-box cue-danger-box", role: "alertdialog", aria_label: "Confirm delete all data",
                    p { style: "margin-bottom: 12px;",
                        "Delete all tracked titles, watch history, and settings on this device? This cannot be undone."
                    }
                    div { style: "display: flex; gap: 8px; flex-wrap: wrap;",
                        button {
                            r#type: "button",
                            class: "cue-btn cue-btn-danger",
                            onclick: move |_| {
                                let mut st = state;
                                spawn(async move {
                                    match st.delete_all_data().await {
                                        Ok(()) => {
                                            confirm_delete.set(false);
                                            pending_import.set(None);
                                            transfer_error.set(None);
                                            transfer_status.set(Some("All local data deleted.".to_string()));
                                        }
                                        Err(err) => {
                                            confirm_delete.set(false);
                                            transfer_error.set(Some(err));
                                        }
                                    }
                                });
                            },
                            "Confirm delete"
                        }
                        button {
                            r#type: "button",
                            class: "cue-btn",
                            onclick: move |_| confirm_delete.set(false),
                            "Cancel"
                        }
                    }
                }
            }
        }
    }
}
