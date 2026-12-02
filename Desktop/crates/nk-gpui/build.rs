fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut parts: Vec<String> = version
        .split(['.', '-'])
        .take(3)
        .map(|p| p.parse::<u16>().unwrap_or(0).to_string())
        .collect();
    parts.resize(3, "0".into());
    let comma = format!("{},{},{},0", parts[0], parts[1], parts[2]);
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir");
    let assets = format!("{manifest_dir}/../nk-app/assets").replace('\\', "/");
    let gpui_manifest = format!("{manifest_dir}/assets/app.manifest").replace('\\', "/");
    let template = std::fs::read_to_string("../nk-app/assets/app.rc").expect("read app.rc");
    let rc = template
        .replace("@ASSETS@/app.manifest", &gpui_manifest)
        .replace("@ASSETS@", &assets)
        .replace("@VERSION_COMMA@", &comma)
        .replace("@VERSION@", &version);
    let out = std::path::Path::new(&std::env::var("OUT_DIR").expect("out dir")).join("app.rc");
    std::fs::write(&out, rc).expect("write app.rc");
    println!("cargo:rerun-if-changed=../nk-app/assets/app.rc");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=../nk-app/assets/neurokaraoke.ico");
    embed_resource::compile(&out, embed_resource::NONE)
        .manifest_required()
        .expect("compile Windows resources");
}
