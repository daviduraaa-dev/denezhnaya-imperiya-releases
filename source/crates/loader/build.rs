//! Значок и описание exe для Windows, переводы строк загрузчика.

fn main() {
    println!("cargo:rerun-if-changed=../game/icon.ico");
    println!("cargo:rerun-if-env-changed=LOADER_ADDRESS");
    embed_resource::compile("loader.rc", embed_resource::NONE)
        .manifest_required()
        .expect("не собрались значок и описание exe: нужен Windows SDK");
    texts();
}

/// Из общих файлов перевода в загрузчик идут только его строки: он должен остаться маленьким.
fn texts() {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=../lang/po");
    for lang in ["en", "fr", "pt-BR", "es"] {
        let source = std::fs::read_to_string(format!("../lang/po/{lang}.po")).unwrap();
        let source = source.replace("\r\n", "\n");
        let own = source.split("\n\n").filter(|entry| {
            let mut lines = entry.lines();
            lines.any(|line| line.starts_with("#:") && line.contains("crates/loader/"))
        });
        std::fs::write(
            out.join(format!("{lang}.po")),
            own.collect::<Vec<_>>().join("\n\n"),
        )
        .unwrap();
    }
}
