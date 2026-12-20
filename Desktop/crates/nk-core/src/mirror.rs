//! The live servers (radio chat, Listen Along) have a second address for people who can't reach
//! the main one, mostly in China. The site uses it on cn.twinskaraoke.com; both lead to the same
//! rooms and chat. Here it is tried whenever the main address doesn't answer.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const MIRRORS: [(&str, &str); 2] = [
    ("://listen-along.neurokaraoke.com/", "://ws-cn.twinskaraoke.com/listen-along/"),
    ("://radio-chat.neurokaraoke.com/", "://ws-cn.twinskaraoke.com/radio-chat/"),
];
/// A blocked server often just never answers, so the first address doesn't get the full time.
const FIRST_TRY: Duration = Duration::from_secs(6);
/// The mirror worked last, so it goes first. Shared by rooms and chat.
static MIRROR_FIRST: AtomicBool = AtomicBool::new(false);

fn mirror_of(url: &str) -> Option<String> {
    MIRRORS.iter().find(|(main, _)| url.contains(main)).map(|(main, mirror)| url.replacen(main, mirror, 1))
}

/// Runs `go` on `url`, and on its other address if the first was `unreachable`.
pub(crate) fn reach<T, E>(
    url: &str,
    timeout: Duration,
    unreachable: fn(&E) -> bool,
    go: impl Fn(&str, Duration) -> Result<T, E>,
) -> Result<T, E> {
    reach_from(&MIRROR_FIRST, url, timeout, unreachable, go)
}

fn reach_from<T, E>(
    mirror_first: &AtomicBool,
    url: &str,
    timeout: Duration,
    unreachable: fn(&E) -> bool,
    go: impl Fn(&str, Duration) -> Result<T, E>,
) -> Result<T, E> {
    let Some(mirror) = mirror_of(url) else { return go(url, timeout) };
    let swapped = mirror_first.load(Ordering::Relaxed);
    let (first, second) = if swapped { (mirror.as_str(), url) } else { (url, mirror.as_str()) };
    match go(first, timeout.min(FIRST_TRY)) {
        Err(e) if unreachable(&e) => {
            let r = go(second, timeout);
            if r.is_ok() {
                mirror_first.store(!swapped, Ordering::Relaxed);
            }
            r
        }
        r => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const ROOMS: &str = crate::listen::ROOMS_URL;
    const CN_ROOMS: &str = "https://ws-cn.twinskaraoke.com/listen-along/rooms/public";

    #[test]
    fn mirror_addresses() {
        assert_eq!(mirror_of(ROOMS).as_deref(), Some(CN_ROOMS));
        assert_eq!(
            mirror_of(&format!("{}?lang=en", crate::chat::CHAT_WS)).as_deref(),
            Some("wss://ws-cn.twinskaraoke.com/radio-chat/ws?lang=en")
        );
        assert_eq!(mirror_of(crate::listen::LISTEN_WS).as_deref(), Some("wss://ws-cn.twinskaraoke.com/listen-along/ws"));
        assert_eq!(mirror_of("https://api.neurokaraoke.com/api/x"), None);
    }

    #[test]
    fn falls_back_and_remembers_what_worked() {
        let flag = AtomicBool::new(false);
        let tried = RefCell::new(Vec::new());
        let run = |works: &'static str| {
            tried.borrow_mut().clear();
            let r = reach_from(&flag, ROOMS, Duration::from_secs(15), |e| *e == "down", |u, t| {
                tried.borrow_mut().push((u.to_owned(), t.as_secs()));
                if u.contains(works) { Ok(()) } else { Err("down") }
            });
            (r.is_ok(), tried.borrow().clone())
        };
        let (main, cn) = (|t| (ROOMS.to_owned(), t), |t| (CN_ROOMS.to_owned(), t));
        assert_eq!(run("neurokaraoke.com"), (true, vec![main(6)]));
        assert_eq!(run("ws-cn"), (true, vec![main(6), cn(15)]));
        assert_eq!(run("ws-cn"), (true, vec![cn(6)]));
        assert_eq!(run("neither"), (false, vec![cn(6), main(15)]));
        assert_eq!(run("neurokaraoke.com"), (true, vec![cn(6), main(15)]));
        assert_eq!(run("neurokaraoke.com"), (true, vec![main(6)]));
    }

    #[test]
    fn an_answer_is_not_a_reason_to_switch() {
        let tries = RefCell::new(0);
        let r: Result<(), _> = reach_from(&AtomicBool::new(false), ROOMS, FIRST_TRY, |e| *e == "down", |_, _| {
            *tries.borrow_mut() += 1;
            Err("refused sign-in")
        });
        assert_eq!((r, tries.into_inner()), (Err("refused sign-in"), 1));
    }
}
