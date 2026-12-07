use nk_logic::viz_gate::runs;

#[test]
fn runs_only_when_on_shown_and_playing() {
    assert!(runs(true, true, true));
    assert!(!runs(false, true, true), "switched off");
    assert!(!runs(true, false, true), "Now Playing not on screen");
    assert!(!runs(true, true, false), "paused or stopped");
}
