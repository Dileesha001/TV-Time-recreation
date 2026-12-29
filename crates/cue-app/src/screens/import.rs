//! Resumable third-party import UI (TV Time, Trakt, Letterboxd, Generic CSV) with progress,
//! pause/resume across tab closes, dry-run conflict control, manual review, and failure report.

use std::collections::BTreeMap;

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use cue_core::{
    ConflictPolicy, ExternalIdSource, ExternalImportReport, ExternalLookupKey, ImportInput,
    ImportedTitleRecord, MAX_RESOLVE_BATCH_SIZE, MatchSource, RESOLVE_BATCH_SPACING_MS,
    ResolvedTitleMatch, TitleKind, TitleMatchOutcome, apply_external_import, dry_run_import,
    evaluate_title_year_candidates, match_against_local_store, parse_with_auto_detect,
};
use cue_tmdb::{TmdbFindResponse, map_find_match, map_movie_summary, map_tv_summary};

use crate::api::{ApiClient, ApiClientError};
use crate::app::Route;
use crate::clock::{local_today, now_utc};
use crate::components::status_banner::{COPY_OFFLINE, ErrorBanner, OfflineBanner};
use crate::import_session::{
    ImportPhase, ImportSessionState, clear_import_session, load_import_session, save_import_session,
};
use crate::local_cache::{
    CachedExternalResolution, load_external_id_cache, save_external_id_cache,
};
use crate::state::{AppState, sleep_ms_browser};
use crate::transfer::trigger_download;

fn lookup_for_record(rec: &ImportedTitleRecord) -> Option<ExternalLookupKey> {
    if let Some(imdb) = rec.external_ids.imdb_id.as_ref() {
        return Some(ExternalLookupKey {
            source: ExternalIdSource::ImdbId,
            id: imdb.clone(),
        });
    }
    rec.external_ids.tvdb_id.map(|tvdb| ExternalLookupKey {
        source: ExternalIdSource::TvdbId,
        id: tvdb.to_string(),
    })
}

fn match_source_for_lookup(source: ExternalIdSource) -> MatchSource {
    match source {
        ExternalIdSource::ImdbId => MatchSource::ImdbId,
        ExternalIdSource::TvdbId => MatchSource::TvdbId,
    }
}

fn resolve_from_find_response(
    rec: &ImportedTitleRecord,
    resp: &TmdbFindResponse,
    source: ExternalIdSource,
) -> Option<ResolvedTitleMatch> {
    let matches = map_find_match(resp, rec.kind);
    let title = matches.into_iter().next()?;
    Some(ResolvedTitleMatch {
        title,
        matched_via: match_source_for_lookup(source),
    })
}

fn refresh_dry_run_report(
    state: AppState,
    session_opt: Option<ImportSessionState>,
    mut report_sig: Signal<Option<ExternalImportReport>>,
) {
    let Some(session) = session_opt else {
        report_sig.set(None);
        return;
    };
    let store = state.store.read().clone();
    spawn_forever(async move {
        if let Ok(rep) = dry_run_import(
            &store,
            &session.batch,
            &session.resolutions,
            &session.candidates,
            &session.failure_reasons,
            session.conflict_policy,
        )
        .await
        {
            report_sig.set(Some(rep));
        }
    });
}

fn mutate_session_and_refresh(
    state: AppState,
    mut session_sig: Signal<Option<ImportSessionState>>,
    report_sig: Signal<Option<ExternalImportReport>>,
    update: impl FnOnce(&mut ImportSessionState),
) {
    let existing = session_sig.peek().clone();
    if let Some(mut s) = existing {
        update(&mut s);
        save_import_session(&s);
        session_sig.set(Some(s.clone()));
        refresh_dry_run_report(state, Some(s), report_sig);
    }
}

fn start_resolution_worker(
    state: AppState,
    mut session_sig: Signal<Option<ImportSessionState>>,
    mut pause_flag: Signal<bool>,
    mut error_sig: Signal<Option<String>>,
    report_sig: Signal<Option<ExternalImportReport>>,
) {
    pause_flag.set(false);
    error_sig.set(None);

    let Some(mut session) = session_sig.peek().clone() else {
        return;
    };
    session.phase = ImportPhase::Resolving;
    session.status_note = Some("Matching titles and watch history…".to_string());
    save_import_session(&session);
    session_sig.set(Some(session.clone()));

    let local_titles = state.titles.peek().clone();
    let api = ApiClient::default();

    spawn_forever(async move {
        let mut ext_cache = load_external_id_cache();
        let total = session.batch.records.len();

        while session.next_index < total {
            if *pause_flag.peek() {
                session.phase = ImportPhase::Paused;
                session.status_note = Some(format!(
                    "Paused at {} of {} titles.",
                    session.next_index, total
                ));
                save_import_session(&session);
                session_sig.set(Some(session));
                return;
            }

            if *state.is_offline.peek() {
                session.phase = ImportPhase::Paused;
                session.status_note = Some(format!(
                    "Paused while offline at {} of {} titles. Resume when back online.",
                    session.next_index, total
                ));
                save_import_session(&session);
                session_sig.set(Some(session));
                error_sig.set(Some(COPY_OFFLINE.to_string()));
                return;
            }

            // First resolve any consecutive records that match locally or in external ID cache.
            let mut progressed = false;
            while session.next_index < total {
                let rec = session.batch.records[session.next_index].clone();
                if session.resolutions.contains_key(&rec.source_key) {
                    session.next_index += 1;
                    progressed = true;
                    continue;
                }
                if let Some(local_match) = match_against_local_store(&rec, &local_titles) {
                    session
                        .resolutions
                        .insert(rec.source_key.clone(), local_match);
                    session.next_index += 1;
                    progressed = true;
                    continue;
                }
                if let Some(lookup) = lookup_for_record(&rec) {
                    let token = lookup.to_wire_token();
                    if let Some(cached) = ext_cache.get(&token) {
                        let resp = TmdbFindResponse {
                            movie_results: cached.movie_results.clone(),
                            tv_results: cached.tv_results.clone(),
                        };
                        if let Some(found) = resolve_from_find_response(&rec, &resp, lookup.source)
                        {
                            session.resolutions.insert(rec.source_key.clone(), found);
                            session.next_index += 1;
                            progressed = true;
                            continue;
                        }
                    }
                }
                break;
            }

            if progressed {
                save_import_session(&session);
                session_sig.set(Some(session.clone()));
            }
            if session.next_index >= total {
                break;
            }

            // Build up to 10 external ID lookups starting from `next_index`.
            let start = session.next_index;
            let mut batch_tokens: Vec<String> = Vec::new();
            let mut batch_records: Vec<usize> = Vec::new();
            let mut scan = start;

            while scan < total && batch_tokens.len() < MAX_RESOLVE_BATCH_SIZE {
                let rec = &session.batch.records[scan];
                if let Some(lookup) = lookup_for_record(rec) {
                    let token = lookup.to_wire_token();
                    if !ext_cache.contains_key(&token) {
                        if !batch_tokens.contains(&token) {
                            batch_tokens.push(token);
                        }
                        batch_records.push(scan);
                        scan += 1;
                        continue;
                    }
                }
                break;
            }

            let mut used_network = false;

            if !batch_tokens.is_empty() {
                used_network = true;
                match api.resolve_external_ids(&batch_tokens).await {
                    Ok(batch_resp) => {
                        let mut token_map: BTreeMap<String, TmdbFindResponse> = BTreeMap::new();
                        let mut token_errors: BTreeMap<String, String> = BTreeMap::new();
                        for item in batch_resp.results {
                            if let Some(err) = item.error {
                                token_errors.insert(item.query, err);
                            } else {
                                let entry = CachedExternalResolution {
                                    movie_results: item.movie_results.clone(),
                                    tv_results: item.tv_results.clone(),
                                };
                                ext_cache.insert(item.query.clone(), entry);
                                token_map.insert(
                                    item.query,
                                    TmdbFindResponse {
                                        movie_results: item.movie_results,
                                        tv_results: item.tv_results,
                                    },
                                );
                            }
                        }
                        save_external_id_cache(ext_cache.clone());

                        for idx in batch_records {
                            let rec = &session.batch.records[idx];
                            if let Some(lookup) = lookup_for_record(rec) {
                                let token = lookup.to_wire_token();
                                if let Some(find_resp) = token_map.get(&token) {
                                    if let Some(found) =
                                        resolve_from_find_response(rec, find_resp, lookup.source)
                                    {
                                        session.resolutions.insert(rec.source_key.clone(), found);
                                    } else {
                                        session.failure_reasons.insert(
                                            rec.source_key.clone(),
                                            format!(
                                                "No TMDB entry matched {} — try matching by title or review manually.",
                                                token
                                            ),
                                        );
                                    }
                                } else if let Some(err_code) = token_errors.get(&token) {
                                    session.failure_reasons.insert(
                                        rec.source_key.clone(),
                                        format!("External ID lookup failed ({err_code})."),
                                    );
                                }
                            }
                        }
                        session.next_index = scan;
                    }
                    Err(err @ (ApiClientError::Offline | ApiClientError::RateLimited { .. })) => {
                        session.phase = ImportPhase::Paused;
                        session.status_note = Some(format!(
                            "Paused at {} of {} titles ({}). Resume when ready.",
                            session.next_index,
                            total,
                            err.user_message()
                        ));
                        save_import_session(&session);
                        session_sig.set(Some(session));
                        error_sig.set(Some(err.user_message()));
                        return;
                    }
                    Err(err) => {
                        for idx in batch_records {
                            let rec = &session.batch.records[idx];
                            session
                                .failure_reasons
                                .insert(rec.source_key.clone(), err.user_message());
                        }
                        session.next_index = scan;
                    }
                }
            } else {
                // Fallback: single title + year search via `/api/search` + manual review candidates.
                let rec = session.batch.records[session.next_index].clone();
                if !rec.title.trim().is_empty() && !rec.title.starts_with("TVDB #") {
                    used_network = true;
                    match api.search(&rec.title).await {
                        Ok(search_resp) => {
                            let mut search_titles = Vec::new();
                            for item in &search_resp.results {
                                match item.media_type.as_deref() {
                                    Some("tv") => {
                                        if let Ok(t) = map_tv_summary(item) {
                                            search_titles.push(t);
                                        }
                                    }
                                    Some("movie") => {
                                        if let Ok(m) = map_movie_summary(item) {
                                            search_titles.push(m);
                                        }
                                    }
                                    _ => {}
                                }
                            }

                            match evaluate_title_year_candidates(&rec, &search_titles) {
                                TitleMatchOutcome::AutoMatched(found) => {
                                    session.resolutions.insert(rec.source_key.clone(), *found);
                                }
                                TitleMatchOutcome::NeedsManualReview { candidates, reason } => {
                                    session
                                        .candidates
                                        .insert(rec.source_key.clone(), candidates);
                                    session
                                        .failure_reasons
                                        .insert(rec.source_key.clone(), reason);
                                }
                                TitleMatchOutcome::NoCandidates { reason } => {
                                    session
                                        .failure_reasons
                                        .insert(rec.source_key.clone(), reason);
                                }
                            }
                        }
                        Err(
                            err @ (ApiClientError::Offline | ApiClientError::RateLimited { .. }),
                        ) => {
                            session.phase = ImportPhase::Paused;
                            session.status_note = Some(format!(
                                "Paused at {} of {} titles ({}). Resume when ready.",
                                session.next_index,
                                total,
                                err.user_message()
                            ));
                            save_import_session(&session);
                            session_sig.set(Some(session));
                            error_sig.set(Some(err.user_message()));
                            return;
                        }
                        Err(err) => {
                            session
                                .failure_reasons
                                .insert(rec.source_key.clone(), err.user_message());
                        }
                    }
                } else {
                    session.failure_reasons.insert(
                        rec.source_key.clone(),
                        "External ID did not match on TMDB and no title name was available."
                            .to_string(),
                    );
                }
                session.next_index += 1;
            }

            save_import_session(&session);
            session_sig.set(Some(session.clone()));

            if used_network && session.next_index < total && !*pause_flag.peek() {
                sleep_ms_browser(RESOLVE_BATCH_SPACING_MS as i32).await;
            }
        }

        session.phase = ImportPhase::Review;
        session.status_note = Some(format!(
            "Matching finished for all {} titles. Review matches and conflicts below.",
            total
        ));
        save_import_session(&session);
        session_sig.set(Some(session.clone()));
        refresh_dry_run_report(state, Some(session), report_sig);
    });
}

fn kind_badge(kind: Option<TitleKind>) -> &'static str {
    match kind {
        Some(TitleKind::Tv) => "TV",
        Some(TitleKind::Movie) => "Movie",
        None => "Title",
    }
}

/// Resumable third-party import page (`TV Time`, `Trakt`, `Letterboxd`, `Generic CSV`).
#[component]
pub fn ImportScreen() -> Element {
    let mut state = use_context::<AppState>();
    let global_error = state.last_error.read().clone();

    let mut session_sig = use_signal(load_import_session);
    let mut pause_flag = use_signal(|| false);
    let mut report_sig = use_signal(|| None::<ExternalImportReport>);
    let mut import_error = use_signal(|| None::<String>);
    let mut import_notice = use_signal(|| None::<String>);
    let mut hydrated_report = use_signal(|| false);

    // If a stored session is already in Review/Completed on mount, compute its dry-run report.
    {
        let sess_snapshot = session_sig.peek().clone();
        if !*hydrated_report.peek() {
            hydrated_report.set(true);
            if let Some(sess) = sess_snapshot
                && matches!(sess.phase, ImportPhase::Review | ImportPhase::Completed)
            {
                refresh_dry_run_report(state, Some(sess), report_sig);
            }
        }
    }

    let on_pick_file = move |evt: FormEvent| {
        import_error.set(None);
        import_notice.set(None);
        let files = evt.files();
        let Some(file) = files.into_iter().next() else {
            return;
        };
        let filename = file.name();
        spawn_forever(async move {
            let content = match file.read_string().await {
                Ok(text) => text,
                Err(err) => {
                    import_error.set(Some(format!("Couldn’t read “{filename}” ({err}).")));
                    return;
                }
            };
            let batch = match parse_with_auto_detect(&ImportInput {
                filename: &filename,
                content: &content,
            }) {
                Ok(parsed) => parsed,
                Err(err) => {
                    import_error.set(Some(err.to_string()));
                    return;
                }
            };
            let session = ImportSessionState::new(filename.clone(), batch);
            save_import_session(&session);
            session_sig.set(Some(session));
            report_sig.set(None);
            start_resolution_worker(state, session_sig, pause_flag, import_error, report_sig);
        });
    };

    let current_session = session_sig.read().clone();
    let current_report = report_sig.read().clone();

    rsx! {
        div { class: "cue-app-frame",
            header { class: "cue-top-bar",
                div {
                    h1 { class: "cue-page-title", "Import history" }
                    p { class: "cue-page-sub", "Bring your shows and movies from TV Time, Trakt, Letterboxd, or CSV." }
                }
                Link { to: Route::You {}, class: "cue-text-link", "Back to You" }
            }

            OfflineBanner {}

            if let Some(err) = global_error {
                ErrorBanner {
                    message: err,
                    on_dismiss: move |_| state.clear_error(),
                }
            }

            if let Some(err) = import_error.read().clone() {
                ErrorBanner {
                    message: err,
                    on_dismiss: move |_| import_error.set(None),
                }
            }

            if let Some(msg) = import_notice.read().clone() {
                div { class: "cue-notice", role: "status", "{msg}" }
            }

            section { class: "cue-card-box", style: "margin-bottom: 18px;",
                h2 { class: "cue-section-heading", "Choose export file" }
                p { class: "cue-page-sub", style: "margin-bottom: 10px;",
                    "Supports TV Time (tracking-prod-records-v2.csv or seen_episode.csv), Trakt (.json), Letterboxd (diary/watched/watchlist .csv), or generic CSV. Everything parses in your browser."
                }
                label { class: "cue-btn cue-btn-accent cue-file-label",
                    "Select export file (.csv / .json)"
                    input {
                        r#type: "file",
                        accept: ".csv,.json,.txt,text/csv,application/json",
                        class: "cue-sr-only",
                        onchange: on_pick_file,
                    }
                }
            }

            if let Some(sess) = current_session {
                {
                    let total = sess.total_records();
                    let processed = sess.processed_count();
                    let pct = (processed * 100).checked_div(total).unwrap_or(100);
                    let note = sess.status_note.clone();
                    let phase = sess.phase;
                    let policy = sess.conflict_policy;
                    let matched_count = sess.resolutions.len();
                    let skipped_parse_rows = sess.batch.skipped_rows.len();
                    rsx! {
                        section { class: "cue-card-box", style: "margin-bottom: 18px;",
                            div { class: "cue-notice-row", style: "flex-wrap: wrap; margin-bottom: 10px;",
                                div {
                                    strong { "{sess.batch.source_name}: {sess.filename}" }
                                    p { class: "cue-page-sub cue-num",
                                        "{processed} / {total} processed ({pct}%) · {matched_count} matched · {skipped_parse_rows} skipped parse rows"
                                    }
                                }
                                div { style: "display: flex; gap: 8px; flex-wrap: wrap;",
                                    if phase == ImportPhase::Resolving {
                                        button {
                                            r#type: "button",
                                            class: "cue-btn cue-btn-sm",
                                            onclick: move |_| pause_flag.set(true),
                                            "Pause"
                                        }
                                    } else if phase == ImportPhase::Paused {
                                        button {
                                            r#type: "button",
                                            class: "cue-btn cue-btn-accent cue-btn-sm",
                                            onclick: move |_| {
                                                start_resolution_worker(state, session_sig, pause_flag, import_error, report_sig);
                                            },
                                            "Resume import"
                                        }
                                        button {
                                            r#type: "button",
                                            class: "cue-btn cue-btn-sm",
                                            onclick: move |_| {
                                                mutate_session_and_refresh(
                                                    state,
                                                    session_sig,
                                                    report_sig,
                                                    |s| s.phase = ImportPhase::Review,
                                                );
                                            },
                                            "Review matched so far"
                                        }
                                    }
                                    button {
                                        r#type: "button",
                                        class: "cue-btn cue-btn-ghost cue-btn-sm",
                                        onclick: move |_| {
                                            pause_flag.set(true);
                                            clear_import_session();
                                            session_sig.set(None);
                                            report_sig.set(None);
                                            import_notice.set(None);
                                        },
                                        "Discard session"
                                    }
                                }
                            }

                            div { class: "cue-progress-track", style: "width: 100%; height: 8px;",
                                div { class: "cue-progress-fill", style: "width: {pct}%;" }
                            }

                            if let Some(msg) = note {
                                p { class: "cue-page-sub", style: "margin-top: 8px;", "{msg}" }
                            }
                        }

                        if matches!(phase, ImportPhase::Review | ImportPhase::Applying | ImportPhase::Completed)
                            && let Some(report) = current_report
                        {
                            {
                                let rep_txt = report.to_failure_report_text();
                                let rep_json = report.to_failure_report_json().unwrap_or_default();
                                let date_str = local_today().to_string();
                                let txt_name = format!("cue-import-failures-{date_str}.txt");
                                let json_name = format!("cue-import-failures-{date_str}.json");

                                rsx! {
                                    section { style: "margin-bottom: 18px;",
                                        h2 { class: "cue-section-heading", "Dry-run summary" }
                                        div { class: "cue-stats-grid",
                                            div { class: "cue-card-box cue-stat-card",
                                                span { class: "cue-page-sub", "Matched titles" }
                                                strong { class: "cue-stat-value cue-num", "{report.matched.len()}" }
                                                span { class: "cue-page-sub cue-num", "+{report.watches_to_add} watches ({report.watches_skipped_existing} already saved)" }
                                            }
                                            div { class: "cue-card-box cue-stat-card",
                                                span { class: "cue-page-sub", "Unmatched / Skipped" }
                                                strong { class: "cue-stat-value cue-num", "{report.unmatched.len()} / {report.skipped.len()}" }
                                                span { class: "cue-page-sub cue-num", "{report.conflicts.len()} field conflicts" }
                                            }
                                        }
                                    }

                                    if !report.conflicts.is_empty() {
                                        section { class: "cue-card-box", style: "margin-bottom: 18px;",
                                            h2 { class: "cue-section-heading", "Conflicts with your existing library ({report.conflicts.len()})" }
                                            p { class: "cue-page-sub", style: "margin-bottom: 10px;",
                                                "Your existing status, rating, and notes are kept safe by default unless you choose to overwrite them."
                                            }
                                            div { style: "display: flex; gap: 8px; flex-wrap: wrap; margin-bottom: 12px;",
                                                button {
                                                    r#type: "button",
                                                    class: if policy == ConflictPolicy::KeepExisting { "cue-btn cue-btn-accent cue-btn-sm" } else { "cue-btn cue-btn-sm" },
                                                    onclick: move |_| {
                                                        mutate_session_and_refresh(
                                                            state,
                                                            session_sig,
                                                            report_sig,
                                                            |s| s.conflict_policy = ConflictPolicy::KeepExisting,
                                                        );
                                                    },
                                                    "Keep existing data"
                                                }
                                                button {
                                                    r#type: "button",
                                                    class: if policy == ConflictPolicy::OverwriteExisting { "cue-btn cue-btn-danger cue-btn-sm" } else { "cue-btn cue-btn-sm" },
                                                    onclick: move |_| {
                                                        mutate_session_and_refresh(
                                                            state,
                                                            session_sig,
                                                            report_sig,
                                                            |s| s.conflict_policy = ConflictPolicy::OverwriteExisting,
                                                        );
                                                    },
                                                    "Overwrite conflicting fields"
                                                }
                                            }
                                            ul { class: "cue-preview-list",
                                                for conflict in report.conflicts.iter().take(20) {
                                                    li {
                                                        "{conflict.title_name} ({conflict.field}): keep “{conflict.existing_value}” vs incoming “{conflict.incoming_value}”"
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    if !report.unmatched.is_empty() {
                                        section { class: "cue-card-box", style: "margin-bottom: 18px;",
                                            h2 { class: "cue-section-heading", "Needs manual review ({report.unmatched.len()})" }
                                            div { style: "display: flex; flex-direction: column; gap: 12px;",
                                                for item in &report.unmatched {
                                                    {
                                                        let skey = item.source_key.clone();
                                                        let yr = item.year.map(|y| format!(" ({y})")).unwrap_or_default();
                                                        let kb = kind_badge(item.kind);
                                                        rsx! {
                                                            div { key: "{skey}", style: "border-top: 1px solid var(--hairline); padding-top: 10px;",
                                                                div {
                                                                    strong { "{kb}: {item.source_title}{yr}" }
                                                                    span { class: "cue-page-sub", style: "margin-left: 8px;", "{item.watch_count} watches" }
                                                                }
                                                                p { class: "cue-page-sub", "{item.reason}" }
                                                                if !item.candidates.is_empty() {
                                                                    div { style: "display: flex; gap: 6px; flex-wrap: wrap; margin-top: 6px;",
                                                                        for cand in &item.candidates {
                                                                            {
                                                                                let key_c = skey.clone();
                                                                                let cand_clone = cand.clone();
                                                                                let cand_yr = cand.first_air_date.map(|d| format!(" ({})", d.format("%Y"))).unwrap_or_default();
                                                                                rsx! {
                                                                                    button {
                                                                                        key: "{cand.tmdb_id}-{cand.name}",
                                                                                        r#type: "button",
                                                                                        class: "cue-btn cue-btn-sm",
                                                                                        onclick: move |_| {
                                                                                            mutate_session_and_refresh(
                                                                                                state,
                                                                                                session_sig,
                                                                                                report_sig,
                                                                                                |s| {
                                                                                                    s.resolutions.insert(
                                                                                                        key_c.clone(),
                                                                                                        ResolvedTitleMatch {
                                                                                                            title: cand_clone.clone(),
                                                                                                            matched_via: MatchSource::ManualPick,
                                                                                                        },
                                                                                                    );
                                                                                                },
                                                                                            );
                                                                                        },
                                                                                        "Match: {cand.name}{cand_yr}"
                                                                                    }
                                                                                }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }

                                    section { class: "cue-card-box",
                                        div { style: "display: flex; gap: 8px; flex-wrap: wrap; align-items: center;",
                                            if phase != ImportPhase::Completed {
                                                button {
                                                    r#type: "button",
                                                    class: "cue-btn cue-btn-accent",
                                                    disabled: report.matched.is_empty() || phase == ImportPhase::Applying,
                                                    onclick: move |_| {
                                                        let Some(mut s) = session_sig.peek().clone() else {
                                                            return;
                                                        };
                                                        s.phase = ImportPhase::Applying;
                                                        session_sig.set(Some(s.clone()));
                                                        let store = state.store.read().clone();
                                                        let mut st = state;
                                                        spawn_forever(async move {
                                                            match apply_external_import(
                                                                &store,
                                                                &s.batch,
                                                                &s.resolutions,
                                                                s.conflict_policy,
                                                                now_utc(),
                                                            )
                                                            .await
                                                            {
                                                                Ok(final_rep) => {
                                                                    st.reload_from_store().await;
                                                                    st.notify_local_data_changed();
                                                                    s.phase = ImportPhase::Completed;
                                                                    s.status_note = Some(format!(
                                                                        "Imported {} titles and {} watch entries.",
                                                                        final_rep.matched.len(),
                                                                        final_rep.watches_to_add
                                                                    ));
                                                                    save_import_session(&s);
                                                                    session_sig.set(Some(s));
                                                                    report_sig.set(Some(final_rep));
                                                                    import_notice.set(Some("Import complete. Unmatched items can still be downloaded below.".to_string()));
                                                                }
                                                                Err(err) => {
                                                                    s.phase = ImportPhase::Review;
                                                                    save_import_session(&s);
                                                                    session_sig.set(Some(s));
                                                                    import_error.set(Some(format!("Import failed ({err}).")));
                                                                }
                                                            }
                                                        });
                                                    },
                                                    "Import {report.matched.len()} matched titles"
                                                }
                                            }
                                            button {
                                                r#type: "button",
                                                class: "cue-btn cue-btn-sm",
                                                onclick: move |_| {
                                                    if let Err(err) = trigger_download(&txt_name, "text/plain;charset=utf-8", &rep_txt) {
                                                        import_error.set(Some(err));
                                                    } else {
                                                        import_notice.set(Some(format!("Downloaded {txt_name}.")));
                                                    }
                                                },
                                                "Download failure report (.txt)"
                                            }
                                            button {
                                                r#type: "button",
                                                class: "cue-btn cue-btn-sm",
                                                onclick: move |_| {
                                                    if let Err(err) = trigger_download(&json_name, "application/json", &rep_json) {
                                                        import_error.set(Some(err));
                                                    } else {
                                                        import_notice.set(Some(format!("Downloaded {json_name}.")));
                                                    }
                                                },
                                                "Download report (.json)"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
