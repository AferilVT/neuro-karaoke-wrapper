//! Stats (the website's /dashboard): listening on NeuroKaraoke for today, 7 or 30 days, or all
//! time. Each range is fetched once and kept for 10 minutes. A click on a top song plays
//! the top songs that are in the catalog, from that one.
use crate::app::{post, App};
use crate::{BarRow, StatTile};
use nk_app::state::{bar_rows, plays_label, thin_labels, thousands, Bar, LoadState, RangeCache};
use nk_core::api::media::{self, Dashboard, Range};
use nk_core::models::Song;
use nk_core::NkError;
use slint::{ModelRc, VecModel};
use std::time::Instant;

const TOP_SHOWN: usize = 10;
const CHART_LABELS: usize = 8;

#[derive(Default)]
pub struct StatsState {
    cache: RangeCache<Dashboard>,
    range: Range,
    /// The range being fetched (one request at a time; a newer pick wins when it lands).
    loading: Option<Range>,
    /// Catalog songs of the shown top songs, by row (None: not in the catalog).
    top: Vec<Option<Song>>,
}

fn rows(bars: Vec<Bar>, value: impl Fn(u64) -> String) -> ModelRc<BarRow> {
    let rows: Vec<BarRow> = bars
        .into_iter()
        .map(|b| BarRow { label: b.label.into(), value: value(b.value).into(), fraction: b.fraction, playable: false })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

fn tile(label: &str, value: String, trend: Option<f64>) -> StatTile {
    StatTile {
        label: label.into(),
        value: value.into(),
        note: media::trend_label(trend).into(),
        trend: match trend {
            Some(t) if t >= 0.05 => 1,
            Some(t) if t <= -0.05 => -1,
            _ => 0,
        },
    }
}

impl App {
    pub(crate) fn stats_enter(&mut self) {
        self.stats_show(self.stats.range);
    }

    pub(crate) fn stats_leave(&mut self) {}

    pub fn stats_set_range(&mut self, index: i32) {
        self.stats_show(Range::from_index(index));
    }

    pub fn stats_retry(&mut self) {
        self.stats_show(self.stats.range);
    }

    fn stats_show(&mut self, range: Range) {
        self.stats.range = range;
        if let Some(w) = self.ui() {
            w.set_st_range(range_index(range));
        }
        if self.stats.cache.get(range, Instant::now()).is_some() {
            self.stats_render();
            return;
        }
        if let Some(w) = self.ui() {
            w.set_st_load_state(0);
        }
        if self.stats.loading == Some(range) {
            return;
        }
        self.stats.loading = Some(range);
        let client = self.client.clone();
        std::thread::spawn(move || {
            let result = media::fetch_dashboard(&client, range);
            post(move |app| app.on_stats(range, result));
        });
    }

    fn on_stats(&mut self, range: Range, result: Result<Dashboard, NkError>) {
        if self.stats.loading == Some(range) {
            self.stats.loading = None;
        }
        match result {
            Ok(d) => {
                self.stats.cache.put(range, Instant::now(), d);
                if range == self.stats.range && self.screen == crate::screens::Screen::Stats {
                    self.stats_render();
                }
            }
            Err(e) => {
                if range == self.stats.range {
                    if let Some(w) = self.ui() {
                        w.set_st_message(format!("Couldn't load stats: {e}").into());
                        w.set_st_load_state(2);
                    }
                }
            }
        }
    }

    pub(crate) fn stats_render(&mut self) {
        let Some(d) = self.stats.cache.get(self.stats.range, Instant::now()) else { return };
        let catalog = match &self.state.catalog {
            LoadState::Ready(c) => Some(c),
            _ => None,
        };
        let top: Vec<Option<Song>> = d
            .top_songs
            .iter()
            .take(TOP_SHOWN)
            .map(|t| catalog.and_then(|c| c.song_by_server_id(&t.server_id)).cloned())
            .collect();
        let top_rows: Vec<BarRow> = {
            let pairs: Vec<(String, u64)> = d.top_songs.iter().map(|t| (t.title.clone(), t.plays)).collect();
            bar_rows(&pairs, TOP_SHOWN)
                .into_iter()
                .zip(&top)
                .map(|(b, song)| BarRow {
                    label: b.label.into(),
                    value: plays_label(b.value).into(),
                    fraction: b.fraction,
                    playable: song.is_some(),
                })
                .collect()
        };
        // All time has no previous period (the server sends 0).
        let all = self.stats.range == Range::All;
        let tiles = vec![
            tile("Plays", thousands(d.plays), d.plays_trend.filter(|_| !all)),
            tile("Listeners", thousands(d.listeners), d.listeners_trend.filter(|_| !all)),
            tile("Avg. session", if d.avg_session.is_empty() { "–".into() } else { d.avg_session.clone() }, None),
            tile("Top genre", if d.top_genre.is_empty() { "–".into() } else { d.top_genre.clone() }, None),
            tile("Songs played", thousands(d.unique_songs), None),
        ];
        let labels: Vec<String> = d.over_time.iter().map(|(l, _)| l.clone()).collect();
        let over: Vec<(String, u64)> =
            thin_labels(&labels, CHART_LABELS).into_iter().zip(d.over_time.iter().map(|p| p.1)).collect();
        let over_bars = bar_rows(&over, usize::MAX);
        let title = match self.stats.range {
            Range::Today => "Plays by hour",
            Range::Week | Range::Month => "Plays by day",
            Range::All => "Plays over time",
        };
        let Some(w) = self.ui() else { return };
        w.set_st_tiles(ModelRc::new(VecModel::from(tiles)));
        w.set_st_over_time(rows(over_bars, thousands));
        w.set_st_over_time_title(title.into());
        w.set_st_top_songs(ModelRc::new(VecModel::from(top_rows)));
        w.set_st_top_artists(rows(bar_rows(&d.top_artists, TOP_SHOWN), plays_label));
        w.set_st_cover_artists(rows(bar_rows(&d.cover_artists, TOP_SHOWN), plays_label));
        w.set_st_genres(rows(bar_rows(&d.genres, TOP_SHOWN), plays_label));
        w.set_st_load_state(1);
        self.stats.top = top;
    }

    pub fn stats_play_top(&mut self, row: usize) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.stats_play_top(row));
            return;
        }
        let Some(Some(_)) = self.stats.top.get(row) else { return };
        let start = self.stats.top[..row].iter().filter(|s| s.is_some()).count();
        let songs: Vec<Song> = self.stats.top.iter().flatten().cloned().collect();
        if let Some(url) = self.state.play_list(songs, start) {
            self.queued_setlist = None;
            self.start_from_row(url);
        }
    }
}

fn range_index(r: Range) -> i32 {
    match r {
        Range::Today => 0,
        Range::Week => 1,
        Range::Month => 2,
        Range::All => 3,
    }
}
