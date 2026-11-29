//! Slint models that fetch cover art only for rows Slint actually asks for (i.e. visible rows of
//! a virtualised ListView), and accept the decoded image later via `set_cover`.
use crate::{ArtistRow, CardRow, SetlistCard, SongRow, VideoRow};
use slint::{Image, Model, ModelNotify, ModelRc, ModelTracker, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use nk_app::covers::CoverSlots;

/// Decoded covers each list model may hold (see `CoverSlots`). At 100 % scaling all 116 current
/// setlist cards fit (≈ 15 MB); at 200 % a grid holds ≈ 48 (≈ 25 MB).
const HELD_COVER_BYTES: usize = 24 * 1024 * 1024;
const MIN_HELD_COVERS: usize = 48;

/// Fetches a cover: `fetch(item index, url)`, stamped with the app's current image generation.
pub struct Requester {
    pub generation: Rc<Cell<u64>>,
    pub fetch: Box<dyn Fn(usize, String)>,
}

fn slots(len: usize) -> RefCell<CoverSlots> {
    RefCell::new(CoverSlots::new(len, HELD_COVER_BYTES, MIN_HELD_COVERS))
}

fn image_bytes(image: &Image) -> usize {
    let size = image.size();
    size.width as usize * size.height as usize * 4
}

/// A row type with a cover image slot.
pub trait CoverRow: Clone + 'static {
    fn set_cover(&mut self, image: Image);
}

impl CoverRow for SongRow {
    fn set_cover(&mut self, image: Image) {
        self.cover = image;
    }
}

impl CoverRow for VideoRow {
    fn set_cover(&mut self, image: Image) {
        self.thumb = image;
    }
}

impl CoverRow for ArtistRow {
    fn set_cover(&mut self, image: Image) {
        self.image = image;
    }
}

/// A virtualised list whose covers load as rows are displayed (bounded by `CoverSlots`).
pub struct ListModel<R> {
    rows: RefCell<Vec<R>>,
    urls: RefCell<Vec<Option<String>>>,
    slots: RefCell<CoverSlots>,
    request: Requester,
    notify: ModelNotify,
}

pub type SongsModel = ListModel<SongRow>;
pub type ArtistsModel = ListModel<ArtistRow>;
pub type VideosModel = ListModel<VideoRow>;

impl<R: CoverRow> ListModel<R> {
    pub fn new(rows: Vec<R>, urls: Vec<Option<String>>, request: Requester) -> Self {
        let n = rows.len();
        Self { rows: RefCell::new(rows), urls: RefCell::new(urls), slots: slots(n), request, notify: Default::default() }
    }

    /// Appends rows (the next page) without touching covers already shown.
    pub fn append(&self, rows: Vec<R>, urls: Vec<Option<String>>) {
        let (start, added) = (self.rows.borrow().len(), rows.len());
        if added == 0 {
            return;
        }
        self.slots.borrow_mut().grow(added);
        self.rows.borrow_mut().extend(rows);
        self.urls.borrow_mut().extend(urls);
        self.notify.row_added(start, added);
    }

    pub fn set_cover(&self, index: usize, image: Image) {
        let bytes = image_bytes(&image);
        match self.rows.borrow_mut().get_mut(index) {
            Some(row) => row.set_cover(image),
            None => return,
        }
        self.notify.row_changed(index);
        let evicted = self.slots.borrow_mut().on_loaded(index, bytes);
        self.drop_covers(evicted);
    }

    /// Releases every decoded cover (screen left); visible rows re-request them later.
    pub fn clear_covers(&self) {
        let held = self.slots.borrow_mut().clear();
        self.drop_covers(held);
    }

    fn drop_covers(&self, indices: Vec<usize>) {
        for i in indices {
            if let Some(row) = self.rows.borrow_mut().get_mut(i) {
                row.set_cover(Image::default());
            }
            self.notify.row_changed(i);
        }
    }
}

impl SongsModel {
    /// Replace artist lines (credits arrived after the list was opened), keeping covers.
    pub fn set_artists(&self, artists: Vec<String>) {
        let changed: Vec<usize> = {
            let mut rows = self.rows.borrow_mut();
            rows.iter_mut()
                .zip(artists)
                .enumerate()
                .filter_map(|(i, (r, a))| {
                    (r.artist.as_str() != a).then(|| {
                        r.artist = a.into();
                        i
                    })
                })
                .collect()
        };
        for i in changed {
            self.notify.row_changed(i);
        }
    }

    pub fn set_playing(&self, playing: Option<usize>) {
        let changed: Vec<usize> = {
            let mut rows = self.rows.borrow_mut();
            rows.iter_mut()
                .enumerate()
                .filter_map(|(i, r)| {
                    let want = Some(i) == playing;
                    (r.playing != want).then(|| {
                        r.playing = want;
                        i
                    })
                })
                .collect()
        };
        for i in changed {
            self.notify.row_changed(i);
        }
    }
}

impl<R: CoverRow> Model for ListModel<R> {
    type Data = R;

    fn row_count(&self) -> usize {
        self.rows.borrow().len()
    }

    fn row_data(&self, row: usize) -> Option<R> {
        let data = self.rows.borrow().get(row).cloned()?;
        if self.slots.borrow_mut().should_request(row, self.request.generation.get()) {
            let url = self.urls.borrow().get(row).cloned().flatten();
            if let Some(url) = url {
                (self.request.fetch)(row, url);
            }
        }
        self.slots.borrow_mut().touch(row..row + 1);
        Some(data)
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Setlist cards chunked into rows of `columns` so the grid can live in a virtualised ListView.
pub struct CardsModel {
    cards: RefCell<Vec<SetlistCard>>,
    urls: RefCell<Vec<Option<String>>>,
    slots: RefCell<CoverSlots>,
    columns: Cell<usize>,
    request: Requester,
    notify: ModelNotify,
}

impl CardsModel {
    pub fn new(cards: Vec<SetlistCard>, urls: Vec<Option<String>>, columns: usize, request: Requester) -> Self {
        let n = cards.len();
        Self {
            cards: RefCell::new(cards),
            urls: RefCell::new(urls),
            slots: slots(n),
            columns: Cell::new(columns.max(1)),
            request,
            notify: Default::default(),
        }
    }

    /// Appends cards (the next page) without touching covers already shown.
    pub fn append(&self, cards: Vec<SetlistCard>, urls: Vec<Option<String>>) {
        let cols = self.columns.get();
        let old_rows = self.cards.borrow().len().div_ceil(cols);
        self.slots.borrow_mut().grow(cards.len());
        self.cards.borrow_mut().extend(cards);
        self.urls.borrow_mut().extend(urls);
        let new_rows = self.cards.borrow().len().div_ceil(cols);
        if old_rows > 0 {
            self.notify.row_changed(old_rows - 1); // a partly filled last row gains cards
        }
        if new_rows > old_rows {
            self.notify.row_added(old_rows, new_rows - old_rows);
        }
    }

    pub fn set_columns(&self, columns: usize) {
        let columns = columns.max(1);
        if self.columns.replace(columns) != columns {
            self.notify.reset();
        }
    }

    pub fn set_cover(&self, index: usize, image: Image) {
        let bytes = image_bytes(&image);
        match self.cards.borrow_mut().get_mut(index) {
            Some(c) => c.cover = image,
            None => return,
        }
        self.notify.row_changed(index / self.columns.get());
        let evicted = self.slots.borrow_mut().on_loaded(index, bytes);
        self.drop_covers(evicted);
    }

    /// Releases every decoded cover (screen left); visible cards re-request them later.
    pub fn clear_covers(&self) {
        let held = self.slots.borrow_mut().clear();
        self.drop_covers(held);
    }

    fn drop_covers(&self, indices: Vec<usize>) {
        for i in indices {
            if let Some(c) = self.cards.borrow_mut().get_mut(i) {
                c.cover = Image::default();
            }
            self.notify.row_changed(i / self.columns.get());
        }
    }
}

impl Model for CardsModel {
    type Data = CardRow;

    fn row_count(&self) -> usize {
        self.cards.borrow().len().div_ceil(self.columns.get())
    }

    fn row_data(&self, row: usize) -> Option<CardRow> {
        let cols = self.columns.get();
        let start = row * cols;
        let end = (start + cols).min(self.cards.borrow().len());
        if start >= end {
            return None;
        }
        {
            let mut slots = self.slots.borrow_mut();
            let generation = self.request.generation.get();
            for i in start..end {
                if slots.should_request(i, generation) {
                    if let Some(Some(url)) = self.urls.borrow().get(i) {
                        (self.request.fetch)(i, url.clone());
                    }
                }
            }
            slots.touch(start..end);
        }
        let cards = self.cards.borrow()[start..end].to_vec();
        Some(CardRow { first: start as i32, cards: ModelRc::new(VecModel::from(cards)) })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
