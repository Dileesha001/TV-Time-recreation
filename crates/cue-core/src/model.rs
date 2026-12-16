//! Core domain types for Cue.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

/// Whether a catalog title is a TV series or a movie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleKind {
    Tv,
    Movie,
}

/// Composite identifier for a title, preventing collisions between TV and movie TMDB IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TitleId {
    pub kind: TitleKind,
    pub tmdb_id: u64,
}

impl TitleId {
    /// Creates a [`TitleId`] from a kind and TMDB ID.
    pub const fn new(kind: TitleKind, tmdb_id: u64) -> Self {
        Self { kind, tmdb_id }
    }

    /// Creates a TV [`TitleId`].
    pub const fn tv(tmdb_id: u64) -> Self {
        Self::new(TitleKind::Tv, tmdb_id)
    }

    /// Creates a movie [`TitleId`].
    pub const fn movie(tmdb_id: u64) -> Self {
        Self::new(TitleKind::Movie, tmdb_id)
    }
}

/// Release/airing status reported for a title.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TitleStatus {
    ReturningSeries,
    InProduction,
    Planned,
    Ended,
    Canceled,
    Released,
    #[default]
    #[serde(other)]
    Unknown,
}

impl TitleStatus {
    /// Returns `true` when the title has permanently stopped airing new episodes.
    pub const fn is_ended(self) -> bool {
        matches!(self, Self::Ended | Self::Canceled)
    }
}

/// Watch provider (streaming, rent, or buy service) cached on a [`Title`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchProvider {
    pub name: String,
    #[serde(default)]
    pub logo_path: Option<String>,
}

/// Regional watch options (stream, rent, buy) sourced from TMDB/JustWatch.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RegionWatchProviders {
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub stream: Vec<WatchProvider>,
    #[serde(default)]
    pub rent: Vec<WatchProvider>,
    #[serde(default)]
    pub buy: Vec<WatchProvider>,
}

impl RegionWatchProviders {
    /// Returns `true` when there are no streaming, rental, or purchase providers in this region.
    pub fn is_empty(&self) -> bool {
        self.stream.is_empty() && self.rent.is_empty() && self.buy.is_empty()
    }
}

/// Main actor / cast credit attached to a [`Title`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastMember {
    pub name: String,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub profile_path: Option<String>,
}

/// Broadcasting network or production company credit attached to a [`Title`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanyCredit {
    pub name: String,
    #[serde(default)]
    pub logo_path: Option<String>,
}

/// Rich catalog metadata cached on [`Title`] for the Title Detail page.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TitleDetails {
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub imdb_id: Option<String>,
    #[serde(default)]
    pub imdb_rating_tenths: Option<u8>,
    #[serde(default)]
    pub imdb_vote_count: Option<u32>,
    #[serde(default)]
    pub tmdb_rating_tenths: Option<u8>,
    #[serde(default)]
    pub tmdb_vote_count: Option<u32>,
    #[serde(default)]
    pub directors: Vec<String>,
    #[serde(default)]
    pub creators: Vec<String>,
    #[serde(default)]
    pub networks: Vec<CompanyCredit>,
    #[serde(default)]
    pub cast: Vec<CastMember>,
    #[serde(default)]
    pub watch_providers: BTreeMap<String, RegionWatchProviders>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub runtime_minutes: Option<u32>,
}

impl TitleDetails {
    /// Returns `true` when all optional metadata fields on [`TitleDetails`] are empty.
    pub fn is_empty(&self) -> bool {
        self.overview.is_none()
            && self.imdb_id.is_none()
            && self.imdb_rating_tenths.is_none()
            && self.imdb_vote_count.is_none()
            && self.tmdb_rating_tenths.is_none()
            && self.tmdb_vote_count.is_none()
            && self.directors.is_empty()
            && self.creators.is_empty()
            && self.networks.is_empty()
            && self.cast.is_empty()
            && self.watch_providers.is_empty()
            && self.genres.is_empty()
            && self.runtime_minutes.is_none()
    }
}

/// Cached catalog metadata for a TV series or movie.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Title {
    pub tmdb_id: u64,
    pub kind: TitleKind,
    pub name: String,
    #[serde(default)]
    pub poster_path: Option<String>,
    #[serde(default)]
    pub status: TitleStatus,
    #[serde(default)]
    pub first_air_date: Option<NaiveDate>,
    #[serde(default)]
    pub tint: Option<String>,
    #[serde(default, skip_serializing_if = "TitleDetails::is_empty")]
    pub details: TitleDetails,
}

impl Title {
    /// Returns the composite [`TitleId`] for this title.
    pub const fn id(&self) -> TitleId {
        TitleId::new(self.kind, self.tmdb_id)
    }
}

/// Unique key identifying an episode within a title.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EpisodeKey {
    pub title_id: TitleId,
    pub season: u32,
    pub number: u32,
}

/// Cached creative crew credit (director or writer) attached to an [`Episode`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeCrewMember {
    pub name: String,
    pub job: String,
}

/// Cached guest star credit attached to an [`Episode`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeGuestStar {
    pub name: String,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub profile_path: Option<String>,
}

/// Cached metadata for a single episode of a TV series.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Episode {
    pub title_id: TitleId,
    pub season: u32,
    pub number: u32,
    pub name: String,
    #[serde(default)]
    pub air_date: Option<NaiveDate>,
    #[serde(default)]
    pub runtime: Option<u32>,
    #[serde(default)]
    pub overview: Option<String>,
    #[serde(default)]
    pub still_path: Option<String>,
    #[serde(default)]
    pub episode_type: Option<String>,
    #[serde(default)]
    pub tmdb_rating_tenths: Option<u8>,
    #[serde(default)]
    pub tmdb_vote_count: Option<u32>,
    #[serde(default)]
    pub crew: Vec<EpisodeCrewMember>,
    #[serde(default)]
    pub guest_stars: Vec<EpisodeGuestStar>,
}

impl Episode {
    /// Returns the [`EpisodeKey`] identifying this episode.
    pub const fn key(&self) -> EpisodeKey {
        EpisodeKey {
            title_id: self.title_id,
            season: self.season,
            number: self.number,
        }
    }

    /// Returns `true` for season 0 specials.
    pub const fn is_special(&self) -> bool {
        self.season == 0
    }
}

/// User-selected tracking status for a title in their library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackingState {
    Watching,
    Planned,
    Completed,
    Paused,
    Dropped,
}

/// User-selected mood / emotion tag for a single episode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EpisodeMood {
    LovedIt,
    Shocked,
    Funny,
    Emotional,
    Tense,
    Meh,
}

impl EpisodeMood {
    /// All mood choices in display order.
    pub const ALL: [Self; 6] = [
        Self::LovedIt,
        Self::Shocked,
        Self::Funny,
        Self::Emotional,
        Self::Tense,
        Self::Meh,
    ];

    /// Human-readable label shown on mood pills.
    pub const fn label(self) -> &'static str {
        match self {
            Self::LovedIt => "Loved it",
            Self::Shocked => "Shocked",
            Self::Funny => "Funny",
            Self::Emotional => "Emotional",
            Self::Tense => "Tense",
            Self::Meh => "Meh",
        }
    }

    /// Expressive emoji shown alongside [`Self::label`].
    pub const fn emoji(self) -> &'static str {
        match self {
            Self::LovedIt => "😍",
            Self::Shocked => "😱",
            Self::Funny => "😂",
            Self::Emotional => "😢",
            Self::Tense => "😬",
            Self::Meh => "😐",
        }
    }
}

/// User-owned personal rating (1..=5), mood tag, and note for a single episode.
///
/// Stored separately from cached TMDB [`Episode`] records so API refreshes never overwrite user input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeFeedback {
    pub title_id: TitleId,
    pub season: u32,
    pub number: u32,
    #[serde(default)]
    pub rating: Option<u8>,
    #[serde(default)]
    pub mood: Option<EpisodeMood>,
    #[serde(default)]
    pub note: Option<String>,
    pub updated_at: DateTime<Utc>,
}

impl EpisodeFeedback {
    /// Returns the [`EpisodeKey`] identifying the episode this feedback belongs to.
    pub const fn episode_key(&self) -> EpisodeKey {
        EpisodeKey {
            title_id: self.title_id,
            season: self.season,
            number: self.number,
        }
    }

    /// Returns `true` when rating, mood, and note are all unset or blank.
    pub fn is_empty(&self) -> bool {
        self.rating.is_none()
            && self.mood.is_none()
            && self.note.as_deref().is_none_or(|n| n.trim().is_empty())
    }
}

/// Unique key identifying a season within a TV title.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SeasonKey {
    pub title_id: TitleId,
    pub season: u32,
}

/// User-owned personal rating (1..=5), private note, and prompt dismissal for a TV season.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonFeedback {
    pub title_id: TitleId,
    pub season: u32,
    #[serde(default)]
    pub rating: Option<u8>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub prompt_dismissed: bool,
    pub updated_at: DateTime<Utc>,
}

impl SeasonFeedback {
    /// Returns the [`SeasonKey`] identifying the season this feedback belongs to.
    pub const fn season_key(&self) -> SeasonKey {
        SeasonKey {
            title_id: self.title_id,
            season: self.season,
        }
    }

    /// Returns `true` when rating, note, and dismissal are all unset.
    pub fn is_empty(&self) -> bool {
        self.rating.is_none()
            && self.note.as_deref().is_none_or(|n| n.trim().is_empty())
            && !self.prompt_dismissed
    }
}

/// User-owned ordered list of titles (e.g., "Weekend Sci-Fi" or "Comfort Watch").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomList {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub items: Vec<TitleId>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// User-owned tracking record for a title in their library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackedTitle {
    pub title_id: TitleId,
    pub state: TrackingState,
    pub added_at: DateTime<Utc>,
    #[serde(default)]
    pub rating: Option<u8>,
    #[serde(default)]
    pub note: Option<String>,
}

/// User-owned watch event for an episode or movie.
///
/// Rewatches append a new record rather than overwriting earlier ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchedEpisode {
    pub title_id: TitleId,
    pub season: u32,
    pub number: u32,
    pub watched_at: DateTime<Utc>,
}

impl WatchedEpisode {
    /// Creates a watch record for a TV episode.
    pub const fn episode(
        title_id: TitleId,
        season: u32,
        number: u32,
        watched_at: DateTime<Utc>,
    ) -> Self {
        Self {
            title_id,
            season,
            number,
            watched_at,
        }
    }

    /// Creates a watch record for a movie (`season = 0`, `number = 0`).
    pub const fn movie(title_id: TitleId, watched_at: DateTime<Utc>) -> Self {
        Self {
            title_id,
            season: 0,
            number: 0,
            watched_at,
        }
    }

    /// Returns the [`EpisodeKey`] corresponding to this watch record.
    pub const fn episode_key(&self) -> EpisodeKey {
        EpisodeKey {
            title_id: self.title_id,
            season: self.season,
            number: self.number,
        }
    }
}

/// Theme preference stored in user settings.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Dark,
    Light,
}

/// Runtime display format stored in user settings.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeUnits {
    #[default]
    Minutes,
    HoursAndMinutes,
}

fn default_region() -> String {
    "US".to_string()
}

/// Locally stored application settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub theme: ThemePreference,
    #[serde(default = "default_region")]
    pub region: String,
    #[serde(default)]
    pub quiet_mode: bool,
    #[serde(default)]
    pub units: RuntimeUnits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_exported_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_reminder_dismissed_at: Option<DateTime<Utc>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::default(),
            region: default_region(),
            quiet_mode: false,
            units: RuntimeUnits::default(),
            last_exported_at: None,
            export_reminder_dismissed_at: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc_ts(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).expect("valid unix timestamp")
    }

    #[test]
    fn title_json_round_trip_and_id() {
        let tv = Title {
            tmdb_id: 95396,
            kind: TitleKind::Tv,
            name: "Severance".to_string(),
            poster_path: Some("/p1.jpg".to_string()),
            status: TitleStatus::ReturningSeries,
            first_air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
            tint: Some("#1D3A57".to_string()),
            details: TitleDetails::default(),
        };
        let tv_json = serde_json::to_string(&tv).expect("serialize tv title");
        let tv_back: Title = serde_json::from_str(&tv_json).expect("deserialize tv title");
        assert_eq!(tv_back, tv);
        assert_eq!(tv_back.id(), TitleId::tv(95396));

        let movie_minimal = r#"{"tmdb_id":5072,"kind":"movie","name":"Severance"}"#;
        let movie: Title = serde_json::from_str(movie_minimal).expect("deserialize minimal movie");
        assert_eq!(
            movie,
            Title {
                tmdb_id: 5072,
                kind: TitleKind::Movie,
                name: "Severance".to_string(),
                poster_path: None,
                status: TitleStatus::Unknown,
                first_air_date: None,
                tint: None,
                details: TitleDetails::default(),
            }
        );
        assert_eq!(movie.id(), TitleId::movie(5072));
    }

    #[test]
    fn title_details_round_trip_and_legacy_deserialization() {
        let mut providers = BTreeMap::new();
        providers.insert(
            "US".to_string(),
            RegionWatchProviders {
                link: Some("https://www.themoviedb.org/tv/95396/watch".to_string()),
                stream: vec![WatchProvider {
                    name: "Apple TV+".to_string(),
                    logo_path: Some("/apple.png".to_string()),
                }],
                rent: Vec::new(),
                buy: Vec::new(),
            },
        );
        let rich = Title {
            tmdb_id: 95396,
            kind: TitleKind::Tv,
            name: "Severance".to_string(),
            poster_path: Some("/p1.jpg".to_string()),
            status: TitleStatus::ReturningSeries,
            first_air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
            tint: Some("#1D3A57".to_string()),
            details: TitleDetails {
                overview: Some(
                    "Mark leads a team whose memories have been surgically divided.".to_string(),
                ),
                imdb_id: Some("tt11280740".to_string()),
                imdb_rating_tenths: Some(87),
                imdb_vote_count: Some(320_000),
                tmdb_rating_tenths: Some(84),
                tmdb_vote_count: Some(1400),
                directors: vec!["Ben Stiller".to_string()],
                creators: vec!["Dan Erickson".to_string()],
                networks: vec![CompanyCredit {
                    name: "Apple TV+".to_string(),
                    logo_path: Some("/atv.png".to_string()),
                }],
                cast: vec![CastMember {
                    name: "Adam Scott".to_string(),
                    character: Some("Mark Scout".to_string()),
                    profile_path: Some("/adam.jpg".to_string()),
                }],
                watch_providers: providers,
                genres: vec!["Drama".to_string(), "Sci-Fi & Fantasy".to_string()],
                runtime_minutes: Some(50),
            },
        };
        assert!(!rich.details.is_empty());
        let json = serde_json::to_string(&rich).expect("serialize rich title");
        let back: Title = serde_json::from_str(&json).expect("deserialize rich title");
        assert_eq!(back, rich);

        let legacy_json =
            r#"{"tmdb_id":95396,"kind":"tv","name":"Severance","status":"returning_series"}"#;
        let legacy: Title = serde_json::from_str(legacy_json).expect("deserialize legacy title");
        assert!(legacy.details.is_empty());
    }

    #[test]
    fn title_status_unknown_and_is_ended() {
        let status: TitleStatus =
            serde_json::from_str(r#""pilot""#).expect("deserialize unknown status");
        assert_eq!(status, TitleStatus::Unknown);
        assert!(!status.is_ended());
        assert!(!TitleStatus::ReturningSeries.is_ended());
        assert!(TitleStatus::Ended.is_ended());
        assert!(TitleStatus::Canceled.is_ended());
    }

    #[test]
    fn episode_json_round_trip_and_specials() {
        let regular = Episode {
            title_id: TitleId::tv(95396),
            season: 1,
            number: 1,
            name: "Good News About Hell".to_string(),
            air_date: NaiveDate::from_ymd_opt(2022, 2, 18),
            runtime: Some(57),
            overview: Some("Mark leads a team of office workers.".to_string()),
            still_path: Some("/s01e01.jpg".to_string()),
            episode_type: Some("standard".to_string()),
            tmdb_rating_tenths: Some(84),
            tmdb_vote_count: Some(142),
            crew: vec![EpisodeCrewMember {
                name: "Ben Stiller".to_string(),
                job: "Director".to_string(),
            }],
            guest_stars: vec![EpisodeGuestStar {
                name: "Guest Actor".to_string(),
                character: Some("Caller".to_string()),
                profile_path: Some("/guest.jpg".to_string()),
            }],
        };
        let json = serde_json::to_string(&regular).expect("serialize episode");
        let decoded: Episode = serde_json::from_str(&json).expect("deserialize episode");
        assert_eq!(decoded, regular);
        assert!(!decoded.is_special());
        assert_eq!(
            decoded.key(),
            EpisodeKey {
                title_id: TitleId::tv(95396),
                season: 1,
                number: 1,
            }
        );

        let special: Episode = serde_json::from_str(
            r#"{"title_id":{"kind":"tv","tmdb_id":95396},"season":0,"number":1,"name":"Behind the Scenes"}"#,
        )
        .expect("deserialize special");
        assert!(special.is_special());
        assert_eq!(special.air_date, None);
        assert_eq!(special.runtime, None);
        assert_eq!(special.overview, None);
        assert_eq!(special.tmdb_rating_tenths, None);
        assert!(special.crew.is_empty());
        assert!(special.guest_stars.is_empty());
    }

    #[test]
    fn episode_feedback_round_trip_and_is_empty() {
        let feedback = EpisodeFeedback {
            title_id: TitleId::tv(95396),
            season: 1,
            number: 9,
            rating: Some(5),
            mood: Some(EpisodeMood::Tense),
            note: Some("What an ending!".to_string()),
            updated_at: utc_ts(1_765_800_000),
        };
        assert!(!feedback.is_empty());
        assert_eq!(
            feedback.episode_key(),
            EpisodeKey {
                title_id: TitleId::tv(95396),
                season: 1,
                number: 9,
            }
        );
        let json = serde_json::to_string(&feedback).expect("serialize episode feedback");
        let back: EpisodeFeedback =
            serde_json::from_str(&json).expect("deserialize episode feedback");
        assert_eq!(back, feedback);

        let empty = EpisodeFeedback {
            title_id: TitleId::tv(95396),
            season: 1,
            number: 9,
            rating: None,
            mood: None,
            note: Some("   ".to_string()),
            updated_at: utc_ts(1_765_800_000),
        };
        assert!(empty.is_empty());

        for mood in EpisodeMood::ALL {
            assert!(!mood.emoji().is_empty());
            assert!(!mood.label().is_empty());
        }
        assert_eq!(EpisodeMood::LovedIt.emoji(), "😍");
    }

    #[test]
    fn tracked_title_round_trip_all_states() {
        let states = [
            TrackingState::Watching,
            TrackingState::Planned,
            TrackingState::Completed,
            TrackingState::Paused,
            TrackingState::Dropped,
        ];
        for (idx, state) in states.into_iter().enumerate() {
            let record = TrackedTitle {
                title_id: TitleId::tv(100 + idx as u64),
                state,
                added_at: utc_ts(1_700_000_000 + idx as i64),
                rating: if idx == 0 { Some(5) } else { None },
                note: if idx == 0 {
                    Some("Great finale".to_string())
                } else {
                    None
                },
            };
            let json = serde_json::to_string(&record).expect("serialize tracked title");
            let back: TrackedTitle =
                serde_json::from_str(&json).expect("deserialize tracked title");
            assert_eq!(back, record);
        }
    }

    #[test]
    fn watched_episode_round_trip_for_tv_and_movie() {
        let ep = WatchedEpisode::episode(TitleId::tv(95396), 2, 5, utc_ts(1_740_000_000));
        let ep_json = serde_json::to_string(&ep).expect("serialize watched episode");
        let ep_back: WatchedEpisode =
            serde_json::from_str(&ep_json).expect("deserialize watched episode");
        assert_eq!(ep_back, ep);
        assert_eq!(
            ep_back.episode_key(),
            EpisodeKey {
                title_id: TitleId::tv(95396),
                season: 2,
                number: 5,
            }
        );

        let mov = WatchedEpisode::movie(TitleId::movie(5072), utc_ts(1_740_000_500));
        let mov_json = serde_json::to_string(&mov).expect("serialize watched movie");
        let mov_back: WatchedEpisode =
            serde_json::from_str(&mov_json).expect("deserialize watched movie");
        assert_eq!(mov_back, mov);
        assert_eq!(mov_back.season, 0);
        assert_eq!(mov_back.number, 0);
    }

    #[test]
    fn settings_round_trip_and_default() {
        let from_empty: Settings = serde_json::from_str("{}").expect("deserialize empty settings");
        assert_eq!(from_empty, Settings::default());
        assert_eq!(from_empty.region, "US");

        let custom = Settings {
            theme: ThemePreference::Dark,
            region: "GB".to_string(),
            quiet_mode: true,
            units: RuntimeUnits::HoursAndMinutes,
            last_exported_at: Some(utc_ts(1_750_000_000)),
            export_reminder_dismissed_at: None,
        };
        let json = serde_json::to_string(&custom).expect("serialize custom settings");
        let back: Settings = serde_json::from_str(&json).expect("deserialize custom settings");
        assert_eq!(back, custom);

        let legacy_json = r#"{"theme":"light","region":"LK","quiet_mode":true,"units":"minutes"}"#;
        let legacy: Settings = serde_json::from_str(legacy_json)
            .expect("deserialize legacy settings without export dates");
        assert_eq!(legacy.theme, ThemePreference::Light);
        assert_eq!(legacy.region, "LK");
        assert!(legacy.quiet_mode);
        assert_eq!(legacy.last_exported_at, None);
        assert_eq!(legacy.export_reminder_dismissed_at, None);
    }

    #[test]
    fn title_id_distinguishes_tv_and_movie_with_same_tmdb_id() {
        assert_ne!(TitleId::tv(42), TitleId::movie(42));
    }

    #[test]
    fn season_feedback_and_custom_list_round_trip_json() {
        let now = utc_ts(1_765_800_000);
        let sf = SeasonFeedback {
            title_id: TitleId::tv(95396),
            season: 1,
            rating: Some(5),
            note: Some("Tight finale".to_string()),
            prompt_dismissed: true,
            updated_at: now,
        };
        let sf_json = serde_json::to_string(&sf).expect("serialize season feedback");
        let sf_back: SeasonFeedback =
            serde_json::from_str(&sf_json).expect("deserialize season feedback");
        assert_eq!(sf_back, sf);
        assert!(!sf_back.is_empty());

        let list = CustomList {
            id: "sci-fi-1".to_string(),
            name: "Cozy Sci-Fi".to_string(),
            description: Some("Late evening picks".to_string()),
            items: vec![TitleId::tv(95396), TitleId::movie(5072)],
            created_at: now,
            updated_at: now,
        };
        let list_json = serde_json::to_string(&list).expect("serialize list");
        let list_back: CustomList = serde_json::from_str(&list_json).expect("deserialize list");
        assert_eq!(list_back, list);
    }
}
