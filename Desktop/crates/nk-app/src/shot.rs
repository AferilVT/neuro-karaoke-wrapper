//! Dev tool (cargo feature `shots`): runs the real app with no OS window, drawing into memory,
//! and saves screens as PNGs. Nothing appears on the desktop and nothing takes focus.
//!
//!   NK_SHOT=<out dir>  NK_SHOT_PLAN="0:home,5:library"  NK_SHOT_SIZE=1280x800
//!   NK_SHOT_WAIT=8 (seconds before the first shot, for the catalog and covers)
//!
//! Each plan entry is `<screen index>:<file name>` (indices: screens::Screen::from_index), which
//! opens that screen and shoots it, or one input step (logical pixels):
//!   `hover:x:y`  `click:x:y`  `rclick:x:y`  `dclick:x:y`  `scroll:x:y:dy`  `type:text`
//!   `key:<name>` (enter, esc, tab, backspace, space, left, right, up, down)
//!   `go:<index>`  `shot:<name>`  `wait`
//! Steps run 2.5 s apart. After the last step the app quits.
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, PlatformError, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

enum Msg {
    Run(Box<dyn FnOnce() + Send>),
    Quit,
}

struct Proxy(Mutex<Sender<Msg>>);

impl EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), slint::EventLoopError> {
        let _ = self.0.lock().unwrap().send(Msg::Quit);
        Ok(())
    }
    fn invoke_from_event_loop(&self, event: Box<dyn FnOnce() + Send>) -> Result<(), slint::EventLoopError> {
        let _ = self.0.lock().unwrap().send(Msg::Run(event));
        Ok(())
    }
}

struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
    tx: Sender<Msg>,
    rx: RefCell<Option<Receiver<Msg>>>,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Proxy(Mutex::new(self.tx.clone()))))
    }
    fn run_event_loop(&self) -> Result<(), PlatformError> {
        let rx = self.rx.borrow_mut().take().ok_or_else(|| PlatformError::from("event loop already ran"))?;
        // Draw whenever something changed, like a real window: lists request their covers as rows
        // are drawn, so drawing only for the shots would delay every cover until after the shot.
        let (w, _) = size();
        let mut frame = vec![PremultipliedRgbaColor::default(); (w * size().1) as usize];
        loop {
            slint::platform::update_timers_and_animations();
            self.window.draw_if_needed(|renderer| {
                renderer.render(&mut frame, w as usize);
            });
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    Msg::Run(f) => f(),
                    Msg::Quit => return Ok(()),
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }
}

thread_local! {
    static WINDOW: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

fn size() -> (u32, u32) {
    let s = std::env::var("NK_SHOT_SIZE").unwrap_or_default();
    s.split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .unwrap_or((1280, 800))
}

/// Puts the headless platform in place when `NK_SHOT` is set. Call before the window exists.
pub fn install() -> bool {
    if std::env::var_os("NK_SHOT").is_none() {
        return false;
    }
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let (w, h) = size();
    window.set_size(PhysicalSize::new(w, h));
    WINDOW.with(|cell| *cell.borrow_mut() = Some(window.clone()));
    let (tx, rx) = channel();
    let platform = Headless { window, start: Instant::now(), tx, rx: RefCell::new(Some(rx)) };
    slint::platform::set_platform(Box::new(platform)).is_ok()
}

fn save(path: &PathBuf) {
    WINDOW.with(|cell| {
        let Some(window) = cell.borrow().clone() else { return };
        let (w, h) = size();
        let mut buffer = vec![PremultipliedRgbaColor::default(); (w * h) as usize];
        window.request_redraw();
        window.draw_if_needed(|renderer| {
            renderer.render(&mut buffer, w as usize);
        });
        let mut bytes = Vec::with_capacity(buffer.len() * 3);
        for p in &buffer {
            bytes.extend_from_slice(&[p.red, p.green, p.blue]);
        }
        let Ok(file) = std::fs::File::create(path) else { return };
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = enc.write_header() {
            let _ = writer.write_image_data(&bytes);
        }
        eprintln!("shot {}", path.display());
    });
}

enum Step {
    Go(i32),
    Shot(String),
    Hover(f32, f32),
    Click(f32, f32, slint::platform::PointerEventButton, bool),
    Scroll(f32, f32, f32),
    Type(String),
    Wait,
}

fn parse(entry: &str) -> Vec<Step> {
    use slint::platform::PointerEventButton as B;
    let parts: Vec<&str> = entry.trim().split(':').collect();
    let num = |i: usize| parts.get(i).and_then(|v| v.trim().parse::<f32>().ok());
    let xy = || Some((num(1)?, num(2)?));
    match parts.first().copied().unwrap_or("") {
        "hover" => xy().map(|(x, y)| vec![Step::Hover(x, y)]).unwrap_or_default(),
        "click" => xy().map(|(x, y)| vec![Step::Click(x, y, B::Left, false)]).unwrap_or_default(),
        "rclick" => xy().map(|(x, y)| vec![Step::Click(x, y, B::Right, false)]).unwrap_or_default(),
        "dclick" => xy().map(|(x, y)| vec![Step::Click(x, y, B::Left, true)]).unwrap_or_default(),
        "scroll" => match (xy(), num(3)) {
            (Some((x, y)), Some(dy)) => vec![Step::Scroll(x, y, dy)],
            _ => vec![],
        },
        "type" => vec![Step::Type(entry.trim()[5..].to_string())],
        "key" => {
            use slint::platform::Key;
            let k: slint::SharedString = match parts.get(1).copied().unwrap_or("") {
                "enter" => Key::Return.into(),
                "esc" => Key::Escape.into(),
                "tab" => Key::Tab.into(),
                "backspace" => Key::Backspace.into(),
                "space" => " ".into(),
                "left" => Key::LeftArrow.into(),
                "right" => Key::RightArrow.into(),
                "up" => Key::UpArrow.into(),
                "down" => Key::DownArrow.into(),
                _ => return vec![],
            };
            vec![Step::Type(k.to_string())]
        }
        "go" => num(1).map(|i| vec![Step::Go(i as i32)]).unwrap_or_default(),
        "shot" => vec![Step::Shot(parts.get(1).unwrap_or(&"shot").trim().to_string())],
        "wait" => vec![Step::Wait],
        _ => match (parts.first().and_then(|v| v.trim().parse().ok()), parts.get(1)) {
            (Some(i), Some(name)) => vec![Step::Go(i), Step::Shot(name.trim().to_string())],
            _ => vec![],
        },
    }
}

fn dispatch(event: slint::platform::WindowEvent) {
    WINDOW.with(|cell| {
        if let Some(window) = cell.borrow().clone() {
            window.window().dispatch_event(event);
        }
    });
}

fn press(x: f32, y: f32, button: slint::platform::PointerEventButton) {
    use slint::platform::WindowEvent as E;
    let position = slint::LogicalPosition::new(x, y);
    dispatch(E::PointerMoved { position });
    dispatch(E::PointerPressed { position, button });
    dispatch(E::PointerReleased { position, button });
}

fn run(w: &crate::AppWindow, step: &Step, dir: &std::path::Path) {
    use slint::platform::WindowEvent as E;
    match step {
        Step::Go(i) => w.invoke_navigate(*i),
        Step::Shot(name) => save(&dir.join(format!("{name}.png"))),
        Step::Hover(x, y) => dispatch(E::PointerMoved { position: slint::LogicalPosition::new(*x, *y) }),
        Step::Click(x, y, button, double) => {
            press(*x, *y, *button);
            if *double {
                press(*x, *y, *button);
            }
        }
        Step::Scroll(x, y, dy) => dispatch(E::PointerScrolled {
            position: slint::LogicalPosition::new(*x, *y),
            delta_x: 0.0,
            delta_y: *dy,
        }),
        Step::Type(text) => {
            for ch in text.chars() {
                let text: slint::SharedString = ch.to_string().into();
                dispatch(E::KeyPressed { text: text.clone() });
                dispatch(E::KeyReleased { text });
            }
        }
        Step::Wait => {}
    }
}

/// Starts the shot plan once the app is set up.
pub fn start(window: &crate::AppWindow) {
    let Some(dir) = std::env::var_os("NK_SHOT").map(PathBuf::from) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let plan: Vec<Step> = std::env::var("NK_SHOT_PLAN").unwrap_or_else(|_| "0:home".into()).split(',').flat_map(parse).collect();
    let wait: u64 = std::env::var("NK_SHOT_WAIT").ok().and_then(|s| s.parse().ok()).unwrap_or(8);
    let weak = window.as_weak();
    let step = Rc::new(RefCell::new(0usize));
    // First wait for the catalog, then one step every 2.5 s.
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::SingleShot, Duration::from_secs(wait), move || {
        let tick = slint::Timer::default();
        let weak = weak.clone();
        let step = step.clone();
        let dir = dir.clone();
        tick.start(slint::TimerMode::Repeated, Duration::from_millis(2500), move || {
            let Some(w) = weak.upgrade() else { return };
            let i = *step.borrow();
            PLAN.with(|p| {
                if let Some(s) = p.borrow().get(i) {
                    run(&w, s, &dir);
                }
            });
            *step.borrow_mut() += 1;
            if PLAN.with(|p| *step.borrow() >= p.borrow().len()) {
                let _ = slint::quit_event_loop();
            }
        });
        std::mem::forget(tick);
    });
    PLAN.with(|p| *p.borrow_mut() = plan);
    std::mem::forget(timer);
}

thread_local! {
    static PLAN: RefCell<Vec<Step>> = const { RefCell::new(Vec::new()) };
}
