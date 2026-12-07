//! UI-free app logic shared by the desktop front ends (no UI toolkit types): state, queue,
//! Listen Along, chat, installer, self-update and OS integration.
pub mod bandle_state;
pub mod chat_state;
pub mod covers;
pub mod image_queue;
pub mod install;
pub mod install_flow;
pub mod listen_host;
pub mod listen_state;
pub mod media;
pub mod platform;
pub mod playlist_view;
pub mod profile_state;
pub mod shortcuts;
pub mod sleep_timer;
pub mod song_menu;
pub mod state;
pub mod update;
pub mod update_flow;
pub mod viz_gate;
