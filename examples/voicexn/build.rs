fn main() {
    // Writes target/aarch64-linux-android/<profile>/gradle/voicexn/, the
    // whole Gradle project that scripts/android.sh packages.
    // All files access, to read the shared models folder,
    // /storage/emulated/0/voicexn/models (plan 20261207_01, step 5).
    let mut project = libmorph_build::gradle_project("dev.tmzt.voicexn")
        .label("voicexn")
        .lib_name("voicexn")
        .all_files_access();
    // libmorph asks for it after init once the manifest declares it.
    if std::env::var_os("CARGO_FEATURE_STT_MOSHI_XN").is_some() {
        project = project.permission("android.permission.RECORD_AUDIO");
    }
    project
        .generate()
        .expect("libmorph-build: generating the Gradle project");
}
