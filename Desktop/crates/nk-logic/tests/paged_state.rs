use nk_logic::state::PagedList;
use nk_core::api::media::{Page, PAGE_SIZE};
use nk_core::NkError;

fn page(n: usize, total: usize) -> Result<Page<u32>, NkError> {
    Ok(Page { items: (0..n as u32).collect(), total })
}

#[test]
fn reset_starts_loading_page_one() {
    let mut p: PagedList<u32> = PagedList::default();
    let gen = p.reset();
    assert!(p.loading);
    assert_eq!(p.request(), (gen, 1));
}

#[test]
fn first_page_fills_and_more_is_available() {
    let mut p = PagedList::default();
    let gen = p.reset();
    assert_eq!(p.on_page(gen, page(PAGE_SIZE, 120)), Some(0));
    assert_eq!(p.items.len(), PAGE_SIZE);
    assert!(!p.loading);
    assert!(p.can_load_more());
    assert_eq!(p.begin_more(), Some((gen, 2)));
    assert!(p.loading);
    assert_eq!(p.begin_more(), None, "one request at a time");
}

#[test]
fn second_page_appends_and_reports_where() {
    let mut p = PagedList::default();
    let gen = p.reset();
    p.on_page(gen, page(PAGE_SIZE, 60));
    p.begin_more();
    assert_eq!(p.on_page(gen, page(10, 60)), Some(PAGE_SIZE));
    assert_eq!(p.items.len(), 60);
    assert!(!p.can_load_more());
}

#[test]
fn skipped_items_still_count_as_fetched() {
    // A page of 50 where the parser dropped 2 items (no audio) must not look like the end.
    let mut p = PagedList::default();
    let gen = p.reset();
    p.on_page(gen, page(48, 200));
    assert!(p.can_load_more());
}

#[test]
fn an_empty_page_ends_the_list() {
    let mut p = PagedList::default();
    let gen = p.reset();
    p.on_page(gen, page(0, 500));
    assert!(!p.can_load_more());
}

#[test]
fn stale_pages_are_dropped() {
    let mut p = PagedList::default();
    let old = p.reset();
    let new = p.reset();
    assert_eq!(p.on_page(old, page(5, 5)), None);
    assert!(p.items.is_empty());
    assert!(p.loading, "the newer request is still out");
    assert_eq!(p.on_page(new, page(5, 5)), Some(0));
}

#[test]
fn errors_keep_items_and_allow_retry() {
    let mut p = PagedList::default();
    let gen = p.reset();
    p.on_page(gen, page(PAGE_SIZE, 200));
    p.begin_more();
    assert_eq!(p.on_page(gen, Err(NkError::Decode("x".into()))), None);
    assert_eq!(p.items.len(), PAGE_SIZE);
    assert!(p.error.is_some());
    assert!(!p.loading);
    assert_eq!(p.begin_more(), Some((gen, 2)), "the failed page is asked for again");
}

#[test]
fn ui_state_follows_the_first_page() {
    use nk_logic::state::ListUi;
    let mut p: PagedList<u32> = PagedList::default();
    let gen = p.reset();
    assert_eq!(p.ui_state(), ListUi::Loading);
    p.on_page(gen, Err(NkError::Decode("x".into())));
    assert_eq!(p.ui_state(), ListUi::Failed);
    let gen = p.reset();
    p.on_page(gen, page(0, 0));
    assert_eq!(p.ui_state(), ListUi::Empty);
    let gen = p.reset();
    p.on_page(gen, page(3, 3));
    assert_eq!(p.ui_state(), ListUi::Ready);
    assert_eq!(p.ui_state() as i32, 1, "the number the screens' load-state expects");
}

#[test]
fn a_failed_later_page_keeps_the_list_shown() {
    use nk_logic::state::ListUi;
    let mut p: PagedList<u32> = PagedList::default();
    let gen = p.reset();
    p.on_page(gen, page(PAGE_SIZE, 200));
    let (g, _) = p.begin_more().unwrap();
    p.on_page(g, Err(NkError::Decode("x".into())));
    assert_eq!(p.ui_state(), ListUi::Ready);
}

#[test]
fn view_has_summary_and_messages() {
    let mut p: PagedList<u32> = PagedList::default();
    let gen = p.reset();
    p.on_page(gen, Err(NkError::Decode("boom".into())));
    let v = p.view("quotes");
    assert!(v.message.starts_with("Couldn't load quotes: "), "{}", v.message);
    assert_eq!(v.summary, "");
    let gen = p.reset();
    p.on_page(gen, page(0, 0));
    assert_eq!(p.view("quotes").message, "No quotes found.");
    let gen = p.reset();
    p.on_page(gen, page(PAGE_SIZE, 23754));
    let v = p.view("soundbites");
    assert_eq!(v.summary, "23,754 soundbites");
    assert!(v.can_load_more);
    assert_eq!(v.more_failed, None);
}

#[test]
fn view_offers_retry_after_a_failed_later_page() {
    let mut p: PagedList<u32> = PagedList::default();
    let gen = p.reset();
    p.on_page(gen, page(PAGE_SIZE, PAGE_SIZE + 1));
    let (g, _) = p.begin_more().unwrap();
    p.on_page(g, Err(NkError::Decode("boom".into())));
    let v = p.view("videos");
    assert!(v.more_failed.is_some());
    assert!(v.can_load_more, "Load more stays as the retry");
}
