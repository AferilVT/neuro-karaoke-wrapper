//! The "⋯" song menu: which items a song gets, and the small rules behind playlist editing.

/// What the menu knows about the song it was opened on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuContext {
    /// A catalog song (radio and legacy songs have none, so the API can't act on them).
    pub has_server_id: bool,
    pub signed_in: bool,
    /// Opened on row `.0` of one of your own playlists, which has `.1` songs.
    pub own_playlist_row: Option<(usize, usize)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MenuItems {
    pub queue: bool,
    pub favourite: bool,
    pub add_to_playlist: bool,
    pub info: bool,
    pub link: bool,
    pub move_up: bool,
    pub move_down: bool,
    pub remove: bool,
}

impl MenuItems {
    pub fn for_context(c: &MenuContext) -> Self {
        let api = c.has_server_id;
        let mine = c.own_playlist_row.filter(|_| api && c.signed_in);
        MenuItems {
            queue: true,
            favourite: api && c.signed_in,
            add_to_playlist: api && c.signed_in,
            info: api,
            link: api,
            move_up: mine.is_some_and(|(row, _)| row > 0),
            move_down: mine.is_some_and(|(row, len)| row + 1 < len),
            remove: mine.is_some(),
        }
    }
}

/// Where the song with server id `id` is now, for a menu opened on row `stored`: that row while it
/// still holds the song, otherwise the song's first row; None once it has left the list.
pub fn current_row(ids: &[Option<&str>], stored: usize, id: &str) -> Option<usize> {
    if ids.get(stored) == Some(&Some(id)) {
        return Some(stored);
    }
    ids.iter().position(|i| *i == Some(id))
}

/// `list` with the item at `from` moved to `to`; `None` when nothing would move.
pub fn move_item<T: Clone>(list: &[T], from: usize, to: usize) -> Option<Vec<T>> {
    if from == to || from >= list.len() || to >= list.len() {
        return None;
    }
    let mut out = list.to_vec();
    let item = out.remove(from);
    out.insert(to, item);
    Some(out)
}

const MAX_NAME: usize = 100;

/// A playlist name as it will be saved: trimmed, not empty, at most 100 characters.
pub fn playlist_name(input: &str) -> Result<String, &'static str> {
    let name = input.trim();
    if name.is_empty() {
        return Err("Give the playlist a name.");
    }
    Ok(name.chars().take(MAX_NAME).collect::<String>().trim_end().to_owned())
}

/// Runs jobs one at a time in the order they came (playlist moves and removes, so the server
/// applies them in the order the list shows them).
#[derive(Debug)]
pub struct Serial<T> {
    busy: bool,
    queue: std::collections::VecDeque<T>,
}

impl<T> Default for Serial<T> {
    fn default() -> Self {
        Self { busy: false, queue: Default::default() }
    }
}

impl<T> Serial<T> {
    /// The job to run now, or `None` when it waits behind the running one.
    pub fn submit(&mut self, job: T) -> Option<T> {
        if self.busy {
            self.queue.push_back(job);
            None
        } else {
            self.busy = true;
            Some(job)
        }
    }

    /// The running job ended: the next to run. A failure drops the waiting ones (they were made
    /// from an order the server no longer has).
    pub fn finish(&mut self, ok: bool) -> Option<T> {
        if !ok {
            self.queue.clear();
        }
        let next = self.queue.pop_front();
        self.busy = next.is_some();
        next
    }
}

/// Tells a reply for the dialog that is open now from one for a dialog closed since.
#[derive(Debug, Default)]
pub struct Ticket(u64);

impl Ticket {
    /// A new dialog: earlier tickets go stale.
    pub fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    pub fn current(&self) -> u64 {
        self.0
    }

    pub fn is_current(&self, ticket: u64) -> bool {
        self.0 == ticket
    }
}
