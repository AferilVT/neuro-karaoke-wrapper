// No console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Fonts: Roboto (variable) is bundled. CJK falls back to OS fonts through fontique/DirectWrite —
// verified for Japanese (Task 7). Simplified-Chinese-only glyphs can render as boxes; bundling or
// force-loading a CJK font (msyh.ttc is ~20 MB read into RAM) was rejected for memory. The current
// catalog has no CJK text at all; revisit when user-generated content (Explore/Search) lands.

mod app;
mod frame;
mod images;
mod extras;
mod keys;
mod models;
mod os_media;
mod screens;
#[cfg(feature = "shots")]
mod shot;
mod sound;
mod tray;
mod visualizer;

/// `NK_PERF=1` prints startup milestones (ms since `main`) to stderr.
pub mod perf {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    pub fn start() {
        START.get_or_init(Instant::now);
    }
    pub fn mark(what: &str) {
        if std::env::var_os("NK_PERF").is_some() {
            if let Some(t) = START.get() {
                eprintln!("perf {what} {} ms", t.elapsed().as_millis());
            }
        }
    }
}

slint::include_modules!();

use app::{post, with_app, App};
use nk_audio::engine::Engine;
use nk_audio::sink::{AudioSink, CpalSink};
use nk_core::api::http::Client;
use nk_core::instance;
use nk_core::images::ImageCache;
use std::sync::Arc;

const IMAGE_CACHE_BYTES: usize = 16 * 1024 * 1024;
const IMAGE_WORKERS: usize = 4;

fn main() -> Result<(), slint::PlatformError> {
    nk_app::platform::tune_allocator();
    perf::start();
    // Single instance: hand this launch (a plain start, or a `neurokaraoke://` link from the
    // browser) to an app that is already running, and stop here.
    let args: Vec<String> = std::env::args().collect();
    // Apps & features: remove the installed copy, no window.
    if nk_app::install::wants_uninstall(&args) {
        screens::install::run_uninstall();
        return Ok(());
    }
    let message = instance::message_for_args(&args);
    let instance_file = nk_core::paths::instance_file();
    if instance_file.as_deref().is_some_and(|p| screens::install::hand_over(p, &message)) {
        return Ok(());
    }
    perf::mark("instance_checked");

    slint::BackendSelector::new()
        .with_winit_window_attributes_hook(|#[allow(unused_mut)] mut attrs| {
            // macOS keeps its window frame (rounded corners, shadow, traffic lights) with the title bar
            // made see-through, so the app's own bar shows under it (app.slint sets no-frame elsewhere).
            #[cfg(target_os = "macos")] {
                use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;
                attrs = attrs.with_titlebar_transparent(true).with_title_hidden(true).with_fullsize_content_view(true);
            }

            attrs.with_transparent(true)
        })
        .select()?;
    #[cfg(feature = "shots")]
    shot::install();

    let window = AppWindow::new()?;
    perf::mark("window_created");

    let client = Client::new();
    let loader = images::ImageLoader::new(client.clone(), Arc::new(ImageCache::new(IMAGE_CACHE_BYTES)), IMAGE_WORKERS);
    let tap = nk_audio::tap::Tap::default();
    let sink_tap = tap.clone();
    let (engine, events) = Engine::start(Box::new(move || {
        CpalSink::open_with_tap(Some(sink_tap)).map(|s| Box::new(s) as Box<dyn AudioSink>)
    }));
    let settings = nk_core::paths::settings_file().map(|p| nk_core::settings::load(&p)).unwrap_or_default();
    engine.set_volume_nonlinear(settings.volume);
    tap.set_volume(settings.volume);
    window.set_volume(settings.volume);

    // Engine events -> UI thread.
    std::thread::Builder::new()
        .name("nk-events".into())
        .spawn(move || {
            for event in events {
                post(move |app| app.on_player_event(event));
            }
        })
        .expect("spawn event thread");

    app::install(App::new(&window, engine, client, loader, settings));
    app::with_app(|a| a.viz.tap = tap);

    window.on_grid_columns_changed(|c| with_app(|a| a.set_columns(c)));
    window.on_open_setlist(|i| with_app(|a| a.open(i.max(0) as usize)));
    window.on_close_setlist(|| with_app(|a| a.close()));
    window.on_play_song(|i| with_app(|a| a.play_song(i.max(0) as usize)));
    window.on_retry_setlists(|| with_app(|a| a.load_catalog()));
    window.on_play_pause(|| with_app(|a| a.play_pause()));
    window.on_next(|| with_app(|a| a.next()));
    window.on_previous(|| with_app(|a| a.previous()));
    window.on_seek(|ms| with_app(|a| a.seek(ms)));
    window.on_set_volume(|v| with_app(|a| a.set_volume(v)));
    window.on_toggle_shuffle(|| with_app(|a| a.toggle_shuffle()));
    window.on_home_open_recent(|| with_app(|a| a.home_open_recent()));
    window.on_home_play_recent(|i| with_app(|a| a.home_play_recent(i.max(0) as usize)));
    window.on_home_play_trending(|i| with_app(|a| a.home_play_trending(i.max(0) as usize)));
    window.on_home_retry(|| with_app(|a| a.home_retry()));
    window.on_queue_toggle(|| with_app(|a| a.queue_toggle()));
    window.on_queue_play(|i| with_app(|a| a.queue_play(i.max(0) as usize)));
    window.on_queue_move(|from, to| with_app(|a| a.queue_move(from.max(0) as usize, to.max(0) as usize)));
    window.on_queue_remove(|i| with_app(|a| a.queue_remove(i.max(0) as usize)));
    window.on_queue_clear(|| with_app(|a| a.queue_clear()));
    window.on_chat_toggle(|| with_app(|a| a.chat_toggle()));
    window.on_chat_pick_lang(|i| with_app(|a| a.chat_pick_lang(i)));
    window.on_chat_reply(|id| with_app(|a| a.chat_reply(&id)));
    window.on_chat_cancel_reply(|| with_app(|a| a.chat_cancel_reply()));
    window.on_chat_send(|| with_app(|a| a.chat_send()));
    window.on_chat_backspace_emote(|| with_app(|a| a.chat_backspace_emote()));
    window.on_chat_toggle_picker(|| with_app(|a| a.chat_toggle_picker()));
    window.on_chat_picker_search(|q| with_app(|a| a.chat_picker_search(&q)));
    window.on_chat_pick_emote(|n| with_app(|a| a.chat_pick_emote(&n)));
    window.on_chat_jump_bottom(|| with_app(|a| a.chat_jump_bottom()));
    window.on_chat_scrolled(|b| with_app(|a| a.chat_scrolled(b)));
    window.global::<QueueActions>().on_enqueue(|list, row, next| with_app(|a| a.list_enqueue(list, row.max(0) as usize, next)));
    window
        .global::<QueueActions>()
        .on_menu(|list, row, x, y| with_app(|a| a.song_menu_open(list, row.max(0) as usize, x, y)));
    window.on_menu_action(|i| with_app(|a| a.song_menu_action(i)));
    window.on_menu_add_to(|i| with_app(|a| a.song_menu_add_to(i.max(0) as usize)));
    window.on_menu_new_playlist(|| with_app(|a| a.song_menu_new_playlist()));
    window.on_menu_close(|| with_app(|a| {
        a.song_menu_close();
    }));
    window.on_si_back(|| with_app(|a| a.song_info_back()));
    window.on_si_play(|| with_app(|a| a.song_info_play()));
    window.on_si_play_similar(|i| with_app(|a| a.song_info_play_similar(i.max(0) as usize)));
    window.on_open_profile(|| with_app(|a| a.open_profile()));
    window.on_pf_open_sign_in(|| with_app(|a| a.profile_open_sign_in()));
    window.on_pf_retry(|| with_app(|a| a.profile_retry()));
    window.on_pf_set_rarity_filter(|f| with_app(|a| a.profile_set_rarity_filter(f)));
    window.on_pf_select_badge(|i| with_app(|a| a.profile_select_badge(i.max(0) as usize)));
    window.on_pl_save(|n, d, p| with_app(|a| a.playlist_dialog_save(&n, &d, p)));
    window.on_pl_cancel(|| with_app(|a| {
        a.playlist_dialog_close();
    }));
    window.on_confirm_yes(|| with_app(|a| a.confirm_yes()));
    window.on_confirm_no(|| with_app(|a| {
        a.confirm_close();
    }));
    window.on_lib_new_playlist(|| with_app(|a| a.library_new_playlist()));
    window.on_lib_edit_playlist(|| with_app(|a| a.library_edit_playlist()));
    window.on_lib_delete_playlist(|| with_app(|a| a.library_delete_playlist()));
    window.on_cycle_repeat(|| with_app(|a| a.cycle_repeat()));

    window.on_navigate(|i| {
        if let Some(s) = screens::Screen::from_index(i) {
            with_app(|a| a.navigate(s));
        }
    });
    window.on_search_edited(|q| with_app(|a| a.search_edited(&q)));
    window.on_play_search(|i| with_app(|a| a.play_search(i.max(0) as usize)));
    window.on_select_artist(|i| with_app(|a| a.select_artist(i.max(0) as usize)));
    window.on_play_artist(|i| with_app(|a| a.play_artist(i.max(0) as usize)));
    window.on_explore_search(|q| with_app(|a| a.explore_search(&q)));
    window.on_explore_set_sort(|i| with_app(|a| a.explore_set_sort(i)));
    window.on_explore_load_more(|| with_app(|a| a.explore_load_more()));
    window.on_explore_open(|i| with_app(|a| a.explore_open(i.max(0) as usize)));
    window.on_explore_back(|| with_app(|a| a.explore_close()));
    window.on_explore_play(|i| with_app(|a| a.explore_play(i.max(0) as usize)));
    window.on_explore_play_order(|last| with_app(|a| a.explore_play_order(last)));
    window.on_explore_shuffle_play(|| with_app(|a| a.explore_shuffle_play()));
    window.on_explore_pl_search(|q| with_app(|a| a.explore_search_playlist(&q)));
    window.on_open_now_playing(|| with_app(|a| a.open_now_playing()));
    window.on_open_song_info(|| with_app(|a| a.open_current_song_info()));
    window.on_np_seek_line(|i| with_app(|a| a.now_playing_seek_line(i)));
    window.on_np_toggle_fullscreen(|| with_app(|a| a.now_playing_toggle_fullscreen()));
    window.on_toggle_favorite(|| with_app(|a| a.toggle_favorite()));
    window.on_lib_sign_in(|c| with_app(|a| a.library_sign_in(&c)));
    window.on_lib_sign_out(|| with_app(|a| a.library_sign_out()));
    window.on_lib_password_sign_in(|u, p| with_app(|a| a.library_password_sign_in(&u, &p)));
    window.on_lib_discord_sign_in(|| with_app(|a| a.library_discord_sign_in()));
    window.on_lib_discord_again(|| with_app(|a| a.library_discord_again()));
    window.on_lib_discord_cancel(|| with_app(|a| a.library_discord_cancel()));
    window.on_lib_open_site(|| with_app(|a| a.library_open_site()));
    window.on_lib_play_favorite(|i| with_app(|a| a.library_play_favorite(i.max(0) as usize)));
    window.on_lib_play_all(|| with_app(|a| a.library_play_favorite(0)));
    window.on_lib_open(|i| with_app(|a| a.library_open(i.max(0) as usize)));
    window.on_lib_back(|| with_app(|a| a.library_back()));
    window.on_lib_play(|i| with_app(|a| a.library_play(i.max(0) as usize)));
    window.on_lib_play_order(|last| with_app(|a| a.library_play_order(last)));
    window.on_lib_shuffle_play(|| with_app(|a| a.library_shuffle_play()));
    window.on_lib_pl_search(|q| with_app(|a| a.library_search(&q)));
    window.on_set_crossfade(|v| with_app(|a| a.set_crossfade(v)));
    window.on_crossfade_released(|| with_app(|a| a.sound_save()));
    window.on_set_eq_enabled(|v| with_app(|a| a.set_eq_enabled(v)));
    window.on_set_eq_gain(|i, v| with_app(|a| a.set_eq_gain(i, v)));
    window.on_eq_gain_released(|| with_app(|a| a.sound_save()));
    window.on_set_fx(|i, v| with_app(|a| a.set_fx(i, v)));
    window.on_fx_released(|| with_app(|a| a.sound_save()));
    window.on_reset_fx(|| with_app(|a| a.reset_fx()));
    window.on_np_toggle_viz(|| with_app(|a| a.toggle_visualizer()));
    window.on_open_sleep(|x, y| with_app(|a| a.sleep_menu_open(x, y)));
    window.on_close_sleep(|| with_app(|a| {
        a.sleep_menu_close();
    }));
    window.on_sleep_custom_start(|t| with_app(|a| a.sleep_custom(&t)));
    window.on_apply_preset(|i| with_app(|a| a.apply_preset(i)));
    window.on_reset_eq(|| with_app(|a| a.reset_eq()));
    window.on_radio_listen(|| with_app(|a| a.radio_listen()));
    window.on_radio_stop(|| with_app(|a| a.radio_stop()));
    window.on_radio_retry(|| with_app(|a| a.radio_poll()));
    window.on_la_join(|id| with_app(|a| a.listen_join_by_id(&id)));
    window.on_la_join_code(|code| with_app(|a| a.listen_join_by_code(&code)));
    window.on_la_code_edited(|code| with_app(|a| a.listen_code_edited(&code)));
    window.on_la_create_room(|| with_app(|a| a.listen_create_open()));
    window.on_la_sign_in_to_host(|| with_app(|a| a.profile_open_sign_in()));
    window.on_la_create_name_edited(|t| with_app(|a| a.listen_create_name_edited(&t)));
    window.on_la_create_submit(|| with_app(|a| a.listen_create_submit()));
    window.on_la_create_cancel(|| with_app(|a| a.listen_create_cancel()));
    window.on_la_pick_toggle(|id, p| with_app(|a| a.listen_pick_toggle(&id, p)));
    window.on_la_pick_search(|q| with_app(|a| a.listen_pick_search(&q)));
    window.on_la_q_play_now(|i| with_app(|a| a.listen_q_play_now(i.max(0) as usize)));
    window.on_la_q_play_next(|i| with_app(|a| a.listen_q_play_next(i.max(0) as usize)));
    window.on_la_q_remove(|i| with_app(|a| a.listen_q_remove(i.max(0) as usize)));
    window.on_la_q_up(|i| with_app(|a| a.listen_q_move(i.max(0) as usize, true)));
    window.on_la_q_down(|i| with_app(|a| a.listen_q_move(i.max(0) as usize, false)));
    window.on_la_add_song_open(|| with_app(|a| a.listen_add_song_open()));
    window.on_la_add_search(|q| with_app(|a| a.listen_add_search(&q)));
    window.on_la_add_pick(|i| with_app(|a| a.listen_add_pick(i.max(0) as usize)));
    window.on_la_add_close(|| with_app(|a| {
        a.listen_add_close();
    }));
    window.on_la_add_playlist_open(|| with_app(|a| a.listen_add_playlist_open()));
    window.on_la_addpl_submit(|| with_app(|a| a.listen_create_submit()));
    window.on_la_kick(|id, name| with_app(|a| a.listen_kick(&id, &name)));
    window.on_la_cohost(|id, on| with_app(|a| a.listen_cohost(&id, on)));
    window.on_la_copy_invite(|| with_app(|a| a.listen_copy_invite()));
    window.on_la_settings_open_dialog(|| with_app(|a| a.listen_settings_open()));
    window.on_la_settings_save(|| with_app(|a| a.listen_settings_save()));
    window.on_la_settings_cancel(|| with_app(|a| {
        a.listen_settings_close();
    }));
    window.on_la_close_room(|| with_app(|a| a.listen_close_room()));
    window.on_la_leave(|| with_app(|a| a.listen_leave_ask()));
    window.on_la_refresh(|| with_app(|a| a.listen_refresh_rooms()));
    window.on_la_show_room(|| with_app(|a| a.listen_show_room()));
    window.on_la_back_to_list(|| with_app(|a| a.listen_back_to_list()));
    window.on_la_chat_reply(|id| with_app(|a| a.listen_chat_reply(&id)));
    window.on_la_chat_cancel_reply(|| with_app(|a| a.listen_chat_cancel_reply()));
    window.on_la_chat_send(|| with_app(|a| a.listen_chat_send()));
    window.on_la_chat_backspace_emote(|| with_app(|a| a.listen_chat_backspace_emote()));
    window.on_la_chat_toggle_picker(|| with_app(|a| a.listen_chat_toggle_picker()));
    window.on_la_chat_picker_search(|q| with_app(|a| a.listen_chat_picker_search(&q)));
    window.on_la_chat_pick_emote(|n| with_app(|a| a.listen_chat_pick_emote(&n)));
    window.on_la_chat_jump_bottom(|| with_app(|a| a.listen_chat_jump_bottom()));
    window.on_la_chat_scrolled(|b| with_app(|a| a.listen_chat_scrolled(b)));
    window.on_sb_search(|q| with_app(|a| a.soundbites_search(&q)));
    window.on_sb_set_tag(|i| with_app(|a| a.soundbites_set_tag(i)));
    window.on_sb_load_more(|| with_app(|a| a.soundbites_load_more()));
    window.on_sb_play(|i| with_app(|a| a.soundbites_play(i.max(0) as usize)));
    window.on_sb_retry(|| with_app(|a| a.soundbites_reset()));
    window.on_q_search(|q| with_app(|a| a.quotes_search(&q)));
    window.on_q_set_character(|i| with_app(|a| a.quotes_set_character(i)));
    window.on_q_load_more(|| with_app(|a| a.quotes_load_more()));
    window.on_q_open_clip(|i| with_app(|a| a.quotes_open(i.max(0) as usize, true)));
    window.on_q_open_source(|i| with_app(|a| a.quotes_open(i.max(0) as usize, false)));
    window.on_q_retry(|| with_app(|a| a.quotes_reset()));
    window.on_v_search(|q| with_app(|a| a.videos_search(&q)));
    window.on_v_load_more(|| with_app(|a| a.videos_load_more()));
    window.on_v_open(|i| with_app(|a| a.videos_open(i.max(0) as usize)));
    window.on_v_retry(|| with_app(|a| a.videos_reset()));
    window.on_st_set_range(|i| with_app(|a| a.stats_set_range(i)));
    window.on_st_play_top(|i| with_app(|a| a.stats_play_top(i.max(0) as usize)));
    window.on_st_retry(|| with_app(|a| a.stats_retry()));
    window.on_qz_play(|| with_app(|a| a.quiz_play()));
    window.on_qz_back(|| with_app(|a| a.quiz_back()));
    window.on_qz_show_board(|| with_app(|a| a.quiz_show_board()));
    window.on_qz_board_tab_clicked(|i| with_app(|a| a.quiz_board_tab(i)));
    window.on_qz_clip_toggle(|| with_app(|a| a.quiz_clip_toggle()));
    window.on_qz_guess_edited(|t| with_app(|a| a.quiz_guess_edited(&t)));
    window.on_qz_pick(|i| with_app(|a| a.quiz_pick(i.max(0) as usize)));
    window.on_qz_guess(|| with_app(|a| a.quiz_guess()));
    window.on_qz_skip(|| with_app(|a| a.quiz_skip()));
    window.on_qz_play_answer(|| with_app(|a| a.quiz_play_answer()));
    window.on_qz_retry(|| with_app(|a| a.quiz_retry()));
    window.on_set_theme(|i| with_app(|a| a.settings_set_theme(i)));
    window.on_set_close_to_tray_changed(|on| with_app(|a| a.set_close_to_tray(on)));
    window.on_set_clear_cache(|| with_app(|a| a.settings_clear_cache()));
    window.on_set_install(|| with_app(|a| a.install_now()));
    window.on_install_accept(|| with_app(|a| a.install_now()));
    window.on_install_dismiss(|| with_app(|a| a.install_dismiss()));
    window.on_set_on_top_changed(|v| with_app(|a| a.set_always_on_top(v)));
    window.on_set_discord_changed(|v| with_app(|a| a.set_discord_presence(v)));
    window.on_set_sleep(|m| with_app(|a| a.set_sleep(m)));
    window.on_set_open_site(|| with_app(|a| a.settings_open_site()));
    window.on_update_accept(|| with_app(|a| a.update_accept()));
    window.on_update_later(|| with_app(|a| a.update_later()));
    window.on_set_check_updates(|| with_app(|a| a.update_check(true)));
    window.on_set_auto_update_changed(|on| with_app(|a| a.set_auto_update_check(on)));

    // Screenshot mode leaves the desktop alone: no tray icon.
    #[cfg(feature = "shots")]
    let shooting = std::env::var_os("NK_SHOT").is_some();
    #[cfg(not(feature = "shots"))]
    let shooting = false;
    if !shooting {
        tray::install();
    }
    frame::install(&window);
    window.on_key(|text, ctrl, shift, alt, meta| {
        let mods = nk_app::shortcuts::Mods { ctrl, shift, alt, meta };
        let mut handled = false;
        with_app(|a| handled = a.on_key(&text, mods));
        handled
    });
    window.invoke_focus_keys();
    // Close: to the tray when that setting is on (the default), else quit.
    window.window().on_close_requested(|| {
        with_app(|a| a.close_requested());
        slint::CloseRequestResponse::HideWindow
    });

    with_app(|a| a.apply_theme());
    with_app(|a| a.sound_init());
    with_app(|a| a.extras_init());
    with_app(|a| a.load_catalog());
    with_app(|a| a.home_start());
    with_app(|a| a.install_offer());
    with_app(|a| a.update_start());
    // After the catalog load is under way, so restoring a session never delays the first screen.
    with_app(|a| a.library_restore());
    if let Some(path) = instance_file {
        if let Err(e) = instance::listen(&path, |m| post(move |app| app.on_instance_message(m))) {
            eprintln!("single-instance listener unavailable: {e}");
        }
    }
    // macOS sends links to the running app as Apple Events instead of starting a second copy.
    #[cfg(target_os = "macos")]
    let _ = slint::spawn_local(async {
        nk_app::platform::listen_for_links(|url| {
            let message = instance::message_for_args(&[String::new(), url]);
            if matches!(message, instance::Message::Link(_)) {
                post(move |app| app.on_instance_message(message));
            }
        });
    });
    // Started from a link with no app running (cold start from the browser).
    if matches!(message, instance::Message::Link(_)) {
        post(move |app| app.on_instance_message(message));
    }
    window.show()?;
    os_media::install();
    #[cfg(feature = "shots")]
    shot::start(&window);
    // Runs on with the window hidden in the tray; Quit ends it.
    slint::run_event_loop_until_quit()
}
