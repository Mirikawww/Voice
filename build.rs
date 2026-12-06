fn main() {
    println!("cargo:rerun-if-changed=tinglu.rc");
    println!("cargo:rerun-if-changed=Tinglu/tinglu.ico");
    embed_resource::compile_for("tinglu.rc", &["Voice"], embed_resource::NONE)
        .manifest_required()
        .expect("embed the Voice executable icon");
}
