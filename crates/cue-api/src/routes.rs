//! Request routing, strict input validation, CORS origin matching, and cache/TMDB URL builders.

use worker::Url;

use crate::error::ApiError;

pub const MAX_URL_LEN: usize = 512;
pub const MAX_QUERY_CHARS: usize = 100;
pub const MAX_QUERY_BYTES: usize = 256;
pub const MAX_TMDB_ID: u64 = 999_999_999;
pub const MAX_SEASON_NUMBER: u32 = 1_000;
pub const DEFAULT_ALLOWED_ORIGINS: &str = "https://cue-app-d2i.pages.dev";

/// Media kind accepted by `/api/title/{kind}/{id}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleKindParam {
    Tv,
    Movie,
}

impl TitleKindParam {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tv => "tv",
            Self::Movie => "movie",
        }
    }
}

/// Validated `cue-api` endpoint routes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiRoute {
    Health,
    Search { query: String },
    Title { kind: TitleKindParam, id: u64 },
    Providers { kind: TitleKindParam, id: u64 },
    Season { id: u64, season: u32 },
    Trending,
}

/// Parses and validates an incoming HTTP method and full request URL.
pub fn parse_route(method: &str, full_url: &str) -> Result<ApiRoute, ApiError> {
    if full_url.len() > MAX_URL_LEN {
        return Err(ApiError::request_too_large());
    }
    if method != "GET" {
        return Err(ApiError::method_not_allowed());
    }

    let url = Url::parse(full_url).map_err(|_| ApiError::invalid_query())?;
    let segments: Vec<&str> = url.path().split('/').collect();

    match segments.as_slice() {
        ["", "api", "health"] => Ok(ApiRoute::Health),
        ["", "api", "search"] => {
            let raw_q = url
                .query_pairs()
                .find(|(key, _)| key == "q")
                .map(|(_, val)| val.into_owned())
                .unwrap_or_default();
            let query = normalize_query(&raw_q)?;
            Ok(ApiRoute::Search { query })
        }
        ["", "api", "title", kind_str, id_str] => {
            let kind = parse_kind(kind_str)?;
            let id = parse_tmdb_id(id_str)?;
            Ok(ApiRoute::Title { kind, id })
        }
        ["", "api", "providers", kind_str, id_str] => {
            let kind = parse_kind(kind_str)?;
            let id = parse_tmdb_id(id_str)?;
            Ok(ApiRoute::Providers { kind, id })
        }
        ["", "api", "season", id_str, season_str] => {
            let id = parse_tmdb_id(id_str)?;
            let season = parse_season_number(season_str)?;
            Ok(ApiRoute::Season { id, season })
        }
        ["", "api", "trending"] => Ok(ApiRoute::Trending),
        _ => Err(ApiError::not_found()),
    }
}

/// Normalizes and validates the `q` parameter for `/api/search`.
pub fn normalize_query(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::missing_query());
    }
    if trimmed.chars().any(char::is_control) {
        return Err(ApiError::invalid_query());
    }
    if trimmed.chars().count() > MAX_QUERY_CHARS || trimmed.len() > MAX_QUERY_BYTES {
        return Err(ApiError::query_too_long());
    }
    Ok(trimmed.to_string())
}

fn parse_kind(raw: &str) -> Result<TitleKindParam, ApiError> {
    match raw {
        "tv" => Ok(TitleKindParam::Tv),
        "movie" => Ok(TitleKindParam::Movie),
        _ => Err(ApiError::invalid_kind()),
    }
}

fn parse_tmdb_id(raw: &str) -> Result<u64, ApiError> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ApiError::invalid_id());
    }
    let id: u64 = raw.parse().map_err(|_| ApiError::invalid_id())?;
    if id == 0 || id > MAX_TMDB_ID {
        return Err(ApiError::invalid_id());
    }
    Ok(id)
}

fn parse_season_number(raw: &str) -> Result<u32, ApiError> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ApiError::invalid_season());
    }
    let season: u32 = raw.parse().map_err(|_| ApiError::invalid_season())?;
    if season > MAX_SEASON_NUMBER {
        return Err(ApiError::invalid_season());
    }
    Ok(season)
}

/// Builds the upstream TMDB v3 URL for a validated [`ApiRoute`].
pub fn tmdb_url(base_url: &str, route: &ApiRoute) -> Result<Url, ApiError> {
    let base = base_url.trim().trim_end_matches('/');
    match route {
        ApiRoute::Search { query } => Url::parse_with_params(
            &format!("{base}/search/multi"),
            &[
                ("query", query.as_str()),
                ("include_adult", "false"),
                ("language", "en-US"),
                ("page", "1"),
            ],
        )
        .map_err(|_| ApiError::internal()),
        ApiRoute::Title { kind, id } => Url::parse_with_params(
            &format!("{base}/{}/{id}", kind.as_str()),
            &[
                ("language", "en-US"),
                ("append_to_response", "credits,watch/providers,external_ids"),
            ],
        )
        .map_err(|_| ApiError::internal()),
        ApiRoute::Providers { kind, id } => {
            Url::parse(&format!("{base}/{}/{id}/watch/providers", kind.as_str()))
                .map_err(|_| ApiError::internal())
        }
        ApiRoute::Season { id, season } => Url::parse_with_params(
            &format!("{base}/tv/{id}/season/{season}"),
            &[("language", "en-US")],
        )
        .map_err(|_| ApiError::internal()),
        ApiRoute::Trending => Url::parse_with_params(
            &format!("{base}/trending/all/week"),
            &[("language", "en-US")],
        )
        .map_err(|_| ApiError::internal()),
        ApiRoute::Health => Err(ApiError::internal()),
    }
}

/// Canonical edge Cache API key URL (`Cache::default()`), or `None` for non-cacheable routes.
pub fn cache_key_url(route: &ApiRoute) -> Option<String> {
    match route {
        ApiRoute::Search { query } => Url::parse_with_params(
            "https://cue-api.cache/v2/search",
            &[("q", query.to_lowercase().as_str())],
        )
        .ok()
        .map(|u| u.to_string()),
        ApiRoute::Title { kind, id } => Some(format!(
            "https://cue-api.cache/v3/title/{}/{id}",
            kind.as_str()
        )),
        ApiRoute::Providers { kind, id } => Some(format!(
            "https://cue-api.cache/v1/providers/{}/{id}",
            kind.as_str()
        )),
        ApiRoute::Season { id, season } => {
            Some(format!("https://cue-api.cache/v3/season/{id}/{season}"))
        }
        ApiRoute::Trending => Some("https://cue-api.cache/v2/trending/week".to_string()),
        ApiRoute::Health => None,
    }
}

/// KV cache key for high-reuse shared endpoints (`title`, `season`, `trending`).
///
/// Search is intentionally excluded from KV writes to preserve Cloudflare's free
/// 1,000 KV writes/day limit (`docs/decisions/0003-api-host.md`).
pub fn kv_cache_key(route: &ApiRoute) -> Option<String> {
    match route {
        ApiRoute::Title { kind, id } => Some(format!("title:v3:{}:{id}", kind.as_str())),
        ApiRoute::Providers { kind, id } => Some(format!("providers:v1:{}:{id}", kind.as_str())),
        ApiRoute::Season { id, season } => Some(format!("season:v3:{id}:{season}")),
        ApiRoute::Trending => Some("trending:v2:week".to_string()),
        ApiRoute::Health | ApiRoute::Search { .. } => None,
    }
}

/// Exact origin allowlist match against a comma-separated configuration string.
pub fn is_allowed_origin(origin: &str, allowed_csv: &str) -> bool {
    let candidate = origin.trim();
    if candidate.is_empty() {
        return false;
    }
    allowed_csv
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty() && *entry != "*")
        .any(|allowed| allowed == candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_valid_routes() {
        assert_eq!(
            parse_route("GET", "https://api.example/api/health"),
            Ok(ApiRoute::Health)
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/search?q=%20Severance%20"),
            Ok(ApiRoute::Search {
                query: "Severance".to_string()
            })
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/title/tv/95396"),
            Ok(ApiRoute::Title {
                kind: TitleKindParam::Tv,
                id: 95396
            })
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/title/movie/5072"),
            Ok(ApiRoute::Title {
                kind: TitleKindParam::Movie,
                id: 5072
            })
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/season/95396/0"),
            Ok(ApiRoute::Season {
                id: 95396,
                season: 0
            })
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/trending"),
            Ok(ApiRoute::Trending)
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/providers/tv/95396"),
            Ok(ApiRoute::Providers {
                kind: TitleKindParam::Tv,
                id: 95396
            })
        );
    }

    #[test]
    fn rejects_invalid_inputs_with_clear_4xx_errors() {
        assert_eq!(
            parse_route("POST", "https://api.example/api/trending")
                .unwrap_err()
                .status,
            405
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/search")
                .unwrap_err()
                .code,
            "missing_query"
        );
        let long_q = "a".repeat(101);
        assert_eq!(
            parse_route("GET", &format!("https://api.example/api/search?q={long_q}"))
                .unwrap_err()
                .code,
            "query_too_long"
        );
        let oversized_url = format!("https://api.example/api/search?q={}", "a".repeat(520));
        assert_eq!(
            parse_route("GET", &oversized_url).unwrap_err().code,
            "request_too_large"
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/search?q=hi%0Athere")
                .unwrap_err()
                .code,
            "invalid_query"
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/title/book/1")
                .unwrap_err()
                .code,
            "invalid_kind"
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/title/tv/0")
                .unwrap_err()
                .code,
            "invalid_id"
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/title/tv/abc")
                .unwrap_err()
                .code,
            "invalid_id"
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/season/1/-1")
                .unwrap_err()
                .code,
            "invalid_season"
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/season/1/1001")
                .unwrap_err()
                .code,
            "invalid_season"
        );
        assert_eq!(
            parse_route("GET", "https://api.example/api/title/tv/1/extra")
                .unwrap_err()
                .status,
            404
        );
    }

    #[test]
    fn enforces_exact_cors_allowlist() {
        let allowed = "https://cue-app-d2i.pages.dev, http://127.0.0.1:8080";
        assert!(is_allowed_origin("https://cue-app-d2i.pages.dev", allowed));
        assert!(is_allowed_origin("http://127.0.0.1:8080", allowed));
        assert!(!is_allowed_origin("https://evil.example", allowed));
        assert!(!is_allowed_origin(
            "https://cue-app-d2i.pages.dev.evil.com",
            allowed
        ));
        assert!(!is_allowed_origin("https://anything.example", "*"));
        assert!(!is_allowed_origin("", allowed));
    }

    #[test]
    fn excludes_search_from_kv_cache_keys() {
        let search = ApiRoute::Search {
            query: "Severance".into(),
        };
        assert!(cache_key_url(&search).is_some());
        assert_eq!(kv_cache_key(&search), None);

        let title = ApiRoute::Title {
            kind: TitleKindParam::Tv,
            id: 95396,
        };
        assert_eq!(kv_cache_key(&title).as_deref(), Some("title:v3:tv:95396"));
    }
}
