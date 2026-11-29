//! Screen routing. Leaving a screen detaches its list models and drops their decoded covers;
//! entering re-attaches them (visible rows re-request covers, usually ImageCache hits) and runs
//! the screen's lazy first load.
pub mod artists;
pub mod chat;
pub mod explore;
pub mod home;
pub mod install;
pub mod library;
pub mod listen;
pub mod listen_host;
pub mod now_playing;
pub mod queue;
pub mod quiz;
pub mod quotes;
pub mod radio;
pub mod search;
pub mod setlists;
pub mod playlist_tools;
pub mod profile;
pub mod settings;
pub mod song_info;
pub mod song_menu;
pub mod soundbites;
pub mod stats;
pub mod update;
pub mod videos;

use crate::app::App;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    // Sidebar positions equal screen numbers.
    Home = 0,
    Setlists = 1,
    Search = 2,
    Artists = 3,
    Explore = 4,
    Library = 5,
    Radio = 6,
    Soundbites = 7,
    Quotes = 8,
    Videos = 9,
    Stats = 10,
    NowPlaying = 11,
    Settings = 12,
    SongInfo = 13,
    Quiz = 14,
    Listen = 15,
    Profile = 16,
}

impl Screen {
    pub fn from_index(i: i32) -> Option<Self> {
        Some(match i {
            0 => Self::Home,
            1 => Self::Setlists,
            2 => Self::Search,
            3 => Self::Artists,
            4 => Self::Explore,
            5 => Self::Library,
            6 => Self::Radio,
            7 => Self::Soundbites,
            8 => Self::Quotes,
            9 => Self::Videos,
            10 => Self::Stats,
            11 => Self::NowPlaying,
            12 => Self::Settings,
            13 => Self::SongInfo,
            14 => Self::Quiz,
            15 => Self::Listen,
            16 => Self::Profile,
            _ => return None,
        })
    }
}

impl App {
    pub fn navigate(&mut self, to: Screen) {
        if to == self.screen {
            return;
        }
        match self.screen {
            Screen::Home => self.home_leave(),
            Screen::Setlists => self.setlists_leave(),
            Screen::Search => self.search_leave(),
            Screen::Artists => self.artists_leave(),
            Screen::Explore => self.explore_leave(),
            Screen::Library => self.library_leave(),
            Screen::Radio => self.radio_leave(),
            Screen::Soundbites => self.soundbites_leave(),
            Screen::Quotes => self.quotes_leave(),
            Screen::Videos => self.videos_leave(),
            Screen::Stats => self.stats_leave(),
            Screen::Settings => self.settings_leave(),
            Screen::NowPlaying => self.now_playing_leave(),
            Screen::SongInfo => self.song_info_leave(),
            Screen::Quiz => self.quiz_leave(),
            Screen::Listen => self.listen_leave_screen(),
            Screen::Profile => self.profile_leave(),
        }
        self.screen = to;
        self.bump_images();
        if let Some(w) = self.ui() {
            w.set_current_screen(to as i32);
        }
        match to {
            Screen::Home => self.home_enter(),
            Screen::Setlists => self.setlists_enter(),
            Screen::Search => self.search_enter(),
            Screen::Artists => self.artists_enter(),
            Screen::Explore => self.explore_enter(),
            Screen::Library => self.library_enter(),
            Screen::Radio => self.radio_enter(),
            Screen::Soundbites => self.soundbites_enter(),
            Screen::Quotes => self.quotes_enter(),
            Screen::Videos => self.videos_enter(),
            Screen::Stats => self.stats_enter(),
            Screen::Settings => self.settings_enter(),
            Screen::NowPlaying => self.now_playing_enter(),
            Screen::SongInfo => {}
            Screen::Quiz => self.quiz_enter(),
            Screen::Listen => self.listen_enter(),
            Screen::Profile => self.profile_enter(),
        }
        // After the switch, so the destination decides whether the radio poll keeps running.
        self.radio_update_polling();
        self.focus_keys();
    }
}
