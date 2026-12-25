//! Значок и описание exe для Windows.

fn main() {
    println!("cargo:rerun-if-changed=../game/icon.ico");
    println!("cargo:rerun-if-env-changed=LOADER_ADDRESS");
    embed_resource::compile("loader.rc", embed_resource::NONE)
        .manifest_required()
        .expect("не собрались значок и описание exe: нужен Windows SDK");
}
