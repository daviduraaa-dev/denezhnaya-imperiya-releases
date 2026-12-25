//! Значок и описание exe для Windows.

fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    embed_resource::compile("game.rc", embed_resource::NONE)
        .manifest_required()
        .expect("не собрались значок и описание exe: нужен Windows SDK");
}
