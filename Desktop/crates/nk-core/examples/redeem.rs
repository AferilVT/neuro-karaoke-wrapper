//! Manual check: `cargo run -q -p nk-core --example redeem -- CODE`.
fn main() {
    let code = std::env::args().nth(1).unwrap_or_default();
    let client = nk_core::api::http::Client::new();
    println!("{:?}", nk_core::api::auth::redeem(&client, &code).map(|t| format!("token ({} chars)", t.len())));
}
