//! Pure playback sync logic for Listen Along rooms. No Slint or audio device types.
use nk_core::listen::Playback;

/// Drift past this triggers a seek (tunable 2–5 s).
pub const MAX_DRIFT_MS: u64 = 3_000;

/// Stale-restart guard thresholds (same item jumping to < 1 s right after > 5 s).
const STALE_POS_MS: u64 = 1_000;
const STALE_PREV_POS_MS: u64 = 5_000;
const STALE_GAP_MS: u64 = 2_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Local {
    pub item: Option<String>,
    pub position_ms: u64,
    pub playing: bool,
    pub loading: bool,
    pub ended: bool,
    pub paused_by_user: bool,
    /// `(position_ms, ms since it was received)` of the previous sync for the same item.
    pub prev_sync: Option<(u64, u64)>,
    /// Host or co-host: their player is the room's clock, so it only follows song changes and
    /// play/pause, never drift.
    pub leader: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SyncAction {
    Nothing,
    Load { url: String, at_ms: u64, play: bool },
    Seek(u64),
    Play,
    Pause,
    Stop,
}

/// Room position estimated at `elapsed_ms` after receiving `sync`.
pub fn estimate_ms(sync: &Playback, elapsed_ms: u64) -> u64 {
    if sync.playing {
        sync.position_ms.saturating_add(elapsed_ms)
    } else {
        sync.position_ms
    }
}

/// Decide what the player should do given the latest room `sync`, elapsed time since it arrived,
/// and our `local` playback state.
pub fn decide(sync: &Playback, elapsed_ms: u64, local: &Local) -> SyncAction {
    let Some(song) = &sync.song else {
        return SyncAction::Stop;
    };
    let estimate = estimate_ms(sync, elapsed_ms);
    if local.item.as_deref() != Some(song.queue_item_id.as_str()) {
        return SyncAction::Load {
            url: song.audio_url.clone(),
            at_ms: estimate,
            play: sync.playing && (local.leader || !local.paused_by_user),
        };
    }
    if local.leader {
        if local.ended {
            if !sync.playing || (song.duration_ms > 0 && estimate.saturating_add(MAX_DRIFT_MS) >= song.duration_ms) {
                return SyncAction::Nothing;
            }
            return SyncAction::Load { url: song.audio_url.clone(), at_ms: estimate, play: true };
        }
        if !sync.playing {
            return if local.playing { SyncAction::Pause } else { SyncAction::Nothing };
        }
        return if local.playing { SyncAction::Nothing } else { SyncAction::Play };
    }
    if sync.position_ms < STALE_POS_MS {
        if let Some((prev_pos, age_ms)) = local.prev_sync {
            if prev_pos > STALE_PREV_POS_MS && age_ms < STALE_GAP_MS {
                return SyncAction::Nothing;
            }
        }
    }
    if local.ended {
        if !sync.playing || local.paused_by_user {
            return SyncAction::Nothing;
        }
        if song.duration_ms > 0 && estimate.saturating_add(MAX_DRIFT_MS) >= song.duration_ms {
            return SyncAction::Nothing;
        }
        return SyncAction::Load {
            url: song.audio_url.clone(),
            at_ms: estimate,
            play: true,
        };
    }
    if !sync.playing {
        return if local.playing { SyncAction::Pause } else { SyncAction::Nothing };
    }
    if local.paused_by_user {
        return SyncAction::Nothing;
    }
    if local.loading {
        return if !local.playing { SyncAction::Play } else { SyncAction::Nothing };
    }
    if estimate.abs_diff(local.position_ms) > MAX_DRIFT_MS {
        return SyncAction::Seek(estimate);
    }
    if !local.playing {
        return SyncAction::Play;
    }
    SyncAction::Nothing
}

/// Consume the pending seek target once the engine reports the new load is ready.
pub fn on_loaded(pending: &mut Option<u64>) -> Option<u64> {
    pending.take()
}
