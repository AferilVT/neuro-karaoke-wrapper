//! Videos (the website's /videos): a paged server list with search. The app has no video
//! player, so a click opens the video in the browser.
use crate::app::{post, App};
use crate::images::to_slint;
use crate::models::VideosModel;
use crate::VideoRow;
use nk_app::state::{ListUi, PagedList};
use nk_core::api::media::{self, Page, Video};
use nk_core::images::{Rgba, ThumbSize};
use nk_core::NkError;
use slint::{Image, ModelRc};
use std::rc::Rc;

#[derive(Default)]
pub struct VideosState {
    list: PagedList<Video>,
    query: String,
    started: bool,
    model: Option<Rc<VideosModel>>,
}

fn row(v: &Video, today: &str) -> VideoRow {
    let meta: Vec<String> =
        [media::not_after(v.date.as_deref(), today), Some(media::duration_label(v.duration_s))].into_iter().flatten().filter(|s| !s.is_empty()).collect();
    VideoRow {
        title: v.name.as_str().into(),
        meta: meta.join(" · ").into(),
        description: v.description.lines().next().unwrap_or("").into(),
        thumb: Image::default(),
        watchalong: v.watchalong,
    }
}

impl App {
    pub(crate) fn videos_enter(&mut self) {
        if !self.videos.started {
            self.videos.started = true;
            self.videos_reset();
            return;
        }
        if let Some(w) = self.ui() {
            w.set_v_rows(self.videos.model.clone().map(ModelRc::from).unwrap_or_default());
        }
    }

    pub(crate) fn videos_leave(&mut self) {
        if let Some(m) = &self.videos.model {
            m.clear_covers();
        }
        if let Some(w) = self.ui() {
            w.set_v_rows(ModelRc::default());
        }
    }

    pub fn videos_search(&mut self, query: &str) {
        self.videos.query = query.trim().to_owned();
        self.videos_reset();
    }

    pub fn videos_reset(&mut self) {
        let gen = self.videos.list.reset();
        self.bump_images();
        let model = Rc::new(VideosModel::new(
            Vec::new(),
            Vec::new(),
            self.requester(ThumbSize::Card, move |i, rgba| post(move |app| app.on_video_thumb(gen, i, rgba))),
        ));
        self.videos.model = Some(model.clone());
        if let Some(w) = self.ui() {
            w.set_v_load_state(ListUi::Loading as i32);
            w.set_v_can_load_more(false);
            w.set_v_summary("".into());
            w.set_v_rows(ModelRc::from(model));
        }
        self.videos_fetch(gen, 1);
    }

    pub fn videos_load_more(&mut self) {
        if let Some((gen, page)) = self.videos.list.begin_more() {
            if let Some(w) = self.ui() {
                w.set_v_loading_more(true);
            }
            self.videos_fetch(gen, page);
        }
    }

    fn videos_fetch(&self, gen: u64, page: usize) {
        let (client, query) = (self.client.clone(), self.videos.query.clone());
        std::thread::spawn(move || {
            let result = media::fetch_videos(&client, page, &query);
            post(move |app| app.on_videos_page(gen, result));
        });
    }

    fn on_videos_page(&mut self, gen: u64, page: Result<Page<Video>, NkError>) {
        let list = &mut self.videos.list;
        let stale = gen != list.generation;
        let start = list.on_page(gen, page);
        if stale {
            return;
        }
        if let (Some(start), Some(m)) = (start, &self.videos.model) {
            let (new, today) = (&self.videos.list.items[start..], media::today());
            m.append(new.iter().map(|v| row(v, &today)).collect(), new.iter().map(|v| v.thumbnail_url.clone()).collect());
        }
        let v = self.videos.list.view("videos");
        if let Some(w) = self.ui() {
            w.set_v_load_state(v.ui as i32);
            w.set_v_message(v.message.into());
            w.set_v_loading_more(false);
            w.set_v_can_load_more(v.can_load_more);
            w.set_v_summary(v.summary.into());
        }
        if let Some(e) = v.more_failed {
            self.show_notice(&format!("Couldn't load more: {e}"));
        }
    }

    fn on_video_thumb(&mut self, gen: u64, index: usize, rgba: Rgba) {
        if gen == self.videos.list.generation {
            if let Some(m) = &self.videos.model {
                m.set_cover(index, to_slint(&rgba));
            }
        }
    }

    pub fn videos_open(&mut self, row: usize) {
        let Some(url) = self.videos.list.items.get(row).map(|v| v.url.clone()) else { return };
        if let Err(e) = nk_app::platform::open_url(&url) {
            self.show_notice(&format!("Couldn't open the video: {e}"));
        }
    }
}
