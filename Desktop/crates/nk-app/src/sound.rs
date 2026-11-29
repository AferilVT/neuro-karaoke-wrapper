//! Sound panel: crossfade length and the equalizer. EQ edits reach the engine while the slider
//! moves; settings are written when a control is released.
use crate::app::App;
use nk_audio::dsp::PRESETS;
use nk_audio::effects::EffectParams;
use nk_core::settings::{MAX_CROSSFADE_SECS, MAX_EQ_DB};
use slint::{Model, ModelRc, SharedString, VecModel};
use std::rc::Rc;

impl App {
    /// Push the persisted sound settings to the panel and the engine (startup).
    pub fn sound_init(&mut self) {
        let gains = Rc::new(VecModel::from(self.settings.eq_gains.to_vec()));
        self.eq_model = Some(gains.clone());
        if let Some(w) = self.ui() {
            w.set_crossfade_secs(self.settings.crossfade_secs as i32);
            w.set_eq_enabled(self.settings.eq_enabled);
            w.set_eq_gains(ModelRc::from(gains));
            let names: Vec<SharedString> = PRESETS.iter().map(|(n, _)| (*n).into()).collect();
            w.set_eq_presets(ModelRc::new(VecModel::from(names)));
        }
        self.sound_apply_eq();
        self.fx_render();
        self.engine.set_effects(self.fx_params());
    }

    /// The effects as saved in settings.
    fn fx_params(&self) -> EffectParams {
        let s = &self.settings;
        EffectParams { bass: s.fx_bass, speed: s.fx_speed, pitch: s.fx_pitch, reverb: s.fx_reverb }.clamped()
    }

    fn store_fx(&mut self, p: EffectParams) {
        let s = &mut self.settings;
        (s.fx_bass, s.fx_speed, s.fx_pitch, s.fx_reverb) = (p.bass, p.speed, p.pitch, p.reverb);
        self.engine.set_effects(p);
        self.fx_render();
    }

    fn fx_render(&self) {
        let p = self.fx_params();
        if let Some(w) = self.ui() {
            w.set_fx_bass(p.bass);
            w.set_fx_speed(p.speed);
            w.set_fx_pitch(p.pitch);
            w.set_fx_reverb(p.reverb);
        }
    }

    /// While dragging (0 bass, 1 speed, 2 pitch, 3 reverb): live, saved on release.
    pub fn set_fx(&mut self, which: i32, value: f32) {
        let mut p = self.fx_params();
        match which {
            0 => p.bass = value,
            1 => p.speed = value,
            2 => p.pitch = if value.is_finite() { value.round() as i32 } else { 0 },
            3 => p.reverb = value,
            _ => return,
        }
        self.store_fx(p.clamped());
    }

    pub fn reset_fx(&mut self) {
        self.store_fx(EffectParams::default());
        self.save_settings();
    }

    fn sound_apply_eq(&self) {
        let s = &self.settings;
        self.engine.set_eq(s.eq_enabled.then_some(s.eq_gains));
    }

    /// Crossfade length in ms (0 = off).
    pub(crate) fn crossfade_ms(&self) -> u64 {
        self.settings.crossfade_secs as u64 * 1000
    }

    pub fn set_crossfade(&mut self, secs: i32) {
        self.settings.crossfade_secs = secs.clamp(0, MAX_CROSSFADE_SECS as i32) as u8;
        if let Some(w) = self.ui() {
            w.set_crossfade_secs(self.settings.crossfade_secs as i32);
        }
    }

    pub fn sound_save(&self) {
        self.save_settings();
        self.settings_render();
    }

    pub fn set_eq_enabled(&mut self, on: bool) {
        self.settings.eq_enabled = on;
        if let Some(w) = self.ui() {
            w.set_eq_enabled(on);
        }
        self.sound_apply_eq();
        self.save_settings();
        self.settings_render();
    }

    /// While dragging: live, not saved.
    pub fn set_eq_gain(&mut self, band: i32, db: f32) {
        let Ok(band) = usize::try_from(band) else { return };
        if band >= self.settings.eq_gains.len() {
            return;
        }
        let db = if db.is_finite() { db.clamp(-MAX_EQ_DB, MAX_EQ_DB) } else { 0.0 };
        self.settings.eq_gains[band] = db;
        if let Some(m) = &self.eq_model {
            if m.row_count() > band {
                m.set_row_data(band, db);
            }
        }
        self.sound_apply_eq();
    }

    /// A preset sets every band and turns the equalizer on.
    pub fn apply_preset(&mut self, index: i32) {
        let Some((_, gains)) = usize::try_from(index).ok().and_then(|i| PRESETS.get(i)) else { return };
        self.set_all_gains(*gains);
        self.set_eq_enabled(true);
    }

    pub fn reset_eq(&mut self) {
        self.set_all_gains([0.0; 10]);
        self.sound_apply_eq();
        self.save_settings();
    }

    fn set_all_gains(&mut self, gains: [f32; 10]) {
        self.settings.eq_gains = gains;
        if let Some(m) = &self.eq_model {
            for (i, g) in gains.iter().enumerate().take(m.row_count()) {
                m.set_row_data(i, *g);
            }
        }
    }
}
