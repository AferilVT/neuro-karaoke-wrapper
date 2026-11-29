use nk_core::models::Singer;
use nk_core::singer::classify;

#[test] fn empty_is_neuro() { assert_eq!(classify(""), Singer::Neuro); }
#[test] fn evil_is_evil() { assert_eq!(classify("Evil Neuro"), Singer::Evil); }
#[test] fn multi_performer_is_duet() {
    for s in ["Neuro & Evil", "Neuro and Evil", "Neuro x Vedal", "Neuro feat. Evil",
              "Neuro, Evil", "Neuro; Evil", "Duet"] { assert_eq!(classify(s), Singer::Duet, "{s}"); } }
