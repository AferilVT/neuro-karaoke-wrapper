//! Quiz (the website's /quiz): the Daily Bandle Challenge. Guess today's song in 6 tries from
//! clips that get longer each try. The game rules live in `nk_logic::bandle_state`; this file
//! holds the page's state, its server calls and its screen. Clips play on a small engine of their
//! own, created on the page and shut down when leaving it, so the paused song keeps its place.
use crate::app::{NeuroApp, Screen};
use crate::phase2_state::{ActiveInput, P2Msg};
use crate::theme::{transparent, with_alpha, Colors};
use crate::widgets::{icon, status_message};
use crate::motion;
use gpui::prelude::FluentBuilder;
use gpui::*;
use nk_audio::engine::{Engine, EngineHandle, PlayerEvent};
use nk_audio::sink::{AudioSink, CpalSink};
use nk_core::api::bandle::{
    self, AnswerSong, Attempt, Board, BoardPage, Clip, CompleteBody, Finished, GlobalToday, PlayStatus, Ranks, Status,
    Today, UserData,
};
use nk_core::NkError;
use nk_logic::bandle_state::{
    clip_lengths, clip_time, countdown, is_today, needs_reload, secs_to_next_utc_day, skip_label, suggestions,
    win_percent, Game, LoadMark, MAX_ATTEMPTS,
};
use std::sync::mpsc::Receiver;

const SUGGESTIONS: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum QuizView {
    #[default]
    Cards,
    Game,
    Results,
    Board,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Load {
    #[default]
    Loading,
    Ready,
    Failed(String),
}

/// Replies from the quiz's background calls. `gen` drops replies to an older load.
pub enum QuizMsg {
    Loaded {
        gen: u64,
        signed_in: bool,
        status: Result<PlayStatus, NkError>,
        user: Result<UserData, NkError>,
        today: Result<Today, NkError>,
    },
    Songs(Result<Vec<AnswerSong>, NkError>),
    Started { gen: u64, res: Result<(), NkError> },
    Clip { gen: u64, n: u8, autoplay: bool, res: Result<Clip, NkError> },
    Attempt { gen: u64, res: Result<Attempt, NkError> },
    Completed { gen: u64, finished: Result<Finished, NkError>, user: Result<UserData, NkError> },
    Everyone { gen: u64, res: Result<GlobalToday, NkError> },
    Board { bgen: u64, page: Result<BoardPage, NkError>, ranks: Option<Ranks> },
}

#[derive(Default)]
pub struct Quiz {
    gen: u64,
    /// When the last load started and for whom (see `needs_reload`).
    mark: Option<LoadMark>,
    pub view: QuizView,
    pub load: Load,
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
    pub guess: String,
    busy: bool,
    error: Option<String>,
    clip: Option<Clip>,
    clip_engine: Option<EngineHandle>,
    clip_rx: Option<Receiver<PlayerEvent>>,
    clip_id: u64,
    clip_loaded: bool,
    clip_playing: bool,
    clip_ms: u64,
    clip_total_ms: u64,
    /// The Quiz paused the song that was playing; leaving the page resumes it.
    paused_song: bool,
    finished: Option<Finished>,
    everyone: Option<GlobalToday>,
    /// Leaderboard tab: 0 today, 1 week, 2 month, 3 all time.
    board_tab: i32,
    board_gen: u64,
    /// The view the leaderboard returns to.
    board_from: QuizView,
    ranks: Option<Ranks>,
    board: Option<BoardPage>,
    board_load: Load,
    my_ranks: String,
}

fn now() -> u64 {
    nk_core::auth::now_secs()
}

fn attempt_text(a: &Attempt) -> String {
    match a.status {
        Status::Skipped => "Skipped".to_owned(),
        _ => a.guessed_title.clone().unwrap_or_else(|| "Guess".to_owned()),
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

fn play_label(q: &Quiz) -> &'static str {
    if q.status.has_played {
        "See Today's Results"
    } else if q.status.in_progress || !q.game.attempts().is_empty() {
        "Resume Today's Challenge"
    } else {
        "Play Today's Challenge"
    }
}

fn result_title(f: Option<&Finished>) -> String {
    match f {
        None => "You've played today's challenge".to_owned(),
        Some(f) if f.won && f.attempts.len() == 1 => "You got it on the first try!".to_owned(),
        Some(f) if f.won => format!("You got it in {} tries!", f.attempts.len()),
        Some(_) => "Better luck tomorrow!".to_owned(),
    }
}

const CORRECT: u32 = 0x22C55E;
const WRONG: u32 = 0xEF4444;

impl NeuroApp {
    /// The Bandle guest id is kept in settings, so a guest's game and streak survive a restart.
    pub fn init_bandle_guest(&mut self) {
        if self.settings.bandle_guest_id.is_empty() {
            self.settings.bandle_guest_id = bandle::new_guest_id();
            self.save_settings();
        }
        self.p2.guest_id = self.settings.bandle_guest_id.clone();
    }

    fn quiz_post(&self) -> impl Fn(QuizMsg) + Send + 'static {
        let tx = self.p2.tx.clone();
        move |m| {
            let _ = tx.send(P2Msg::Quiz(m));
        }
    }

    // ---- page lifecycle -------------------------------------------------------------------------

    /// Opening the Quiz: loads today's state if it's stale.
    pub fn quiz_enter(&mut self) {
        if self.quiz_stale() {
            self.quiz_close_clip();
            self.quiz_load();
        }
    }

    /// Leaving the Quiz: the clip stops and the paused song carries on.
    pub fn quiz_leave(&mut self) {
        self.quiz_close_clip();
        if self.p2.active_input == ActiveInput::QuizGuess {
            self.p2.active_input = ActiveInput::None;
        }
    }

    /// A new UTC day, a sign-in or sign-out, or a server still on yesterday's challenge.
    fn quiz_stale(&self) -> bool {
        let who = self.p2.who();
        let date = self.p2.quiz.today.as_ref().map(|t| t.date.clone());
        needs_reload(self.p2.quiz.mark.as_ref(), &who, date.as_deref(), now())
    }

    /// Called from the poll loop: clip events, and a reload at 00:00 UTC.
    pub fn quiz_poll(&mut self) -> bool {
        let mut dirty = false;
        let events: Vec<PlayerEvent> = match &self.p2.quiz.clip_rx {
            Some(rx) => rx.try_iter().collect(),
            None => Vec::new(),
        };
        for ev in events {
            self.quiz_on_clip_event(ev);
            dirty = true;
        }
        if self.screen == Screen::Quiz && !self.p2.quiz.busy && self.quiz_stale() {
            self.quiz_close_clip();
            self.quiz_load();
            dirty = true;
        }
        dirty
    }

    pub fn quiz_retry(&mut self) {
        self.quiz_load();
    }

    /// Today's state: played or not, a game in progress, your stats, whether today is playable.
    fn quiz_load(&mut self) {
        let q = &mut self.p2.quiz;
        q.gen += 1;
        let gen = q.gen;
        let who = self.p2.who();
        let q = &mut self.p2.quiz;
        // Marked at the start, so a slow or failing load isn't restarted every tick.
        q.mark = Some(LoadMark { started_at: now(), who: who.clone() });
        q.clip_loaded = false;
        q.clip_playing = false;
        q.view = QuizView::Cards;
        q.busy = false;
        q.started = false;
        q.finished = None;
        q.everyone = None;
        q.clip = None;
        q.ranks = None;
        q.error = None;
        q.load = Load::Loading;
        self.quiz_pause_clip();
        let client = self.client.clone();
        let post = self.quiz_post();
        let _ = std::thread::Builder::new().name("nk-gpui-quiz".into()).spawn(move || {
            let status = bandle::has_played(&client, &who);
            let user = bandle::user_data(&client, &who);
            let today = bandle::today(&client, &who);
            let signed_in = who.token.is_some();
            post(QuizMsg::Loaded { gen, signed_in, status, user, today });
        });
    }

    pub fn on_quiz_msg(&mut self, msg: QuizMsg) {
        match msg {
            QuizMsg::Loaded { gen, signed_in, status, user, today } => self.on_quiz_loaded(gen, signed_in, status, user, today),
            QuizMsg::Songs(res) => {
                self.p2.quiz.songs_loading = false;
                match res {
                    Ok(s) => self.p2.quiz.songs = s,
                    Err(e) => self.p2.quiz.error = Some(format!("Couldn't load the song list: {e}")),
                }
            }
            QuizMsg::Started { gen, res } => self.on_quiz_started(gen, res),
            QuizMsg::Clip { gen, n, autoplay, res } => self.on_quiz_clip(gen, n, autoplay, res),
            QuizMsg::Attempt { gen, res } => self.on_quiz_attempt(gen, res),
            QuizMsg::Completed { gen, finished, user } => self.on_quiz_completed(gen, finished, user),
            QuizMsg::Everyone { gen, res } => {
                if gen == self.p2.quiz.gen {
                    self.p2.quiz.everyone = res.ok();
                }
            }
            QuizMsg::Board { bgen, page, ranks } => self.on_quiz_board(bgen, page, ranks),
        }
    }

    fn on_quiz_loaded(
        &mut self,
        gen: u64,
        signed_in: bool,
        status: Result<PlayStatus, NkError>,
        user: Result<UserData, NkError>,
        today: Result<Today, NkError>,
    ) {
        if gen != self.p2.quiz.gen {
            return;
        }
        let unauthorized = [status.as_ref().err(), user.as_ref().err(), today.as_ref().err()]
            .iter()
            .any(|e| matches!(e, Some(NkError::Http(401))));
        if unauthorized && signed_in && self.p2.signed_in() {
            // The sign-in expired: carry on as a guest.
            self.p2.lib.sign_out_expired();
            self.after_sign_out();
            return self.quiz_load();
        }
        let (status, user, today) = match (status, user, today) {
            (Ok(s), Ok(u), Ok(t)) => (s, u, t),
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => {
                self.p2.quiz.load = Load::Failed(format!("Couldn't load today's challenge: {e}"));
                return;
            }
        };
        let t = now();
        let q = &mut self.p2.quiz;
        let resync_view = q.view;
        q.game = if status.in_progress { Game::resume(status.attempts.clone()) } else { Game::new() };
        q.started = status.in_progress;
        if status.has_played {
            q.finished = user.last.clone().filter(|_| user.last_date.as_deref().is_some_and(|d| is_today(d, t)));
        }
        q.status = status;
        q.user = user;
        q.today = Some(today);
        q.load = Load::Ready;
        // A resync from the game: a finished game opens its results, a live one carries on.
        match resync_view {
            QuizView::Game if q.status.has_played => self.quiz_show_results(),
            QuizView::Game if q.started => self.quiz_play(),
            QuizView::Board => self.quiz_board_tab(self.p2.quiz.board_tab),
            _ => self.p2.quiz.view = QuizView::Cards,
        }
    }

    pub fn quiz_back(&mut self) {
        let q = &mut self.p2.quiz;
        match q.view {
            QuizView::Board => q.view = q.board_from,
            _ => {
                q.view = QuizView::Cards;
                self.quiz_pause_clip();
            }
        }
        if self.p2.active_input == ActiveInput::QuizGuess {
            self.p2.active_input = ActiveInput::None;
        }
    }

    // ---- the game -------------------------------------------------------------------------------

    pub fn quiz_play(&mut self) {
        if self.p2.quiz.status.has_played {
            return self.quiz_show_results();
        }
        self.p2.quiz.view = QuizView::Game;
        self.p2.quiz.error = None;
        self.quiz_load_songs();
        if self.p2.quiz.game.finished() {
            // Every attempt is in but the result never reached the server.
            return self.quiz_complete();
        }
        if !self.p2.quiz.started {
            return self.quiz_start();
        }
        if self.p2.quiz.clip.is_none() {
            self.quiz_fetch_clip(false);
        }
    }

    fn quiz_load_songs(&mut self) {
        let q = &mut self.p2.quiz;
        if !q.songs.is_empty() || q.songs_loading {
            return;
        }
        q.songs_loading = true;
        let who = self.p2.who();
        let client = self.client.clone();
        let post = self.quiz_post();
        let _ = std::thread::Builder::new().name("nk-gpui-qsongs".into()).spawn(move || {
            post(QuizMsg::Songs(bandle::songs(&client, &who)));
        });
    }

    fn quiz_start(&mut self) {
        self.p2.quiz.busy = true;
        let gen = self.p2.quiz.gen;
        let who = self.p2.who();
        let client = self.client.clone();
        let post = self.quiz_post();
        let _ = std::thread::Builder::new().name("nk-gpui-qstart".into()).spawn(move || {
            post(QuizMsg::Started { gen, res: bandle::start(&client, &who) });
        });
    }

    fn on_quiz_started(&mut self, gen: u64, r: Result<(), NkError>) {
        if gen != self.p2.quiz.gen {
            return;
        }
        self.p2.quiz.busy = false;
        match r {
            Ok(()) => {
                self.p2.quiz.started = true;
                self.quiz_fetch_clip(false);
            }
            // Already finished today (on the website, say): reload, which shows the results.
            Err(NkError::Http(409)) => self.quiz_resync(),
            Err(e) => self.p2.quiz.error = Some(format!("Couldn't start today's game: {e}")),
        }
    }

    /// Fetches the clip for the attempt being played; `autoplay` plays it when it arrives.
    fn quiz_fetch_clip(&mut self, autoplay: bool) {
        let Some(n) = self.p2.quiz.game.next_attempt() else { return };
        let q = &mut self.p2.quiz;
        q.clip = None;
        q.clip_loaded = false;
        q.clip_playing = false;
        q.clip_ms = 0;
        let gen = q.gen;
        let who = self.p2.who();
        let client = self.client.clone();
        let post = self.quiz_post();
        let _ = std::thread::Builder::new().name("nk-gpui-qclip".into()).spawn(move || {
            post(QuizMsg::Clip { gen, n, autoplay, res: bandle::clip(&client, &who, n) });
        });
    }

    fn on_quiz_clip(&mut self, gen: u64, n: u8, autoplay: bool, r: Result<Clip, NkError>) {
        if gen != self.p2.quiz.gen || self.p2.quiz.game.next_attempt() != Some(n) {
            return;
        }
        match r {
            Ok(clip) => {
                self.p2.quiz.clip_total_ms = clip.clip_secs as u64 * 1000;
                self.p2.quiz.clip_ms = 0;
                self.p2.quiz.clip = Some(clip);
                if autoplay && self.screen == Screen::Quiz && self.p2.quiz.view == QuizView::Game {
                    self.quiz_clip_toggle();
                }
            }
            Err(e) => self.p2.quiz.error = Some(format!("Couldn't load the clip: {e}")),
        }
    }

    /// The guess box changed: new suggestions, and the earlier pick no longer stands.
    pub fn quiz_guess_edited(&mut self) {
        let q = &mut self.p2.quiz;
        q.pick = None;
        q.shown = suggestions(&q.songs, &q.guess, SUGGESTIONS);
    }

    pub fn quiz_pick(&mut self, row: usize) {
        let q = &mut self.p2.quiz;
        let Some(&i) = q.shown.get(row) else { return };
        q.pick = Some(i);
        q.shown.clear();
        q.guess = q.songs[i].label.clone();
    }

    pub fn quiz_guess(&mut self) {
        let q = &self.p2.quiz;
        let Some(id) = q.pick.and_then(|i| q.songs.get(i)).map(|s| s.id.clone()) else { return };
        self.quiz_send_attempt(Some(id));
    }

    pub fn quiz_skip(&mut self) {
        self.quiz_send_attempt(None);
    }

    fn quiz_send_attempt(&mut self, guess: Option<String>) {
        let q = &mut self.p2.quiz;
        if q.busy || !q.started {
            return;
        }
        let Some(n) = q.game.next_attempt() else { return };
        q.busy = true;
        q.error = None;
        let gen = q.gen;
        let who = self.p2.who();
        let client = self.client.clone();
        let post = self.quiz_post();
        let _ = std::thread::Builder::new().name("nk-gpui-qtry".into()).spawn(move || {
            post(QuizMsg::Attempt { gen, res: bandle::attempt(&client, &who, n, guess.as_deref()) });
        });
    }

    fn on_quiz_attempt(&mut self, gen: u64, r: Result<Attempt, NkError>) {
        if gen != self.p2.quiz.gen {
            return;
        }
        self.p2.quiz.busy = false;
        match r {
            Ok(a) => {
                if !self.p2.quiz.game.record(a) {
                    return self.quiz_resync();
                }
                let q = &mut self.p2.quiz;
                q.pick = None;
                q.shown.clear();
                q.guess.clear();
                q.status.in_progress = true;
                q.clip = None;
                self.quiz_pause_clip();
                if self.p2.quiz.game.finished() {
                    self.quiz_complete();
                } else {
                    self.quiz_fetch_clip(true);
                }
            }
            // Out of step with the server (played elsewhere meanwhile): take its state.
            Err(NkError::Http(400 | 409)) => self.quiz_resync(),
            Err(e) => self.p2.quiz.error = Some(format!("Couldn't send that: {e}")),
        }
    }

    /// Reloads today's state from the server and shows the matching view.
    fn quiz_resync(&mut self) {
        let view = self.p2.quiz.view;
        self.quiz_load();
        // After the reload, a finished game opens its results; otherwise the game continues.
        self.p2.quiz.view = view;
    }

    /// Sends the finished game; the reply holds today's answer.
    fn quiz_complete(&mut self) {
        let q = &self.p2.quiz;
        if q.busy {
            return;
        }
        let g = &q.game;
        let (song_id, song_title) = g.answer_from_win().unwrap_or_default();
        let artist = q.songs.iter().find(|s| s.id == song_id).map(|s| s.original_artists.clone()).unwrap_or_default();
        let body = CompleteBody {
            won: g.won(),
            attempt_number: g.attempts().len() as u8,
            song_id,
            song_title,
            artist,
            attempts: g.attempts().to_vec(),
        };
        self.p2.quiz.busy = true;
        let gen = self.p2.quiz.gen;
        let who = self.p2.who();
        let client = self.client.clone();
        let post = self.quiz_post();
        let _ = std::thread::Builder::new().name("nk-gpui-qfin".into()).spawn(move || {
            let finished = bandle::complete(&client, &who, &body);
            let user = bandle::user_data(&client, &who);
            post(QuizMsg::Completed { gen, finished, user });
        });
    }

    fn on_quiz_completed(&mut self, gen: u64, finished: Result<Finished, NkError>, user: Result<UserData, NkError>) {
        if gen != self.p2.quiz.gen {
            return;
        }
        self.p2.quiz.busy = false;
        let user = user.ok();
        let finished = match finished {
            Ok(f) => Some(f),
            // Already saved (a retry, or finished on the website): use the stored result.
            Err(NkError::Http(409)) => user.as_ref().and_then(|u| u.last.clone()),
            Err(e) => {
                self.p2.quiz.error = Some(format!("Couldn't save your result: {e}. Go back and press Resume to retry."));
                return;
            }
        };
        let q = &mut self.p2.quiz;
        if let Some(u) = user {
            q.user = u;
        }
        // The reply may leave the answer out on a loss; the stored result has it.
        let finished = finished.map(|mut f| {
            if let Some(last) = &q.user.last {
                if f.song_title.is_empty() {
                    f.song_id = last.song_id.clone();
                    f.song_title = last.song_title.clone();
                    f.artist = last.artist.clone();
                }
            }
            f
        });
        q.finished = finished;
        q.status.has_played = true;
        q.status.in_progress = false;
        self.quiz_show_results();
    }

    // ---- results --------------------------------------------------------------------------------

    fn quiz_show_results(&mut self) {
        self.quiz_pause_clip();
        self.p2.quiz.view = QuizView::Results;
        self.quiz_load_songs();
        // Everyone's numbers include the answer, so only now that the game is over.
        if self.p2.quiz.everyone.is_none() && self.p2.quiz.status.has_played {
            let gen = self.p2.quiz.gen;
            let client = self.client.clone();
            let post = self.quiz_post();
            let _ = std::thread::Builder::new().name("nk-gpui-qall".into()).spawn(move || {
                post(QuizMsg::Everyone { gen, res: bandle::global_today(&client) });
            });
        }
    }

    /// Today's answer in the catalog. Bandle songs have ids of their own, so it goes by title,
    /// singers and artists (the singers come from the answer list).
    fn quiz_answer_song(&self) -> Option<nk_core::models::Song> {
        let q = &self.p2.quiz;
        let f = q.finished.as_ref()?;
        let answer = q.songs.iter().find(|s| !f.song_id.is_empty() && s.id == f.song_id);
        let (title, artists, singers) = match answer {
            Some(a) => (a.title.as_str(), a.original_artists.as_str(), a.cover_artists.as_str()),
            None => (f.song_title.as_str(), f.artist.as_str(), ""),
        };
        self.catalog.song_by_credits(title, artists, singers).cloned()
    }

    pub fn quiz_play_answer(&mut self) {
        let Some(song) = self.quiz_answer_song() else { return };
        self.quiz_close_clip();
        self.p2.quiz.paused_song = false;
        self.play_list(vec![song], 0);
    }

    // ---- leaderboard ----------------------------------------------------------------------------

    pub fn quiz_show_board(&mut self) {
        let q = &mut self.p2.quiz;
        if q.view != QuizView::Board {
            q.board_from = q.view;
        }
        q.view = QuizView::Board;
        self.quiz_pause_clip();
        self.quiz_board_tab(self.p2.quiz.board_tab);
    }

    pub fn quiz_board_tab(&mut self, tab: i32) {
        let board = Board::from_index(tab);
        let user_id = self.p2.claims().map(|c| c.user_id.clone());
        let q = &mut self.p2.quiz;
        q.board_tab = tab;
        q.board_gen += 1;
        let bgen = q.board_gen;
        let want_ranks = user_id.is_some() && q.ranks.is_none();
        q.my_ranks = match (&user_id, &q.ranks) {
            (None, _) => "Guest results don't count on the leaderboard. Sign in from Library to take part.".to_owned(),
            (Some(_), Some(r)) => ranks_line(r),
            (Some(_), None) => String::new(),
        };
        q.board_load = Load::Loading;
        let client = self.client.clone();
        let post = self.quiz_post();
        let _ = std::thread::Builder::new().name("nk-gpui-qbrd".into()).spawn(move || {
            let page = bandle::board(&client, board);
            let ranks = if want_ranks { user_id.and_then(|id| bandle::ranks(&client, &id).ok()) } else { None };
            post(QuizMsg::Board { bgen, page, ranks });
        });
    }

    fn on_quiz_board(&mut self, bgen: u64, page: Result<BoardPage, NkError>, ranks: Option<Ranks>) {
        let q = &mut self.p2.quiz;
        if bgen != q.board_gen {
            return;
        }
        if let Some(r) = ranks {
            q.my_ranks = ranks_line(&r);
            q.ranks = Some(r);
        }
        match page {
            Ok(p) => {
                q.board = Some(p);
                q.board_load = Load::Ready;
            }
            Err(e) => {
                q.board = None;
                q.board_load = Load::Failed(e.to_string());
            }
        }
    }

    // ---- clip audio -----------------------------------------------------------------------------

    pub fn quiz_clip_toggle(&mut self) {
        let Some(clip) = self.p2.quiz.clip.clone() else { return };
        if self.p2.quiz.clip_playing {
            if let Some(e) = &self.p2.quiz.clip_engine {
                e.pause();
            }
            return;
        }
        // Pause the song (it keeps its place); leaving the page resumes it.
        if self.playing {
            self.toggle_play_pause();
            self.p2.quiz.paused_song = true;
        }
        let volume = self.volume;
        let q = &mut self.p2.quiz;
        if q.clip_engine.is_none() {
            let (engine, events) =
                Engine::start(Box::new(|| CpalSink::open_with_tap(None).map(|s| Box::new(s) as Box<dyn AudioSink>)));
            q.clip_engine = Some(engine);
            q.clip_rx = Some(events);
        }
        let Some(engine) = &q.clip_engine else { return };
        engine.set_volume(volume);
        if !q.clip_loaded {
            q.clip_id = engine.load(clip.url);
            q.clip_loaded = true;
        }
        engine.play();
    }

    fn quiz_on_clip_event(&mut self, event: PlayerEvent) {
        let on_game = self.screen == Screen::Quiz && self.p2.quiz.view == QuizView::Game;
        let q = &mut self.p2.quiz;
        if event.id() != q.clip_id || q.clip_engine.is_none() {
            return;
        }
        let secs = q.clip.as_ref().map_or(0, |c| c.clip_secs);
        match event {
            // A clip that finished loading after the player left the game stays quiet.
            PlayerEvent::Playing { .. } if !on_game => {
                if let Some(e) = &q.clip_engine {
                    e.pause();
                }
            }
            PlayerEvent::Playing { .. } => q.clip_playing = true,
            PlayerEvent::Paused { .. } => q.clip_playing = false,
            PlayerEvent::Position { ms, duration_ms, .. } => {
                q.clip_total_ms = duration_ms.filter(|&d| d > 0).unwrap_or(secs as u64 * 1000).max(1);
                q.clip_ms = ms;
            }
            PlayerEvent::Ended { .. } => {
                // Play again from the start next time.
                q.clip_loaded = false;
                q.clip_playing = false;
                q.clip_ms = 0;
            }
            PlayerEvent::Error { message, .. } => {
                q.clip_loaded = false;
                q.clip_playing = false;
                q.error = Some(format!("Couldn't play the clip: {message}"));
            }
            PlayerEvent::Loading { .. } => {}
        }
    }

    /// Pauses the clip, also one still loading (the engine runs commands in order).
    fn quiz_pause_clip(&mut self) {
        if let Some(e) = &self.p2.quiz.clip_engine {
            e.pause();
        }
    }

    /// The clip follows the volume slider and mute.
    pub fn quiz_set_volume(&self, level: f32) {
        if let Some(e) = &self.p2.quiz.clip_engine {
            e.set_volume(level);
        }
    }

    /// Shuts the clip engine down and gives the song back if the Quiz paused it.
    fn quiz_close_clip(&mut self) {
        let q = &mut self.p2.quiz;
        if let Some(e) = q.clip_engine.take() {
            e.quit();
        }
        q.clip_rx = None;
        q.clip_loaded = false;
        q.clip_playing = false;
        q.clip_ms = 0;
        if std::mem::take(&mut q.paused_song) && !self.playing {
            self.toggle_play_pause();
        }
    }
}

// =============================================================================
// SCREEN (follows the retired Slint quiz screen)
// =============================================================================

fn card(c: Colors) -> Div {
    div().rounded(px(16.0)).bg(with_alpha(c.bg_secondary, 0.8)).p(px(20.0)).flex().flex_col().gap(px(14.0))
}

pub(crate) fn primary_button(id: &'static str, label: impl Into<SharedString>, enabled: bool, c: Colors) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(20.0))
        .h(px(40.0))
        .rounded(px(20.0))
        .bg(if enabled { c.primary } else { with_alpha(c.primary, 0.4) })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.0))
        .font_weight(FontWeight::BOLD)
        .text_color(c.bg_primary)
        .when(enabled, |el| el.cursor_pointer())
        .child(label.into())
}

fn outline_button(id: &'static str, label: impl Into<SharedString>, enabled: bool, c: Colors) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(18.0))
        .h(px(40.0))
        .rounded(px(20.0))
        .border_1()
        .border_color(c.border_default)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(14.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if enabled { c.text_primary } else { c.text_muted })
        .when(enabled, move |el| el.cursor_pointer().hover(move |s| s.bg(c.bg_hover)))
        .child(label.into())
}

fn sub_header(title: &'static str, note: Option<String>, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(12.0))
        .child(
            div()
                .id("qz-back")
                .size(px(34.0))
                .rounded(px(17.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .active(motion::pressed)
                .hover(move |s| s.bg(c.bg_hover))
                .child(icon("back", 16.0, c.text_secondary))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.quiz_back();
                    cx.notify();
                })),
        )
        .child(div().flex_1().text_size(px(22.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(title))
        .when_some(note, |el, n| el.child(div().text_size(px(13.0)).text_color(c.text_muted).child(n)))
}

fn stat_figure(label: &'static str, value: String, c: Colors) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(div().text_size(px(11.0)).text_color(c.text_muted).child(label))
        .child(div().text_size(px(20.0)).font_weight(FontWeight::BOLD).text_color(c.primary).child(value))
}

pub fn render_quiz(app: &mut NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let q = &app.p2.quiz;
    let body = match (&q.load, q.view) {
        (Load::Loading, _) => status_message("qz-loading", "Loading today's challenge…", c, None),
        (Load::Failed(m), _) => {
            let entity = cx.entity();
            status_message(
                "qz-failed",
                m.clone(),
                c,
                Some(Box::new(move |_, _, cx: &mut App| {
                    entity.update(cx, |this, cx| {
                        this.quiz_retry();
                        cx.notify();
                    });
                })),
            )
        }
        (Load::Ready, QuizView::Cards) => render_cards(app, c, cx).into_any_element(),
        (Load::Ready, QuizView::Game) => render_game(app, c, cx).into_any_element(),
        (Load::Ready, QuizView::Results) => render_results(app, c, cx).into_any_element(),
        (Load::Ready, QuizView::Board) => render_board(app, c, cx).into_any_element(),
    };
    div()
        .id("quiz-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(24.0))
        .pb(px(84.0))
        .flex()
        .flex_col()
        .child(body)
}

fn render_cards(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let q = &app.p2.quiz;
    let invalid = q.today.as_ref().and_then(|t| t.invalid.clone()).unwrap_or_default();
    let streak = q.user.streak;
    let later = |title: &'static str, blurb: &'static str| {
        card(c)
            .flex_1()
            .min_w(px(220.0))
            .gap(px(8.0))
            .child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(title))
            .child(div().text_size(px(13.0)).text_color(c.text_secondary).child(blurb))
            .child(
                div().flex().child(
                    div()
                        .px(px(10.0))
                        .py(px(3.0))
                        .rounded(px(10.0))
                        .bg(c.bg_elevated)
                        .text_size(px(12.0))
                        .text_color(c.text_muted)
                        .child("Coming later"),
                ),
            )
    };
    div()
        .flex()
        .flex_col()
        .gap(px(20.0))
        .max_w(px(900.0))
        .child(
            div()
                .text_size(px(28.0))
                .font_weight(FontWeight::BOLD)
                .text_color(c.text_primary)
                .child("Neuro & Evil Karaoke Song Quiz"),
        )
        .child(
            card(c)
                .p(px(24.0))
                .child(div().text_size(px(22.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Daily Bandle Challenge"))
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(c.text_secondary)
                        .child("Guess today's song in 6 tries with progressively longer clips"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().text_size(px(13.0)).text_color(c.text_muted).child("Time remaining:"))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c.primary)
                                .child(countdown(secs_to_next_utc_day(now()))),
                        ),
                )
                .child(if invalid.is_empty() {
                    div()
                        .flex()
                        .gap(px(10.0))
                        .child(primary_button("qz-play", play_label(q), true, c).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.quiz_play();
                                cx.notify();
                            }),
                        ))
                        .child(outline_button("qz-board", "Leaderboard", true, c).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.quiz_show_board();
                                cx.notify();
                            }),
                        ))
                        .into_any_element()
                } else {
                    div().text_size(px(14.0)).text_color(c.text_secondary).child(invalid).into_any_element()
                })
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(c.text_secondary)
                        .child(format!("Current Streak: {streak}{}", if streak == 1 { " day" } else { " days" })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(14.0))
                .child(later("Practice Mode", "Play solo"))
                .child(later("Multiplayer Mode", "Play with other people in real time"))
                .child(later("Battle Royale", "Last one standing wins! One wrong answer and you're eliminated.")),
        )
}

fn render_game(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let q = &app.p2.quiz;
    let g = &q.game;
    let u = &q.user;
    let current = q.clip.as_ref().map(|cl| (cl.attempt, cl.clip_secs));
    let lens = clip_lengths(g.attempts(), current);
    let next = g.next_attempt();
    let attempt = next.unwrap_or(MAX_ATTEMPTS);
    let focused = app.p2.active_input == ActiveInput::QuizGuess;
    let can_guess = q.pick.is_some() && !q.busy;
    let shown: Vec<(usize, String)> = q.shown.iter().enumerate().map(|(row, &i)| (row, q.songs[i].label.clone())).collect();
    let clip_ready = q.clip.is_some();
    let progress = if q.clip_total_ms > 0 { (q.clip_ms as f32 / q.clip_total_ms as f32).clamp(0.0, 1.0) } else { 0.0 };
    let (clip_label, clip_time_text, effect) = match &q.clip {
        Some(cl) => (
            format!("{} second clip", cl.clip_secs),
            clip_time(q.clip_ms, q.clip_total_ms.max(1)),
            bandle::effect_label(cl.effect).to_owned(),
        ),
        None => ("Loading the clip…".to_owned(), String::new(), String::new()),
    };

    let tiles = (1..=MAX_ATTEMPTS).map(|n| {
        let done = g.attempts().iter().find(|a| a.number == n);
        let (bg, border, fg): (Hsla, Hsla, Hsla) = match done {
            Some(a) if a.status == Status::Correct => (rgb(CORRECT).into(), rgb(CORRECT).into(), rgb(0xFFFFFF).into()),
            Some(a) if a.status == Status::Incorrect => (rgb(WRONG).into(), rgb(WRONG).into(), rgb(0xFFFFFF).into()),
            Some(_) => (c.bg_hover, c.text_muted, c.text_secondary),
            None if next == Some(n) => (c.primary_soft, c.primary, c.text_primary),
            None => (with_alpha(c.bg_secondary, 0.5), with_alpha(c.primary, 0.35), c.text_muted),
        };
        div()
            .flex_1()
            .h(px(40.0))
            .rounded(px(10.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .when(next == Some(n), |el| el.border_2())
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(14.0))
            .font_weight(FontWeight::BOLD)
            .text_color(fg)
            .child(format!("{}s", lens[n as usize - 1]))
    });

    let history = g.attempts().iter().map(|a| {
        let (name, color): (&str, Hsla) = match a.status {
            Status::Correct => ("check", rgb(CORRECT).into()),
            Status::Incorrect => ("close", rgb(WRONG).into()),
            Status::Skipped => ("next", c.text_muted),
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(div().w(px(18.0)).flex().justify_end().text_size(px(13.0)).text_color(c.text_muted).child(a.number.to_string()))
            .child(icon(name, 18.0, color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(13.0))
                    .text_color(c.text_secondary)
                    .child(attempt_text(a)),
            )
    });

    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .max_w(px(760.0))
        .child(sub_header("Daily Bandle Challenge", Some(format!("Attempt {attempt} of 6")), c, cx))
        .child(
            card(c)
                .gap(px(18.0))
                .child(
                    div()
                        .flex()
                        .gap(px(32.0))
                        .child(stat_figure("Streak", u.streak.to_string(), c))
                        .child(stat_figure("Played", u.played.to_string(), c))
                        .child(stat_figure("Win %", format!("{}%", win_percent(u.played, u.won)), c)),
                )
                .child(div().flex().gap(px(8.0)).children(tiles))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(14.0))
                        .child(
                            div()
                                .id("qz-clip")
                                .size(px(48.0))
                                .rounded(px(24.0))
                                .when(clip_ready, |el| el.bg(c.play_btn_bg()))
                                .when(!clip_ready, |el| el.bg(with_alpha(c.primary, 0.4)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(clip_ready, |el| el.cursor_pointer())
                                .child(icon(if q.clip_playing { "pause" } else { "play" }, 22.0, c.bg_primary))
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    this.quiz_clip_toggle();
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .h(px(6.0))
                                        .rounded(px(3.0))
                                        .bg(c.bg_elevated)
                                        .overflow_hidden()
                                        .child(div().h_full().w(relative(progress)).bg(c.bar_fill())),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .text_size(px(13.0))
                                        .text_color(c.text_secondary)
                                        .child(clip_label)
                                        .child(div().text_size(px(12.0)).child(clip_time_text)),
                                )
                                .when(!effect.is_empty(), |el| {
                                    el.child(div().text_size(px(13.0)).text_color(c.accent).child(format!("Effect: {effect}")))
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("qz-guess-in")
                                .flex_1()
                                .min_w_0()
                                .h(px(42.0))
                                .px(px(14.0))
                                .rounded(px(10.0))
                                .bg(c.bg_elevated)
                                .border_1()
                                .border_color(if focused { c.primary } else { c.border_subtle })
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_size(px(14.0))
                                .text_color(if q.guess.is_empty() { c.text_muted } else { c.text_primary })
                                .cursor_text()
                                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.p2.active_input = ActiveInput::QuizGuess;
                                    cx.notify();
                                }))
                                .child(if q.guess.is_empty() {
                                    if focused { "|".to_owned() } else { "Search for a song and pick it from the list…".to_owned() }
                                } else if focused {
                                    format!("{}|", q.guess)
                                } else {
                                    q.guess.clone()
                                }),
                        )
                        .child(primary_button("qz-guess", "Guess", can_guess, c).h(px(42.0)).rounded(px(10.0)).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.quiz_guess();
                                cx.notify();
                            }),
                        )),
                )
                .when(!shown.is_empty(), |el| {
                    el.child(
                        div()
                            .rounded(px(10.0))
                            .bg(c.bg_elevated)
                            .border_1()
                            .border_color(c.border_default)
                            .p(px(4.0))
                            .flex()
                            .flex_col()
                            .children(shown.into_iter().map(|(row, label)| {
                                div()
                                    .id(("qz-sug", row))
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(7.0))
                                    .text_size(px(13.0))
                                    .text_color(c.text_primary)
                                    .cursor_pointer()
                                    .hover(move |st| st.bg(c.bg_hover))
                                    .child(label)
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.quiz_pick(row);
                                        cx.notify();
                                    }))
                            })),
                    )
                })
                .child(
                    div().flex().child(
                        outline_button("qz-skip", skip_label(&lens, next), !q.busy && q.started, c).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.quiz_skip();
                                cx.notify();
                            }),
                        ),
                    ),
                )
                .when_some(q.error.clone(), |el, e| el.child(div().text_size(px(13.0)).text_color(c.accent).child(e)))
                .child(div().flex().flex_col().gap(px(6.0)).children(history)),
        )
}

fn render_results(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let q = &app.p2.quiz;
    let f = q.finished.as_ref();
    let won = f.is_some_and(|f| f.won);
    let tries = f.map_or(0, |f| f.attempts.len());
    let answer = f.filter(|f| !f.song_title.is_empty()).map_or_else(|| "Today's song".to_owned(), |f| f.song_title.clone());
    let artist = f.map(|f| f.artist.clone()).unwrap_or_default();
    let u = &q.user;
    let my_stats = format!(
        "Played {} · Won {}% · Current streak {} · Best streak {}",
        u.played,
        win_percent(u.played, u.won),
        u.streak,
        u.longest_streak
    );
    let most = u.distribution.iter().copied().max().unwrap_or(0).max(1);
    let everyone = q.everyone.as_ref().map(|g| {
        format!("{} players · {}% got it · {:.1} tries on average", g.players, g.win_rate.round(), g.average_attempt)
    });
    let playable = app.quiz_answer_song().is_some();
    let bars = u.distribution.iter().enumerate().map(|(i, &n)| {
        // Highlights today's winning attempt.
        let today = won && i + 1 == tries;
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(div().w(px(18.0)).text_size(px(13.0)).text_color(c.text_secondary).child((i + 1).to_string()))
            .child(
                div().flex_1().h(px(20.0)).rounded(px(6.0)).bg(c.bg_elevated).overflow_hidden().child(
                    div()
                        .h_full()
                        .w(relative((n as f32 / most as f32).max(0.02)))
                        .bg(if today { rgb(CORRECT).into() } else { c.bar_fill() }),
                ),
            )
            .child(div().w(px(32.0)).flex().justify_end().text_size(px(13.0)).text_color(c.text_muted).child(n.to_string()))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(16.0))
        .max_w(px(760.0))
        .child(sub_header(
            "Daily Bandle Challenge",
            Some(format!("Next song in {}", countdown(secs_to_next_utc_day(now())))),
            c,
            cx,
        ))
        .child(
            card(c)
                .p(px(24.0))
                .gap(px(8.0))
                .border_1()
                .border_color(if f.is_none() { transparent() } else if won { rgb(CORRECT).into() } else { rgb(WRONG).into() })
                .child(
                    div()
                        .text_size(px(22.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if won { rgb(CORRECT).into() } else { c.text_primary })
                        .child(result_title(f)),
                )
                .child(div().text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD).text_color(c.text_primary).child(answer))
                .when(!artist.is_empty(), |el| el.child(div().text_size(px(14.0)).text_color(c.text_secondary).child(artist)))
                .when(playable, |el| {
                    el.child(div().pt(px(6.0)).flex().child(primary_button("qz-answer", "Play this song", true, c).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.quiz_play_answer();
                            cx.notify();
                        }),
                    )))
                }),
        )
        .child(
            card(c)
                .gap(px(10.0))
                .child(div().text_size(px(15.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Your stats"))
                .child(div().text_size(px(13.0)).text_color(c.text_secondary).child(my_stats))
                .children(bars),
        )
        .when_some(everyone, |el, e| {
            el.child(
                card(c)
                    .gap(px(6.0))
                    .child(div().text_size(px(15.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child("Today, everyone"))
                    .child(div().text_size(px(13.0)).text_color(c.text_secondary).child(e)),
            )
        })
        .child(div().flex().child(outline_button("qz-res-board", "Leaderboard", true, c).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.quiz_show_board();
                cx.notify();
            }),
        )))
}

fn render_board(app: &NeuroApp, c: Colors, cx: &mut Context<NeuroApp>) -> impl IntoElement {
    let q = &app.p2.quiz;
    let tab = q.board_tab;
    let cols = Board::from_index(tab).columns();
    let tabs = ["Daily", "Weekly", "Monthly", "All Time"].into_iter().enumerate().map(|(i, label)| {
        let active = tab == i as i32;
        div()
            .id(("qz-btab", i))
            .px(px(18.0))
            .h(px(40.0))
            .flex()
            .flex_col()
            .justify_center()
            .cursor_pointer()
            .text_size(px(14.0))
            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .text_color(if active { c.text_primary } else { c.text_secondary })
            .border_b_2()
            .border_color(if active { c.primary } else { transparent() })
            .child(label)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.quiz_board_tab(i as i32);
                cx.notify();
            }))
    }).collect::<Vec<_>>();
    let body = match (&q.board_load, &q.board) {
        (Load::Loading, _) => status_message("qz-b-loading", "Loading the leaderboard…", c, None),
        (Load::Failed(_), _) | (Load::Ready, None) => {
            let entity = cx.entity();
            status_message(
                "qz-b-failed",
                "Couldn't load the leaderboard.",
                c,
                Some(Box::new(move |_, _, cx: &mut App| {
                    entity.update(cx, |this, cx| {
                        let t = this.p2.quiz.board_tab;
                        this.quiz_board_tab(t);
                        cx.notify();
                    });
                })),
            )
        }
        (Load::Ready, Some(page)) => div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .when(!page.title.is_empty(), |el| {
                el.child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(page.title.clone()))
            })
            .child(div().flex().flex_wrap().gap(px(12.0)).children(page.stats.iter().map(|st| {
                div()
                    .flex_1()
                    .min_w(px(140.0))
                    .rounded(px(12.0))
                    .bg(with_alpha(c.bg_secondary, 0.7))
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().text_size(px(11.0)).text_color(c.text_muted).child(st.label.clone()))
                    .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).text_color(c.text_primary).child(st.value.clone()))
                    .when(!st.rate.is_empty(), |el| {
                        el.child(div().text_size(px(12.0)).text_color(match st.good {
                            Some(true) => rgb(CORRECT).into(),
                            Some(false) => rgb(WRONG).into(),
                            None => c.text_secondary,
                        }).child(st.rate.clone()))
                    })
            })))
            .when(!q.my_ranks.is_empty(), |el| {
                el.child(div().text_size(px(13.0)).text_color(c.text_secondary).child(q.my_ranks.clone()))
            })
            .child(if page.rows.is_empty() {
                div().text_size(px(14.0)).text_color(c.text_muted).child("Nobody has played yet.").into_any_element()
            } else {
                card(c)
                    .p(px(12.0))
                    .gap(px(4.0))
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(6.0))
                            .flex()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c.text_muted)
                            .child(div().w(px(44.0)).child("#"))
                            .child(div().flex_1().child("Player"))
                            .child(div().w(px(90.0)).child(cols[0]))
                            .child(div().w(px(80.0)).child(cols[1]))
                            .child(div().w(px(70.0)).child(cols[2])),
                    )
                    .children(page.rows.iter().map(|r| {
                        div()
                            .px(px(10.0))
                            .py(px(7.0))
                            .rounded(px(8.0))
                            .bg(if r.rank <= 3 { c.primary_softer } else { transparent() })
                            .flex()
                            .items_center()
                            .text_size(px(13.0))
                            .child(div().w(px(44.0)).font_weight(FontWeight::BOLD).text_color(c.primary).child(format!("#{}", r.rank)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .text_color(c.text_primary)
                                    .child(r.name.clone())
                                    .when(r.perfect, |el| el.child(icon("star", 14.0, c.primary))),
                            )
                            .child(div().w(px(90.0)).font_weight(FontWeight::SEMIBOLD).text_color(c.text_primary).child(r.score.clone()))
                            .child(div().w(px(80.0)).text_color(c.text_secondary).child(r.middle.clone()))
                            .child(div().w(px(70.0)).text_color(c.text_muted).child(r.last.clone()))
                    }))
                    .into_any_element()
            })
            .into_any_element(),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .max_w(px(900.0))
        .child(sub_header("Bandle Challenge Leaderboard", None, c, cx))
        .child(div().flex().gap(px(4.0)).children(tabs))
        .child(body)
}
