//! Custom lists screen: create, rename, delete, reorder titles, and share/import as JSON.

use dioxus::core::spawn_forever;
use dioxus::prelude::*;

use cue_core::{TitleId, TitleKind, export_custom_list_json, parse_custom_list_json};

use crate::app::Route;
use crate::clock::{local_today, now_utc};
use crate::components::list_pane::DesktopListPane;
use crate::components::poster::Poster;
use crate::components::status_banner::{ErrorBanner, OfflineBanner};
use crate::state::AppState;
use crate::transfer::trigger_download;

fn title_route_parts(id: TitleId) -> (String, u64) {
    let kind = match id.kind {
        TitleKind::Tv => "tv".to_string(),
        TitleKind::Movie => "movie".to_string(),
    };
    (kind, id.tmdb_id)
}

fn list_share_filename(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let prefix = if slug.is_empty() {
        "list".to_string()
    } else {
        slug
    };
    format!("cue-list-{prefix}-{}.json", local_today())
}

#[component]
pub fn ListsScreen() -> Element {
    let mut state = use_context::<AppState>();
    let mut new_name = use_signal(String::new);
    let mut renaming_id = use_signal(|| None::<String>);
    let mut rename_draft = use_signal(String::new);
    let mut deleting_id = use_signal(|| None::<String>);
    let mut list_notice = use_signal(|| None::<String>);
    let mut list_error = use_signal(|| None::<String>);

    let lists = state.custom_lists.read().clone();
    let titles_map = state.titles.read();
    let tracked_map = state.tracked.read();
    let available_titles: Vec<_> = tracked_map
        .keys()
        .filter_map(|id| titles_map.get(id).cloned())
        .collect();

    let on_import_list = move |evt: FormEvent| {
        list_notice.set(None);
        list_error.set(None);
        let Some(file) = evt.files().into_iter().next() else {
            return;
        };
        let filename = file.name();
        let mut st = state;
        spawn_forever(async move {
            let Ok(content) = file.read_string().await else {
                list_error.set(Some(format!("Couldn’t read “{filename}”.")));
                return;
            };
            let parsed = match parse_custom_list_json(&content) {
                Ok(share) => share,
                Err(err) => {
                    list_error.set(Some(format!("Couldn’t import “{filename}”: {err}.")));
                    return;
                }
            };
            match st.import_shared_list(parsed).await {
                Ok(name) => list_notice.set(Some(format!("Imported list “{name}”."))),
                Err(err) => list_error.set(Some(err)),
            }
        });
    };

    rsx! {
        div { class: "cue-split-layout",
            div { class: "cue-split-list cue-split-list-desktop-only",
                DesktopListPane { active_id: None }
            }
            div { class: "cue-split-detail cue-split-detail-always",
                header { class: "cue-top-bar",
                    div {
                        h1 { class: "cue-page-title", "Custom lists" }
                        p { class: "cue-page-sub", "Organize titles into personal collections and share as JSON." }
                    }
                    label { class: "cue-btn cue-btn-sm cue-file-label",
                        "Import list"
                        input {
                            r#type: "file",
                            accept: ".json,application/json",
                            class: "cue-sr-only",
                            onchange: on_import_list,
                        }
                    }
                }

                OfflineBanner {}

                if let Some(msg) = list_notice.read().clone() {
                    div { class: "cue-notice", role: "status", "{msg}" }
                }
                if let Some(err) = list_error.read().clone() {
                    ErrorBanner {
                        message: err,
                        on_dismiss: move |_| list_error.set(None),
                    }
                }

                div { class: "cue-library-tools", style: "margin-bottom: 20px;",
                    input {
                        r#type: "text",
                        class: "cue-input",
                        aria_label: "New list name",
                        placeholder: "Create a list (e.g. Weekend Sci-Fi)…",
                        value: "{new_name}",
                        oninput: move |evt| new_name.set(evt.value()),
                    }
                    button {
                        r#type: "button",
                        class: "cue-btn cue-btn-accent",
                        disabled: new_name.read().trim().is_empty(),
                        onclick: move |_| {
                            let draft = new_name.peek().clone();
                            if state.create_list(&draft, None).is_some() {
                                new_name.set(String::new());
                            }
                        },
                        "Create list"
                    }
                }

                if lists.is_empty() {
                    div { class: "cue-empty",
                        p { "No custom lists yet. Create one above, or import a shared list JSON file." }
                    }
                } else {
                    div { style: "display: flex; flex-direction: column; gap: 18px;",
                        for list in lists {
                            {
                                let list_id = list.id.clone();
                                let list_name = list.name.clone();
                                let item_count = list.items.len();
                                let is_renaming = renaming_id.read().as_deref() == Some(list_id.as_str());
                                let is_deleting = deleting_id.read().as_deref() == Some(list_id.as_str());
                                let list_for_export = list.clone();
                                let not_in_list: Vec<_> = available_titles
                                    .iter()
                                    .filter(|t| !list.items.contains(&t.id()))
                                    .cloned()
                                    .collect();
                                rsx! {
                                    section { key: "{list_id}", class: "cue-card-box",
                                        if is_renaming {
                                            div { class: "cue-library-tools", style: "margin-bottom: 10px;",
                                                input {
                                                    r#type: "text",
                                                    class: "cue-input",
                                                    aria_label: "Rename list",
                                                    value: "{rename_draft}",
                                                    oninput: move |evt| rename_draft.set(evt.value()),
                                                }
                                                div { style: "display: flex; gap: 6px;",
                                                    button {
                                                        r#type: "button",
                                                        class: "cue-btn cue-btn-accent cue-btn-sm",
                                                        onclick: {
                                                            let lid = list_id.clone();
                                                            move |_| {
                                                                let next_name = rename_draft.peek().clone();
                                                                state.rename_list(&lid, &next_name);
                                                                renaming_id.set(None);
                                                            }
                                                        },
                                                        "Save"
                                                    }
                                                    button {
                                                        r#type: "button",
                                                        class: "cue-btn cue-btn-ghost cue-btn-sm",
                                                        onclick: move |_| renaming_id.set(None),
                                                        "Cancel"
                                                    }
                                                }
                                            }
                                        } else {
                                            div { class: "cue-notice-row", style: "flex-wrap: wrap; margin-bottom: 10px;",
                                                div {
                                                    h2 { style: "font-size: var(--fs-20);", "{list_name}" }
                                                    span { class: "cue-page-sub cue-num", "{item_count} titles" }
                                                }
                                                div { style: "display: flex; gap: 6px; flex-wrap: wrap;",
                                                    button {
                                                        r#type: "button",
                                                        class: "cue-btn cue-btn-sm",
                                                        onclick: {
                                                            let lname = list_name.clone();
                                                            let lobj = list_for_export.clone();
                                                            move |_| {
                                                                match export_custom_list_json(&lobj, &state.titles.read(), now_utc()) {
                                                                    Ok(json) => {
                                                                        let fname = list_share_filename(&lname);
                                                                        match trigger_download(&fname, "application/json", &json) {
                                                                            Ok(()) => list_notice.set(Some(format!("Shared {fname}."))),
                                                                            Err(err) => list_error.set(Some(err)),
                                                                        }
                                                                    }
                                                                    Err(err) => list_error.set(Some(format!("Couldn’t export list ({err})."))),
                                                                }
                                                            }
                                                        },
                                                        "Share JSON"
                                                    }
                                                    button {
                                                        r#type: "button",
                                                        class: "cue-btn cue-btn-sm",
                                                        onclick: {
                                                            let lid = list_id.clone();
                                                            let lname = list_name.clone();
                                                            move |_| {
                                                                rename_draft.set(lname.clone());
                                                                renaming_id.set(Some(lid.clone()));
                                                            }
                                                        },
                                                        "Rename"
                                                    }
                                                    button {
                                                        r#type: "button",
                                                        class: "cue-btn cue-btn-danger cue-btn-sm",
                                                        onclick: {
                                                            let lid = list_id.clone();
                                                            move |_| deleting_id.set(Some(lid.clone()))
                                                        },
                                                        "Delete"
                                                    }
                                                }
                                            }
                                        }

                                        if is_deleting {
                                            div { class: "cue-notice cue-danger-box", role: "alertdialog",
                                                div { class: "cue-notice-row", style: "flex-wrap: wrap;",
                                                    span { "Delete “{list_name}”?" }
                                                    div { style: "display: flex; gap: 6px;",
                                                        button {
                                                            r#type: "button",
                                                            class: "cue-btn cue-btn-danger cue-btn-sm",
                                                            onclick: {
                                                                let lid = list_id.clone();
                                                                move |_| {
                                                                    state.delete_list(&lid);
                                                                    deleting_id.set(None);
                                                                }
                                                            },
                                                            "Confirm delete"
                                                        }
                                                        button {
                                                            r#type: "button",
                                                            class: "cue-btn cue-btn-sm",
                                                            onclick: move |_| deleting_id.set(None),
                                                            "Cancel"
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        if !not_in_list.is_empty() {
                                            select {
                                                class: "cue-select",
                                                aria_label: format!("Add title to {list_name}"),
                                                style: "margin-bottom: 10px;",
                                                onchange: {
                                                    let lid = list_id.clone();
                                                    move |evt| {
                                                        let val = evt.value();
                                                        if let Some((k, id_str)) = val.split_once(':')
                                                            && let Ok(num) = id_str.parse::<u64>()
                                                        {
                                                            let kind = if k == "tv" { TitleKind::Tv } else { TitleKind::Movie };
                                                            state.add_to_list(&lid, TitleId::new(kind, num));
                                                        }
                                                    }
                                                },
                                                option { value: "", selected: true, "+ Add a tracked title to this list…" }
                                                for candidate in not_in_list {
                                                    {
                                                        let cid = candidate.id();
                                                        let prefix = if cid.kind == TitleKind::Tv { "tv" } else { "movie" };
                                                        let opt_val = format!("{prefix}:{}", cid.tmdb_id);
                                                        rsx! {
                                                            option { key: "{opt_val}", value: "{opt_val}", "{candidate.name}" }
                                                        }
                                                    }
                                                }
                                            }
                                        }

                                        if list.items.is_empty() {
                                            p { class: "cue-page-sub", "No titles in this list yet." }
                                        } else {
                                            div { class: "cue-list",
                                                for (idx, tid) in list.items.iter().copied().enumerate() {
                                                    {
                                                        let (kind_str, tmdb_id) = title_route_parts(tid);
                                                        let title_opt = titles_map.get(&tid).cloned();
                                                        let tname = title_opt
                                                            .as_ref()
                                                            .map(|t| t.name.clone())
                                                            .unwrap_or_else(|| format!("{kind_str} #{tmdb_id}"));
                                                        let poster = title_opt.as_ref().and_then(|t| t.poster_path.clone());
                                                        let tint = title_opt.as_ref().and_then(|t| t.tint.clone());
                                                        let lid_up = list_id.clone();
                                                        let lid_down = list_id.clone();
                                                        let lid_rm = list_id.clone();
                                                        rsx! {
                                                            div { key: "{list_id}-{kind_str}-{tmdb_id}", class: "cue-row",
                                                                Link {
                                                                    to: Route::TitleDetail { kind: kind_str, id: tmdb_id },
                                                                    class: "cue-row-main",
                                                                    Poster { title_id: tid, name: tname.clone(), poster_path: poster, tint }
                                                                    div { class: "cue-row-info",
                                                                        div { class: "cue-row-title", "{tname}" }
                                                                    }
                                                                }
                                                                div { style: "display: flex; gap: 4px; flex-shrink: 0;",
                                                                    button {
                                                                        r#type: "button",
                                                                        class: "cue-btn cue-btn-sm",
                                                                        aria_label: format!("Move {tname} up"),
                                                                        disabled: idx == 0,
                                                                        onclick: move |_| {
                                                                            if idx > 0 {
                                                                                state.move_list_item_at(&lid_up, idx, idx - 1);
                                                                            }
                                                                        },
                                                                        "↑"
                                                                    }
                                                                    button {
                                                                        r#type: "button",
                                                                        class: "cue-btn cue-btn-sm",
                                                                        aria_label: format!("Move {tname} down"),
                                                                        disabled: idx + 1 >= item_count,
                                                                        onclick: move |_| {
                                                                            if idx + 1 < item_count {
                                                                                state.move_list_item_at(&lid_down, idx, idx + 1);
                                                                            }
                                                                        },
                                                                        "↓"
                                                                    }
                                                                    button {
                                                                        r#type: "button",
                                                                        class: "cue-btn cue-btn-ghost cue-btn-sm",
                                                                        aria_label: format!("Remove {tname} from {list_name}"),
                                                                        onclick: move |_| state.remove_from_list(&lid_rm, tid),
                                                                        "×"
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
                }
            }
        }
    }
}
