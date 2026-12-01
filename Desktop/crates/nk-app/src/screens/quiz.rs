//! Quiz (the website's /quiz): the Daily Bandle Challenge. Guess today's song in 6 tries from
//! clips that get longer each try. Clips play on a small engine of their own, created on the
//! page and shut down when leaving it, so the paused song keeps its place.
use crate::app::{post, with_app, App};
use crate::images::to_slint;
use crate::screens::chat::resolve_avatar_url;
use crate::{BarRow, QuizAttempt, QuizBoardRow, QuizBoardStat, QuizTile};
use nk_app::bandle_state::{
    clip_lengths, clip_time, countdown, needs_reload, secs_to_next_utc_day, skip_label, suggestions, win_percent, Game,
    LoadMark, MAX_ATTEMPTS,
};
use nk_app::state::LoadState;
use nk_audio::engine::{Engine, EngineHandle, PlayerEvent};
use nk_audio::sink::{AudioSink, CpalSink};
use nk_core::api::bandle::{
    self, AnswerSong, Attempt, Board, BoardPage, BoardRow, Clip, CompleteBody, Finished, GlobalToday, PlayStatus, Ranks, Status,
    Today, UserData, Who,
};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::NkError;
use slint::{Model, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::time::Duration;

const CARDS: i32 = 0;
const GAME: i32 = 1;
const RESULTS: i32 = 2;
const BOARD: i32 = 3;
const SUGGESTIONS: usize = 8;

#[derive(Default)]
pub struct QuizState {
    /// Bumped by every (re)load: replies to an older load are dropped.
    gen: u64,
    /// When the last load started and for whom (see `needs_reload`).
    mark: Option<LoadMark>,
    view: i32,
    status: PlayStatus,
    user: UserData,
    today: Option<Today>,
    game: Game,
    /// `/start` succeeded for today (or the server already had a game in progress).
    started: bool,
    songs: Vec<AnswerSong>,
    songs_loading: bool,
    /// Rows of `songs` in the suggestion list.
    shown: Vec<usize>,
    pick: Option<usize>,
    busy: bool,
    clip: Option<Clip>,
    clip_engine: Option<EngineHandle>,
    clip_id: u64,
    clip_loaded: bool,
    clip_playing: bool,
    /// The Quiz paused the song that was playing; leaving the page resumes it.
    paused_song: bool,
    finished: Option<Finished>,
    everyone: Option<GlobalToday>,
    /// Leaderboard tab: 0 today, 1 week, 2 month, 3 all time.
    board_tab: i32,
    board_gen: u64,
    /// The view the leaderboard returns to.
    board_from: i32,
    ranks: Option<Ranks>,
    /// The table's rows, kept so avatars can be filled in as they arrive.
    board_model: Option<Rc<VecModel<QuizBoardRow>>>,
    tick: Option<slint::Timer>,
}

fn now() -> u64 {
    nk_core::auth::now_secs()
}

fn status_code(s: Status) -> i32 {
    match s {
        Status::Correct => 0,
        Status::Incorrect => 1,
        Status::Skipped => 2,
    }
}

fn attempt_text(a: &Attempt) -> String {
    match a.status {
        Status::Skipped => "Skipped".to_owned(),
        _ => a.guessed_title.clone().unwrap_or_else(|| "Guess".to_owned()),
    }
}

fn initial(name: &str) -> String {
    name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".to_owned())
}

fn board_row(r: &BoardRow) -> QuizBoardRow {
    QuizBoardRow {
        rank: r.rank as i32,
        name: r.name.as_str().into(),
        initial: initial(&r.name).into(),
        avatar: slint::Image::default(),
        perfect: r.perfect,
        score: r.score.as_str().into(),
        middle: r.middle.as_str().into(),
        last: r.last.as_str().into(),
    }
}

fn ranks_line(r: &Ranks) -> String {
    let parts: Vec<String> = [(r.daily, "today"), (r.weekly, "this week"), (r.monthly, "this month"), (r.global, "all time")]
        .iter()
        .filter_map(|(rank, when)| rank.map(|n| format!("#{n} {when}")))
        .collect();
    if parts.is_empty() {
        "You're not ranked yet.".to_owned()
    } else {
        format!("You: {}", parts.join(" · "))
    }
}

impl App {
    // ---- page lifecycle -------------------------------------------------------------------------

    pub(crate) fn quiz_enter(&mut self) {
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::Repeated, Duration::from_secs(1), || with_app(|a| a.quiz_tick()));
        self.quiz.tick = Some(timer);
        if self.quiz_stale() {
            self.quiz_close_clip();
            self.quiz_load();
        } else {
            self.quiz_show_view();
        }
        self.quiz_tick();
    }

    /// A new UTC day, a sign-in or sign-out, or a server still on yesterday's challenge.
    fn quiz_stale(&mut self) -> bool {
        let who = self.quiz_who();
        let date = self.quiz.today.as_ref().map(|t| t.date.clone());
        needs_reload(self.quiz.mark.as_ref(), &who, date.as_deref(), now())
    }

    pub(crate) fn quiz_leave(&mut self) {
        self.quiz.tick = None;
        self.quiz_close_clip();
    }

    fn quiz_tick(&mut self) {
        let t = now();
        if let Some(w) = self.ui() {
            w.set_qz_countdown(countdown(secs_to_next_utc_day(t)).into());
        }
        // A new challenge at 00:00 UTC.
        if !self.quiz.busy && self.quiz_stale() {
            self.quiz_close_clip();
            self.quiz_load();
        }
    }

    /// The player: signed in (results count) or the guest id kept in settings. Play counts use
    /// the same identity.
    pub(crate) fn quiz_who(&mut self) -> Who {
        if self.settings.bandle_guest_id.is_empty() {
            self.settings.bandle_guest_id = bandle::new_guest_id();
            self.save_settings();
        }
        Who { token: self.library.st.token().map(str::to_owned), guest_id: self.settings.bandle_guest_id.clone() }
    }

    pub fn quiz_retry(&mut self) {
        self.quiz_load();
    }

    /// Today's state: played or not, a game in progress, your stats, whether today is playable.
    fn quiz_load(&mut self) {
        self.quiz.gen += 1;
        let gen = self.quiz.gen;
        let who = self.quiz_who();
        // Marked at the start, so a slow or failing load isn't restarted every tick.
        self.quiz.mark = Some(LoadMark { started_at: now(), who: who.clone() });
        self.quiz_pause_clip();
        self.quiz_set_clip_playing(false);
        self.quiz.clip_loaded = false;
        self.quiz.view = CARDS;
        self.quiz_set_busy(false);
        self.quiz.started = false;
        self.quiz.finished = None;
        self.quiz.everyone = None;
        self.quiz.clip = None;
        self.quiz.ranks = None;
        if let Some(w) = self.ui() {
            w.set_qz_view(CARDS);
            w.set_qz_load_state(0);
        }
        let client = self.client.clone();
        std::thread::spawn(move || {
            let status = bandle::has_played(&client, &who);
            let user = bandle::user_data(&client, &who);
            let today = bandle::today(&client, &who);
            let signed_in = who.token.is_some();
            post(move |app| app.on_quiz_loaded(gen, signed_in, status, user, today));
        });
    }

    fn on_quiz_loaded(
        &mut self,
        gen: u64,
        signed_in: bool,
        status: Result<PlayStatus, NkError>,
        user: Result<UserData, NkError>,
        today: Result<Today, NkError>,
    ) {
        if gen != self.quiz.gen {
            return;
        }
        let unauthorized = [status.as_ref().err(), user.as_ref().err(), today.as_ref().err()]
            .iter()
            .any(|e| matches!(e, Some(NkError::Http(401))));
        if unauthorized && signed_in {
            // The sign-in expired: carry on as a guest.
            self.library_unauthorized();
            return self.quiz_load();
        }
        let (status, user, today) = match (status, user, today) {
            (Ok(s), Ok(u), Ok(t)) => (s, u, t),
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => {
                if let Some(w) = self.ui() {
                    w.set_qz_message(format!("Couldn't load today's challenge: {e}").into());
                    w.set_qz_load_state(2);
                }
                return;
            }
        };
        let t = now();
        self.quiz.game = if status.in_progress { Game::resume(status.attempts.clone()) } else { Game::new() };
        self.quiz.started = status.in_progress;
        if status.has_played {
            self.quiz.finished = user
                .last
                .clone()
                .filter(|_| user.last_date.as_deref().is_some_and(|d| nk_app::bandle_state::is_today(d, t)));
        }
        self.quiz.status = status;
        self.quiz.user = user;
        self.quiz.today = Some(today);
        // A resync from the game: a finished game opens its results, a live one carries on.
        match self.quiz.view {
            GAME if self.quiz.status.has_played => self.quiz_show_results(),
            GAME if self.quiz.started => self.quiz_play(),
            GAME | RESULTS => self.quiz_render_cards(),
            _ => self.quiz_show_view(),
        }
    }

    fn quiz_show_view(&mut self) {
        match self.quiz.view {
            GAME => self.quiz_render_game(),
            RESULTS => self.quiz_render_results(),
            BOARD => self.quiz_board_tab(self.quiz.board_tab),
            _ => self.quiz_render_cards(),
        }
    }

    fn quiz_render_cards(&mut self) {
        self.quiz.view = CARDS;
        let label = if self.quiz.status.has_played {
            "See Today's Results"
        } else if self.quiz.status.in_progress || !self.quiz.game.attempts().is_empty() {
            "Resume Today's Challenge"
        } else {
            "Play Today's Challenge"
        };
        let invalid = self.quiz.today.as_ref().and_then(|t| t.invalid.clone()).unwrap_or_default();
        if let Some(w) = self.ui() {
            w.set_qz_play_label(label.into());
            w.set_qz_invalid(invalid.into());
            w.set_qz_streak(self.quiz.user.streak as i32);
            w.set_qz_view(CARDS);
            w.set_qz_load_state(1);
        }
    }

    pub fn quiz_back(&mut self) {
        match self.quiz.view {
            BOARD => {
                self.quiz.view = self.quiz.board_from;
                self.quiz_show_view();
            }
            _ => {
                self.quiz_pause_clip();
                self.quiz_render_cards();
            }
        }
    }

    // ---- the game -------------------------------------------------------------------------------

    pub fn quiz_play(&mut self) {
        if self.quiz.status.has_played {
            return self.quiz_show_results();
        }
        self.quiz.view = GAME;
        self.quiz_render_game();
        self.quiz_load_songs();
        if self.quiz.game.finished() {
            // Every attempt is in but the result never reached the server.
            return self.quiz_complete();
        }
        if !self.quiz.started {
            return self.quiz_start();
        }
        if self.quiz.clip.is_none() {
            self.quiz_fetch_clip(false);
        }
    }

    fn quiz_load_songs(&mut self) {
        if !self.quiz.songs.is_empty() || self.quiz.songs_loading {
            return;
        }
        self.quiz.songs_loading = true;
        let who = self.quiz_who();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let songs = bandle::songs(&client, &who);
            post(move |app| {
                app.quiz.songs_loading = false;
                match songs {
                    Ok(s) => {
                        app.quiz.songs = s;
                        // The results' Play button needs the answer's singers.
                        if app.quiz.view == RESULTS {
                            app.quiz_render_results();
                        }
                    }
                    Err(e) => app.quiz_error(format!("Couldn't load the song list: {e}")),
                }
            });
        });
    }

    fn quiz_start(&mut self) {
        self.quiz_set_busy(true);
        let gen = self.quiz.gen;
        let who = self.quiz_who();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let r = bandle::start(&client, &who);
            post(move |app| app.on_quiz_started(gen, r));
        });
    }

    fn on_quiz_started(&mut self, gen: u64, r: Result<(), NkError>) {
        if gen != self.quiz.gen {
            return;
        }
        self.quiz_set_busy(false);
        match r {
            Ok(()) => {
                self.quiz.started = true;
                self.quiz_fetch_clip(false);
            }
            // Already finished today (on the website, say): reload, which shows the results.
            Err(NkError::Http(409)) => self.quiz_resync(),
            Err(e) => self.quiz_error(format!("Couldn't start today's game: {e}")),
        }
    }

    /// Fetches the clip for the attempt being played; `autoplay` plays it when it arrives.
    fn quiz_fetch_clip(&mut self, autoplay: bool) {
        let Some(n) = self.quiz.game.next_attempt() else { return };
        self.quiz.clip = None;
        self.quiz.clip_loaded = false;
        self.quiz_set_clip_playing(false);
        if let Some(w) = self.ui() {
            w.set_qz_clip_ready(false);
            w.set_qz_clip_progress(0.0);
            w.set_qz_clip_label("Loading the clip…".into());
            w.set_qz_clip_time("".into());
            w.set_qz_effect("".into());
        }
        let gen = self.quiz.gen;
        let who = self.quiz_who();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let r = bandle::clip(&client, &who, n);
            post(move |app| app.on_quiz_clip(gen, n, autoplay, r));
        });
    }

    fn on_quiz_clip(&mut self, gen: u64, n: u8, autoplay: bool, r: Result<Clip, NkError>) {
        if gen != self.quiz.gen || self.quiz.game.next_attempt() != Some(n) {
            return;
        }
        match r {
            Ok(clip) => {
                if let Some(w) = self.ui() {
                    w.set_qz_clip_ready(true);
                    w.set_qz_clip_label(format!("{} second clip", clip.clip_secs).into());
                    w.set_qz_clip_time(clip_time(0, clip.clip_secs as u64 * 1000).into());
                    w.set_qz_effect(bandle::effect_label(clip.effect).into());
                }
                self.quiz.clip = Some(clip);
                // The server's clip length may differ from the website's schedule.
                self.quiz_render_tiles();
                if autoplay && self.screen == crate::screens::Screen::Quiz && self.quiz.view == GAME {
                    self.quiz_clip_toggle();
                }
            }
            Err(e) => self.quiz_error(format!("Couldn't load the clip: {e}")),
        }
    }

    fn quiz_render_game(&mut self) {
        self.quiz_render_tiles();
        let g = &self.quiz.game;
        let u = &self.quiz.user;
        let (played, win) = (u.played as i32, win_percent(u.played, u.won) as i32);
        let streak = u.streak as i32;
        let history: Vec<QuizAttempt> = g
            .attempts()
            .iter()
            .map(|a| QuizAttempt { number: a.number as i32, status: status_code(a.status), text: attempt_text(a).into() })
            .collect();
        let attempt = g.next_attempt().unwrap_or(MAX_ATTEMPTS) as i32;
        if let Some(w) = self.ui() {
            w.set_qz_attempt(attempt);
            w.set_qz_played(played);
            w.set_qz_win_pct(win);
            w.set_qz_streak(streak);
            w.set_qz_history(ModelRc::new(VecModel::from(history)));
            w.set_qz_clip_ready(self.quiz.clip.is_some());
            w.set_qz_clip_playing(self.quiz.clip_playing);
            w.set_qz_game_error("".into());
            w.set_qz_view(GAME);
            w.set_qz_load_state(1);
        }
    }

    /// The six clip lengths coloured by how each attempt went, and Skip's "+Ns".
    fn quiz_render_tiles(&mut self) {
        let g = &self.quiz.game;
        let current = self.quiz.clip.as_ref().map(|c| (c.attempt, c.clip_secs));
        let lens = clip_lengths(g.attempts(), current);
        let next = g.next_attempt();
        let tiles: Vec<QuizTile> = (1..=MAX_ATTEMPTS)
            .map(|n| {
                let done = g.attempts().iter().find(|a| a.number == n);
                let state = match done {
                    Some(a) => status_code(a.status) + 1,
                    None if next == Some(n) => 4,
                    None => 0,
                };
                QuizTile { label: format!("{}s", lens[n as usize - 1]).into(), state }
            })
            .collect();
        let skip = skip_label(&lens, next);
        if let Some(w) = self.ui() {
            w.set_qz_tiles(ModelRc::new(VecModel::from(tiles)));
            w.set_qz_skip_label(skip.into());
        }
    }

    fn quiz_set_busy(&mut self, busy: bool) {
        self.quiz.busy = busy;
        if let Some(w) = self.ui() {
            w.set_qz_busy(busy);
        }
    }

    /// Shows a message under the game. Leaves `busy` alone: a clip or list error must not
    /// re-enable Guess while an attempt is still being sent.
    fn quiz_error(&mut self, message: String) {
        if let Some(w) = self.ui() {
            w.set_qz_game_error(message.into());
        }
    }

    pub fn quiz_guess_edited(&mut self, text: &str) {
        self.quiz.pick = None;
        self.quiz.shown = suggestions(&self.quiz.songs, text, SUGGESTIONS);
        let labels: Vec<SharedString> =
            self.quiz.shown.iter().map(|&i| self.quiz.songs[i].label.as_str().into()).collect();
        if let Some(w) = self.ui() {
            w.set_qz_has_pick(false);
            w.set_qz_suggestions(ModelRc::new(VecModel::from(labels)));
        }
    }

    pub fn quiz_pick(&mut self, row: usize) {
        let Some(&i) = self.quiz.shown.get(row) else { return };
        self.quiz.pick = Some(i);
        self.quiz.shown.clear();
        if let Some(w) = self.ui() {
            w.set_qz_guess_text(self.quiz.songs[i].label.as_str().into());
            w.set_qz_suggestions(ModelRc::default());
            w.set_qz_has_pick(true);
        }
    }

    pub fn quiz_guess(&mut self) {
        let Some(id) = self.quiz.pick.and_then(|i| self.quiz.songs.get(i)).map(|s| s.id.clone()) else {
            return;
        };
        self.quiz_send_attempt(Some(id));
    }

    pub fn quiz_skip(&mut self) {
        self.quiz_send_attempt(None);
    }

    fn quiz_send_attempt(&mut self, guess: Option<String>) {
        if self.quiz.busy || !self.quiz.started {
            return;
        }
        let Some(n) = self.quiz.game.next_attempt() else { return };
        self.quiz_set_busy(true);
        let gen = self.quiz.gen;
        let who = self.quiz_who();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let r = bandle::attempt(&client, &who, n, guess.as_deref());
            post(move |app| app.on_quiz_attempt(gen, r));
        });
    }

    fn on_quiz_attempt(&mut self, gen: u64, r: Result<Attempt, NkError>) {
        if gen != self.quiz.gen {
            return;
        }
        self.quiz_set_busy(false);
        match r {
            Ok(a) => {
                if !self.quiz.game.record(a) {
                    return self.quiz_resync();
                }
                self.quiz.pick = None;
                self.quiz.shown.clear();
                self.quiz.status.in_progress = true;
                self.quiz_pause_clip();
                if let Some(w) = self.ui() {
                    w.set_qz_guess_text("".into());
                    w.set_qz_suggestions(ModelRc::default());
                    w.set_qz_has_pick(false);
                }
                self.quiz.clip = None;
                self.quiz_render_game();
                if self.quiz.game.finished() {
                    self.quiz_complete();
                } else {
                    self.quiz_fetch_clip(true);
                }
            }
            // Out of step with the server (played elsewhere meanwhile): take its state.
            Err(NkError::Http(400 | 409)) => self.quiz_resync(),
            Err(e) => self.quiz_error(format!("Couldn't send that: {e}")),
        }
    }

    /// Reloads today's state from the server and shows the matching view.
    fn quiz_resync(&mut self) {
        let view = self.quiz.view;
        self.quiz_load();
        // After the reload, a finished game opens its results; otherwise the game continues.
        self.quiz.view = view;
    }

    /// Sends the finished game; the reply holds today's answer.
    fn quiz_complete(&mut self) {
        if self.quiz.busy {
            return;
        }
        let g = &self.quiz.game;
        let (song_id, song_title) = g.answer_from_win().unwrap_or_default();
        let artist = self.quiz.songs.iter().find(|s| s.id == song_id).map(|s| s.original_artists.clone()).unwrap_or_default();
        let body = CompleteBody {
            won: g.won(),
            attempt_number: g.attempts().len() as u8,
            song_id,
            song_title,
            artist,
            attempts: g.attempts().to_vec(),
        };
        self.quiz_set_busy(true);
        let gen = self.quiz.gen;
        let who = self.quiz_who();
        let client = self.client.clone();
        std::thread::spawn(move || {
            let finished = bandle::complete(&client, &who, &body);
            let user = bandle::user_data(&client, &who);
            post(move |app| app.on_quiz_completed(gen, finished, user));
        });
    }

    fn on_quiz_completed(&mut self, gen: u64, finished: Result<Finished, NkError>, user: Result<UserData, NkError>) {
        if gen != self.quiz.gen {
            return;
        }
        self.quiz_set_busy(false);
        let user = user.ok();
        let finished = match finished {
            Ok(f) => Some(f),
            // Already saved (a retry, or finished on the website): use the stored result.
            Err(NkError::Http(409)) => user.as_ref().and_then(|u| u.last.clone()),
            Err(e) => return self.quiz_error(format!("Couldn't save your result: {e}. Go back and press Resume to retry.")),
        };
        if let Some(u) = user {
            self.quiz.user = u;
        }
        // The reply may leave the answer out on a loss; the stored result has it.
        let finished = finished.map(|mut f| {
            if let Some(last) = &self.quiz.user.last {
                if f.song_title.is_empty() {
                    f.song_id = last.song_id.clone();
                    f.song_title = last.song_title.clone();
                    f.artist = last.artist.clone();
                }
            }
            f
        });
        self.quiz.finished = finished;
        self.quiz.status.has_played = true;
        self.quiz.status.in_progress = false;
        self.quiz_show_results();
    }

    // ---- results --------------------------------------------------------------------------------

    fn quiz_show_results(&mut self) {
        self.quiz_pause_clip();
        self.quiz.view = RESULTS;
        self.quiz_render_results();
        self.quiz_load_songs();
        // Everyone's numbers include the answer, so only now that the game is over.
        if self.quiz.everyone.is_none() && self.quiz.status.has_played {
            let gen = self.quiz.gen;
            let client = self.client.clone();
            std::thread::spawn(move || {
                let r = bandle::global_today(&client);
                post(move |app| {
                    if gen == app.quiz.gen {
                        app.quiz.everyone = r.ok();
                        if app.quiz.view == RESULTS {
                            app.quiz_render_results();
                        }
                    }
                });
            });
        }
    }

    /// Today's answer in the catalog. Bandle songs have ids of their own, so it goes by title,
    /// singers and artists (the singers come from the answer list).
    fn quiz_answer_song(&self) -> Option<nk_core::models::Song> {
        let f = self.quiz.finished.as_ref()?;
        let LoadState::Ready(c) = &self.state.catalog else { return None };
        let answer = self.quiz.songs.iter().find(|s| !f.song_id.is_empty() && s.id == f.song_id);
        let (title, artists, singers) = match answer {
            Some(a) => (a.title.as_str(), a.original_artists.as_str(), a.cover_artists.as_str()),
            None => (f.song_title.as_str(), f.artist.as_str(), ""),
        };
        c.song_by_credits(title, artists, singers).cloned()
    }

    fn quiz_render_results(&mut self) {
        let f = self.quiz.finished.clone();
        let won = f.as_ref().is_some_and(|f| f.won);
        let tries = f.as_ref().map_or(0, |f| f.attempts.len());
        let title = match (&f, won) {
            (None, _) => "You've played today's challenge".to_owned(),
            (_, true) if tries == 1 => "You got it on the first try!".to_owned(),
            (_, true) => format!("You got it in {tries} tries!"),
            (_, false) => "Better luck tomorrow!".to_owned(),
        };
        let answer = f
            .as_ref()
            .filter(|f| !f.song_title.is_empty())
            .map_or_else(|| "Today's song".to_owned(), |f| f.song_title.clone());
        let artist = f.as_ref().map(|f| f.artist.clone()).unwrap_or_default();
        let u = &self.quiz.user;
        let win_rate = win_percent(u.played, u.won);
        let my_stats = format!(
            "Played {} · Won {}% · Current streak {} · Best streak {}",
            u.played, win_rate, u.streak, u.longest_streak
        );
        let most = u.distribution.iter().copied().max().unwrap_or(0).max(1);
        let distribution: Vec<BarRow> = u
            .distribution
            .iter()
            .enumerate()
            .map(|(i, &n)| BarRow {
                label: (i + 1).to_string().into(),
                value: n.to_string().into(),
                fraction: n as f32 / most as f32,
                // Highlights today's winning attempt.
                playable: won && i + 1 == tries,
            })
            .collect();
        let everyone = self
            .quiz
            .everyone
            .as_ref()
            .map(|g| {
                format!(
                    "{} players · {}% got it · {:.1} tries on average",
                    g.players,
                    g.win_rate.round(),
                    g.average_attempt
                )
            })
            .unwrap_or_default();
        let playable = self.quiz_answer_song().is_some();
        if let Some(w) = self.ui() {
            w.set_qz_won(won);
            w.set_qz_result_title(title.into());
            w.set_qz_answer_title(answer.into());
            w.set_qz_answer_artist(artist.into());
            w.set_qz_answer_playable(playable);
            w.set_qz_my_stats(my_stats.into());
            w.set_qz_distribution(ModelRc::new(VecModel::from(distribution)));
            w.set_qz_everyone(everyone.into());
            w.set_qz_view(RESULTS);
            w.set_qz_load_state(1);
        }
    }

    pub fn quiz_play_answer(&mut self) {
        if self.listen_guard_needed() {
            self.listen_confirm_leave(move |a| a.quiz_play_answer());
            return;
        }
        let Some(song) = self.quiz_answer_song() else { return };
        self.quiz_close_clip();
        self.quiz.paused_song = false;
        if let Some(url) = self.state.play_list(vec![song], 0) {
            self.queued_setlist = None;
            self.start(url);
        }
    }

    // ---- leaderboard ----------------------------------------------------------------------------

    pub fn quiz_show_board(&mut self) {
        if self.quiz.view != BOARD {
            self.quiz.board_from = self.quiz.view;
        }
        self.quiz_pause_clip();
        self.quiz.view = BOARD;
        if let Some(w) = self.ui() {
            w.set_qz_view(BOARD);
            w.set_qz_load_state(1);
        }
        self.quiz_board_tab(self.quiz.board_tab);
    }

    pub fn quiz_board_tab(&mut self, tab: i32) {
        let board = Board::from_index(tab);
        self.quiz.board_tab = tab;
        self.quiz.board_gen += 1;
        let bgen = self.quiz.board_gen;
        let user_id = match &self.library.st.session {
            nk_app::state::Session::SignedIn { claims, .. } => Some(claims.user_id.clone()),
            _ => None,
        };
        let want_ranks = user_id.is_some() && self.quiz.ranks.is_none();
        let mine = match (&user_id, &self.quiz.ranks) {
            (None, _) => "Guest results don't count on the leaderboard. Sign in from Library to take part.".to_owned(),
            (Some(_), Some(r)) => ranks_line(r),
            (Some(_), None) => String::new(),
        };
        if let Some(w) = self.ui() {
            w.set_qz_board_tab(tab);
            w.set_qz_board_state(0);
            w.set_qz_my_ranks(mine.into());
        }
        let client = self.client.clone();
        std::thread::spawn(move || {
            let rows = bandle::board(&client, board);
            let ranks = if want_ranks { user_id.and_then(|id| bandle::ranks(&client, &id).ok()) } else { None };
            post(move |app| app.on_quiz_board(bgen, rows, ranks));
        });
    }

    fn on_quiz_board(&mut self, bgen: u64, page: Result<BoardPage, NkError>, ranks: Option<Ranks>) {
        if bgen != self.quiz.board_gen {
            return;
        }
        if let Some(r) = ranks {
            if let Some(w) = self.ui() {
                w.set_qz_my_ranks(ranks_line(&r).into());
            }
            self.quiz.ranks = Some(r);
        }
        let columns: Vec<SharedString> = Board::from_index(self.quiz.board_tab).columns().iter().map(|&c| c.into()).collect();
        let Some(w) = self.ui() else { return };
        w.set_qz_board_columns(ModelRc::new(VecModel::from(columns)));
        match page {
            Ok(page) => {
                let stats: Vec<QuizBoardStat> = page
                    .stats
                    .iter()
                    .map(|st| QuizBoardStat {
                        label: st.label.as_str().into(),
                        value: st.value.as_str().into(),
                        rate: st.rate.as_str().into(),
                        good: match st.good {
                            Some(true) => 1,
                            Some(false) => 2,
                            None => 0,
                        },
                    })
                    .collect();
                let model = Rc::new(VecModel::from(page.rows.iter().map(board_row).collect::<Vec<_>>()));
                self.quiz.board_model = Some(model.clone());
                w.set_qz_board_title(page.title.as_str().into());
                w.set_qz_board_stats(ModelRc::new(VecModel::from(stats)));
                w.set_qz_board_rows(ModelRc::from(model));
                w.set_qz_board_state(1);
                self.quiz_board_avatars(bgen, &page.rows);
            }
            Err(_) => {
                self.quiz.board_model = None;
                w.set_qz_board_rows(ModelRc::default());
                w.set_qz_board_state(2);
            }
        }
    }

    fn quiz_board_avatars(&mut self, bgen: u64, rows: &[BoardRow]) {
        let width = ThumbSize::List.decode_width(self.scale);
        let img_gen = self.image_gen.get();
        for (i, r) in rows.iter().enumerate() {
            let Some(url) = resolve_avatar_url(&r.avatar) else { continue };
            self.loader.request(url, width, img_gen, move |rgba| {
                post(move |a| a.on_quiz_board_avatar(bgen, i, rgba));
            });
        }
    }

    fn on_quiz_board_avatar(&mut self, bgen: u64, index: usize, rgba: Rgba) {
        if bgen != self.quiz.board_gen {
            return;
        }
        if let Some(m) = &self.quiz.board_model {
            if let Some(mut row) = m.row_data(index) {
                row.avatar = to_slint(&rgba);
                m.set_row_data(index, row);
            }
        }
    }

    // ---- clip audio -----------------------------------------------------------------------------

    pub fn quiz_clip_toggle(&mut self) {
        let Some(clip) = self.quiz.clip.clone() else { return };
        if self.quiz.clip_playing {
            if let Some(e) = &self.quiz.clip_engine {
                e.pause();
            }
            return;
        }
        // Pause the song (it keeps its place); leaving the page resumes it.
        if self.playing {
            self.play_pause();
            self.quiz.paused_song = true;
        }
        let volume = if self.muted_volume.is_some() { 0.0 } else { self.settings.volume };
        let engine = self.quiz.clip_engine.get_or_insert_with(|| {
            let (engine, events) = Engine::start(Box::new(|| {
                CpalSink::open_with_tap(None).map(|s| Box::new(s) as Box<dyn AudioSink>)
            }));
            std::thread::Builder::new()
                .name("nk-quiz-events".into())
                .spawn(move || {
                    for event in events {
                        post(move |app| app.on_quiz_clip_event(event));
                    }
                })
                .expect("spawn quiz event thread");
            engine
        });
        engine.set_volume_nonlinear(volume);
        if !self.quiz.clip_loaded {
            self.quiz.clip_id = engine.load(clip.url);
            self.quiz.clip_loaded = true;
        }
        engine.play();
    }

    fn on_quiz_clip_event(&mut self, event: PlayerEvent) {
        if event.id() != self.quiz.clip_id || self.quiz.clip_engine.is_none() {
            return;
        }
        let secs = self.quiz.clip.as_ref().map_or(0, |c| c.clip_secs);
        match event {
            // A clip that finished loading after the player left the game stays quiet.
            PlayerEvent::Playing { .. } if self.screen != crate::screens::Screen::Quiz || self.quiz.view != GAME => {
                if let Some(e) = &self.quiz.clip_engine {
                    e.pause();
                }
            }
            PlayerEvent::Playing { .. } => self.quiz_set_clip_playing(true),
            PlayerEvent::Paused { .. } => self.quiz_set_clip_playing(false),
            PlayerEvent::Position { ms, duration_ms, .. } => {
                let total = duration_ms.filter(|&d| d > 0).unwrap_or(secs as u64 * 1000).max(1);
                if let Some(w) = self.ui() {
                    w.set_qz_clip_progress(ms as f32 / total as f32);
                    w.set_qz_clip_time(clip_time(ms, total).into());
                }
            }
            PlayerEvent::Ended { .. } => {
                // Play again from the start next time.
                self.quiz.clip_loaded = false;
                self.quiz_set_clip_playing(false);
                if let Some(w) = self.ui() {
                    w.set_qz_clip_progress(0.0);
                    w.set_qz_clip_time(clip_time(0, secs as u64 * 1000).into());
                }
            }
            PlayerEvent::Error { message, .. } => {
                self.quiz.clip_loaded = false;
                self.quiz_set_clip_playing(false);
                self.quiz_error(format!("Couldn't play the clip: {message}"));
            }
            PlayerEvent::Loading { .. } => {}
        }
    }

    fn quiz_set_clip_playing(&mut self, playing: bool) {
        self.quiz.clip_playing = playing;
        if let Some(w) = self.ui() {
            w.set_qz_clip_playing(playing);
        }
    }

    /// Pauses the clip, also one still loading (the engine runs commands in order).
    fn quiz_pause_clip(&mut self) {
        if let Some(e) = &self.quiz.clip_engine {
            e.pause();
        }
    }

    /// The clip follows the volume slider and mute.
    pub(crate) fn quiz_set_volume(&self, level: f32) {
        if let Some(e) = &self.quiz.clip_engine {
            e.set_volume_nonlinear(level);
        }
    }

    /// Shuts the clip engine down and gives the song back if the Quiz paused it.
    fn quiz_close_clip(&mut self) {
        if let Some(e) = self.quiz.clip_engine.take() {
            e.quit();
        }
        self.quiz.clip_loaded = false;
        self.quiz_set_clip_playing(false);
        if std::mem::take(&mut self.quiz.paused_song) && !self.playing {
            self.play_pause();
        }
    }
}
