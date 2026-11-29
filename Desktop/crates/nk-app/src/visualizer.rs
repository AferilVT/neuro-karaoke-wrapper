//! The visualizer on Now Playing: 64 bars of what is being heard, bass in the middle. It only runs (a 20 fps timer and
//! an FFT per tick) while it is switched on, Now Playing is on screen and something plays; a
//! hidden or minimised window skips the FFT.
use crate::app::{with_app, App};
use nk_audio::spectrum::{mirror, Analyzer, BARS};
use nk_audio::tap::Tap;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::rc::Rc;
use std::time::Duration;

/// 20 fps: smooth enough for bars, and each frame is a software redraw of the strip.
const TICK: Duration = Duration::from_millis(50);

#[derive(Default)]
pub struct Viz {
    pub(crate) tap: Tap,
    on: bool,
    /// Now Playing is on screen.
    shown: bool,
    timer: Option<slint::Timer>,
    analyzer: Option<(u32, Analyzer)>,
    model: Option<Rc<VecModel<f32>>>,
    samples: Vec<f32>,
}

impl App {
    pub fn toggle_visualizer(&mut self) {
        self.viz.on = !self.viz.on;
        if let Some(w) = self.ui() {
            w.set_np_viz_on(self.viz.on);
        }
        self.viz_sync();
    }

    /// Now Playing came on screen.
    pub(crate) fn viz_start(&mut self) {
        self.viz.shown = true;
        self.viz_sync();
    }

    /// Now Playing left the screen.
    pub(crate) fn viz_stop(&mut self) {
        self.viz.shown = false;
        self.viz_sync();
    }

    /// Starts or stops the bars to match on / shown / playing.
    pub(crate) fn viz_sync(&mut self) {
        if nk_app::viz_gate::runs(self.viz.on, self.viz.shown, self.playing) {
            self.viz_run();
        } else {
            self.viz_halt();
        }
    }

    fn viz_run(&mut self) {
        if self.viz.timer.is_some() {
            return;
        }
        let model = Rc::new(VecModel::from(vec![0.0f32; BARS]));
        if let Some(w) = self.ui() {
            w.set_np_bars(ModelRc::from(model.clone()));
        }
        self.viz.model = Some(model);
        self.viz.tap.set_enabled(true);
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::Repeated, TICK, || with_app(|a| a.viz_tick()));
        self.viz.timer = Some(timer);
    }

    fn viz_halt(&mut self) {
        self.viz.tap.set_enabled(false);
        self.viz.tap.clear();
        if self.viz.timer.is_none() && self.viz.model.is_none() {
            return;
        }
        self.viz.timer = None;
        self.viz.model = None;
        self.viz.analyzer = None;
        if let Some(w) = self.ui() {
            w.set_np_bars(ModelRc::default());
        }
    }

    fn viz_tick(&mut self) {
        let rate = self.viz.tap.rate();
        let Some(model) = self.viz.model.clone() else { return };
        if rate == 0 {
            return;
        }
        let Some(w) = self.ui() else { return };
        if !w.window().is_visible() || w.window().is_minimized() {
            return;
        }
        if self.viz.analyzer.as_ref().is_none_or(|(r, _)| *r != rate) {
            self.viz.analyzer = Some((rate, Analyzer::new(rate)));
        }
        self.viz.tap.snapshot(&mut self.viz.samples);
        let Some((_, analyzer)) = self.viz.analyzer.as_mut() else { return };
        let bars = mirror(&analyzer.bands(&self.viz.samples));
        for (i, b) in bars.iter().enumerate() {
            // Skip invisible changes so a silent, paused song does not redraw.
            if model.row_data(i).is_some_and(|old| (old - b).abs() > 0.002) {
                model.set_row_data(i, *b);
            }
        }
    }
}
