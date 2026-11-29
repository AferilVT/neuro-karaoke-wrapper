//! Quotes (the website's /quotes): a paged server list filtered by character and search.
//! "Watch clip" and "Source" open in the browser.
use crate::app::{post, App};
use crate::screens::home::rgb;
use crate::QuoteRow;
use nk_app::state::{thousands, ListUi, PagedList};
use nk_core::api::media::{self, Page, Quote};
use nk_core::theme::{EVIL, NEURO};
use nk_core::NkError;
use slint::{ModelRc, VecModel};
use std::rc::Rc;

/// Chip order on screen (0 is All) to the API's `character`.
const CHARACTERS: [Option<u8>; 4] = [None, Some(0), Some(1), Some(3)];

#[derive(Default)]
pub struct QuotesState {
    list: PagedList<Quote>,
    character: usize,
    query: String,
    started: bool,
    model: Option<Rc<VecModel<QuoteRow>>>,
}

fn row(q: &Quote) -> QuoteRow {
    let color = match q.character {
        1 => EVIL.primary,
        3 => NEURO.accent,
        _ => NEURO.primary,
    };
    QuoteRow {
        who: media::quote_character_label(q.character).into(),
        who_color: rgb(color),
        date: q.date.clone().unwrap_or_default().into(),
        text: q.text.as_str().into(),
        upvotes: thousands(q.upvotes).into(),
        submitter: q.submitter.as_str().into(),
        has_clip: q.clip_url.is_some(),
        has_source: q.source_url.is_some(),
    }
}

impl App {
    pub(crate) fn quotes_enter(&mut self) {
        if !self.quotes.started {
            self.quotes.started = true;
            self.quotes_reset();
            return;
        }
        if let Some(w) = self.ui() {
            w.set_q_rows(self.quotes.model.clone().map(ModelRc::from).unwrap_or_default());
        }
    }

    pub(crate) fn quotes_leave(&mut self) {
        if let Some(w) = self.ui() {
            w.set_q_rows(ModelRc::default());
        }
    }

    pub fn quotes_search(&mut self, query: &str) {
        self.quotes.query = query.trim().to_owned();
        self.quotes_reset();
    }

    pub fn quotes_set_character(&mut self, index: i32) {
        self.quotes.character = (index.max(0) as usize).min(CHARACTERS.len() - 1);
        self.quotes_reset();
    }

    pub fn quotes_reset(&mut self) {
        let gen = self.quotes.list.reset();
        let model = Rc::new(VecModel::default());
        self.quotes.model = Some(model.clone());
        if let Some(w) = self.ui() {
            w.set_q_character(self.quotes.character as i32);
            w.set_q_load_state(ListUi::Loading as i32);
            w.set_q_can_load_more(false);
            w.set_q_summary("".into());
            w.set_q_rows(ModelRc::from(model));
        }
        self.quotes_fetch(gen, 1);
    }

    pub fn quotes_load_more(&mut self) {
        if let Some((gen, page)) = self.quotes.list.begin_more() {
            if let Some(w) = self.ui() {
                w.set_q_loading_more(true);
            }
            self.quotes_fetch(gen, page);
        }
    }

    fn quotes_fetch(&self, gen: u64, page: usize) {
        let client = self.client.clone();
        let (character, query) = (CHARACTERS[self.quotes.character], self.quotes.query.clone());
        std::thread::spawn(move || {
            let result = media::fetch_quotes(&client, page, character, &query);
            post(move |app| app.on_quotes_page(gen, result));
        });
    }

    fn on_quotes_page(&mut self, gen: u64, page: Result<Page<Quote>, NkError>) {
        let list = &mut self.quotes.list;
        let stale = gen != list.generation;
        let start = list.on_page(gen, page);
        if stale {
            return;
        }
        if let (Some(start), Some(m)) = (start, &self.quotes.model) {
            for q in &self.quotes.list.items[start..] {
                m.push(row(q));
            }
        }
        let v = self.quotes.list.view("quotes");
        if let Some(w) = self.ui() {
            w.set_q_load_state(v.ui as i32);
            w.set_q_message(v.message.into());
            w.set_q_loading_more(false);
            w.set_q_can_load_more(v.can_load_more);
            w.set_q_summary(v.summary.into());
        }
        if let Some(e) = v.more_failed {
            self.show_notice(&format!("Couldn't load more: {e}"));
        }
    }

    pub fn quotes_open(&mut self, row: usize, clip: bool) {
        let Some(q) = self.quotes.list.items.get(row) else { return };
        let url = if clip { q.clip_url.clone() } else { q.source_url.clone() };
        if let Some(url) = url {
            if let Err(e) = nk_app::platform::open_url(&url) {
                self.show_notice(&format!("Couldn't open the link: {e}"));
            }
        }
    }
}
