fn main() {
    // `sqlx::migrate!` embeds the files, so rebuild when one is added or edited.
    println!("cargo:rerun-if-changed=migrations");
}
