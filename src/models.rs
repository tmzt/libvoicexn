//! Where the models are: a built-in manifest of the two models, an
//! ordered list of model roots, and a lookup that takes the first complete
//! copy (docs/design/20261207_01_SHARED_MODELS_FOLDER_PLAN.md, 2.2 to
//! 2.4).
//!
//! A root holds one folder per model, named as the model is
//! (`<root>/stt-1b-en_fr/`). An app tries its roots in the order it adds
//! them: [`ModelRoots::from_env`] (`VOICEXN_MODELS`), its explicit
//! folders, the shared root ([`desktop_shared_root`] or
//! [`android_shared_root`]) and its own data directory. A copy is complete
//! when every file a load needs is there at the manifest's size, and every
//! folder in [`ModelSpec::dirs`] holds at least one `.safetensors`. Hashes
//! are not checked at load.

use std::fmt;
use std::path::{Path, PathBuf};

#[cfg(feature = "stt-moshi-xn")]
use crate::config::SttQuant;

/// One file of a model, relative to the model's folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelFile {
    pub path: &'static str,
    pub size: u64,
    /// Lower-case hex.
    pub sha256: &'static str,
}

/// A model: its folder name, where the fetch scripts get it, and its
/// files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelSpec {
    /// The folder name in a root: `"stt-1b-en_fr"`.
    pub name: &'static str,
    /// Where the fetch script gets it, with its revision.
    pub source: &'static str,
    pub files: &'static [ModelFile],
    /// Folders that must hold at least one `.safetensors`.
    pub dirs: &'static [&'static str],
}

/// Phonon's text-to-speech checkpoint, as `scripts/fetch-model.sh`
/// fetches it.
pub const PHONON_31M_EN: ModelSpec = ModelSpec {
    name: "phonon-31m-en",
    source: "huggingface.co/gradium/phonon-31m-en@92741c5b07d085ff840e26fea8ce43110b87852f, \
             voices from huggingface.co/gradium/phonon-voices@da6c9ec0d47be8df5c87c730a3aa97187f3229c3",
    files: &[
        ModelFile {
            path: "config.json",
            size: 4_634,
            sha256: "b5d0f88353638370d94035b7d73d7d6577c0554d78f8d7ecfd40490aae39ae85",
        },
        ModelFile {
            path: "model.q8.gguf",
            size: 64_512_352,
            sha256: "a7d9aad2cd6dc66473f24a08bc6d2939030ef4d751ef82349361fbef3272dbae",
        },
        ModelFile {
            path: "tokenizer.json",
            size: 277_967,
            sha256: "691a00068fa7b989f2f3e5ae5daa2d1a5bb319f2d5360deafcfb19a8bb6e7936",
        },
        ModelFile {
            path: "default-voice.safetensors",
            size: 256_136,
            sha256: "dc537478eaadc1a5257fcda2e3501ab81e14c111a5d95a5838f350db2afd0f1a",
        },
    ],
    dirs: &["voices"],
};

/// Kyutai's speech-to-text checkpoint, as `scripts/fetch-stt.sh` fetches
/// and converts it; the GGUFs' hashes are those of its pinned xn-moshi.
pub const STT_1B_EN_FR: ModelSpec = ModelSpec {
    name: "stt-1b-en_fr",
    source: "huggingface.co/kyutai/stt-1b-en_fr-candle@095e38f6242006a93c2541149b181988397f5c7c, \
             GGUFs converted with github.com/gradium-ai/xn-moshi@b5366b7ecca93beafb6d1eee396677fb28088e8c",
    files: &[
        ModelFile {
            path: "config.json",
            size: 1_315,
            sha256: "a3f1c6f7a39fca1fb1bbff68eaabc560b8037d2cdc68aa1f489859949a4223de",
        },
        ModelFile {
            path: "tokenizer.model",
            size: 120_378,
            sha256: "cd87dd5d17169151782ac700280ec057e5d658a9afbe238a048ea5ff318cce69",
        },
        ModelFile {
            path: "model.q4k.gguf",
            size: 1_021_730_304,
            sha256: "f904f7cc93e8b7f0536f3b0fd478c7395803c5f9b47f2a46bfcd0d2be88f9d76",
        },
        ModelFile {
            path: "model.q4_0.gguf",
            size: 1_021_730_304,
            sha256: "b5f14daa188ab3cffbee7f68a858d359aad4b47e700e03fdf408e33025d11ca9",
        },
        ModelFile {
            path: "model.q8.gguf",
            size: 1_432_772_096,
            sha256: "548a7dcb5e34baf9ad8eaded31518b2a05e4c04f86cfe78a15cdafcce2ff00d4",
        },
    ],
    dirs: &[],
};

/// Both models, in the order `scripts/models.tsv` lists them.
pub const ALL: [&ModelSpec; 2] = [&PHONON_31M_EN, &STT_1B_EN_FR];

impl ModelSpec {
    /// The manifest's entry for `path`.
    pub fn file(&self, path: &str) -> Option<&ModelFile> {
        self.files.iter().find(|f| f.path == path)
    }

    /// Every file: what a text-to-speech load needs.
    pub fn all_files(&self) -> Vec<&'static str> {
        self.files.iter().map(|f| f.path).collect()
    }

    /// What a speech-to-text load with `quant` needs: every file that is
    /// not a GGUF, and `quant`'s GGUF. Other quantizations may be
    /// missing.
    #[cfg(feature = "stt-moshi-xn")]
    pub fn needed_for(&self, quant: SttQuant) -> Vec<&'static str> {
        self.needed_with(quant.file())
    }

    /// Every file that is not a GGUF, and the GGUF `gguf`.
    pub fn needed_with(&self, gguf: &str) -> Vec<&'static str> {
        self.files
            .iter()
            .map(|f| f.path)
            .filter(|p| !p.ends_with(".gguf") || *p == gguf)
            .collect()
    }

    /// Whether the copy in `dir` is complete for `needed`: each file is
    /// there at the manifest's size, and each of [`dirs`](Self::dirs)
    /// holds a `.safetensors`. The error says what is missing first.
    pub fn complete(&self, dir: &Path, needed: &[&str]) -> Result<(), String> {
        if !dir.is_dir() {
            return Err(format!("no {} folder", self.name));
        }
        for path in needed {
            let Some(file) = self.file(path) else {
                return Err(format!("{path} is not in {}'s manifest", self.name));
            };
            match std::fs::metadata(dir.join(path)) {
                Ok(m) if m.is_file() && m.len() == file.size => {}
                Ok(m) if m.is_file() => {
                    return Err(format!("{path} is {} bytes, not {}", m.len(), file.size));
                }
                Ok(_) => return Err(format!("{path} is not a file")),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Err(format!("{path} missing"));
                }
                Err(e) => return Err(format!("{path}: {e}")),
            }
        }
        for sub in self.dirs {
            let voices = std::fs::read_dir(dir.join(sub))
                .map_err(|e| format!("{sub}/: {e}"))?
                .filter_map(Result::ok)
                .any(|e| e.path().extension().is_some_and(|x| x == "safetensors"));
            if !voices {
                return Err(format!("{sub}/ holds no .safetensors"));
            }
        }
        Ok(())
    }
}

/// What kind of root a copy was found in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RootKind {
    /// `VOICEXN_MODELS`.
    Env,
    /// A folder the app was given, such as a `--models` argument.
    Explicit,
    /// The shared root, read by every app on the machine.
    Shared,
    /// The app's own data directory.
    App,
}

/// The roots to look in, in the order they are tried.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelRoots {
    roots: Vec<(RootKind, PathBuf)>,
}

/// A complete copy, and the kind of root it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The model's folder: `<root>/<name>`.
    pub dir: PathBuf,
    pub kind: RootKind,
}

/// No root held a complete copy: each root tried, and why it was passed
/// over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFound {
    pub name: &'static str,
    pub tried: Vec<(PathBuf, String)>,
}

impl fmt::Display for NotFound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.tried.is_empty() {
            return write!(f, "{}: no model roots to look in", self.name);
        }
        write!(f, "{}: no complete copy", self.name)?;
        for (root, why) in &self.tried {
            write!(f, "; {}: {why}", root.display())?;
        }
        Ok(())
    }
}

impl std::error::Error for NotFound {}

impl ModelRoots {
    /// `VOICEXN_MODELS`, when it is set and not empty, as an
    /// [`Env`](RootKind::Env) root; else no roots.
    pub fn from_env() -> Self {
        Self::from_var(|name| std::env::var(name).ok())
    }

    fn from_var(var: impl Fn(&str) -> Option<String>) -> Self {
        let mut roots = Self::default();
        if let Some(dir) = var("VOICEXN_MODELS").filter(|d| !d.is_empty()) {
            roots.roots.push((RootKind::Env, PathBuf::from(dir)));
        }
        roots
    }

    /// Add a folder the app was given.
    #[must_use]
    pub fn explicit(self, dir: impl Into<PathBuf>) -> Self {
        self.with(RootKind::Explicit, dir)
    }

    /// Add the shared root.
    #[must_use]
    pub fn shared(self, dir: impl Into<PathBuf>) -> Self {
        self.with(RootKind::Shared, dir)
    }

    /// Add the app's own data directory.
    #[must_use]
    pub fn app(self, dir: impl Into<PathBuf>) -> Self {
        self.with(RootKind::App, dir)
    }

    fn with(mut self, kind: RootKind, dir: impl Into<PathBuf>) -> Self {
        self.roots.push((kind, dir.into()));
        self
    }

    /// The roots, in the order they are tried.
    pub fn roots(&self) -> &[(RootKind, PathBuf)] {
        &self.roots
    }

    /// The first root where `spec` is complete for `needed`. Each root
    /// passed over is logged at `info` with its reason. Links are
    /// followed.
    pub fn find(&self, spec: &ModelSpec, needed: &[&str]) -> Result<Found, NotFound> {
        let mut tried = Vec::new();
        for (kind, root) in &self.roots {
            let dir = root.join(spec.name);
            match spec.complete(&dir, needed) {
                Ok(()) => {
                    log::info!("models: {} from {} ({kind:?})", spec.name, dir.display());
                    return Ok(Found { dir, kind: *kind });
                }
                Err(why) => {
                    log::info!("models: {}: {why}", root.display());
                    tried.push((root.clone(), why));
                }
            }
        }
        Err(NotFound {
            name: spec.name,
            tried,
        })
    }
}

/// The desktop's shared root: `~/Library/Application Support/voicexn/models`
/// on macOS, `$XDG_DATA_HOME/voicexn/models` (else
/// `~/.local/share/voicexn/models`) on Linux and the other Unixes, and
/// `%LOCALAPPDATA%\voicexn\models` on Windows. `None` on Android and iOS,
/// whose shared root the app gives ([`android_shared_root`]), and when the
/// variable it needs is not set.
pub fn desktop_shared_root() -> Option<PathBuf> {
    let os = if cfg!(any(target_os = "android", target_os = "ios")) {
        return None;
    } else if cfg!(target_os = "macos") {
        Os::Mac
    } else if cfg!(windows) {
        Os::Windows
    } else {
        Os::Unix
    };
    shared_root_for(os, |name| std::env::var(name).ok())
}

#[derive(Debug, Clone, Copy)]
enum Os {
    Mac,
    Windows,
    Unix,
}

fn shared_root_for(os: Os, var: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = match os {
        Os::Mac => set("HOME")?.join("Library").join("Application Support"),
        Os::Windows => set("LOCALAPPDATA")?,
        Os::Unix => match set("XDG_DATA_HOME") {
            Some(data) => data,
            None => set("HOME")?.join(".local").join("share"),
        },
    };
    Some(base.join("voicexn").join("models"))
}

/// Android's shared root: `voicexn/models` on the primary shared volume,
/// whose path the app gives (`MorphContext::external_storage_dir` with
/// libmorph), usually `/storage/emulated/0/voicexn/models`. Reading it
/// needs All files access (plan 20261207_01, 2.5).
pub fn android_shared_root(external_storage_dir: &Path) -> PathBuf {
    external_storage_dir.join("voicexn").join("models")
}

/// `scripts/models.tsv`, which the shell scripts read: one line per file,
/// `name`, `path`, `size` and `sha256`, and one per folder of voices, with
/// `dir` and `-` in place of the size and hash.
pub fn manifest_tsv() -> String {
    let mut out = String::from(
        "# Written by libvoicexn's tests from src/models.rs; do not edit.\n\
         # name\tpath\tsize\tsha256\n",
    );
    for spec in ALL {
        for f in spec.files {
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\n",
                spec.name, f.path, f.size, f.sha256
            ));
        }
        for d in spec.dirs {
            out.push_str(&format!("{}\t{d}/\tdir\t-\n", spec.name));
        }
    }
    out
}

/// The folder under a root where installs are staged, and where an
/// incomplete copy is moved aside: `<root>/.voicexn/partial`.
pub fn partial_dir(root: &Path) -> PathBuf {
    root.join(".voicexn").join("partial")
}

/// Copy the model in `src` into `root` (plan 20261207_01, 2.6), and give
/// its folder there, `<root>/<name>`.
///
/// 1. When `<root>/<name>` is already complete for `needed`, nothing is
///    copied, and `src` is not read.
/// 2. Otherwise `needed` and [`ModelSpec::dirs`] are copied from `src`,
///    which must be complete, into a folder of their own under
///    [`partial_dir`], and checked there: the sizes, and with `verify`
///    each SHA-256.
/// 3. An incomplete `<root>/<name>` is renamed to
///    `<name>-old-<nanos>` under [`partial_dir`], and left there.
/// 4. The staged folder is renamed to `<root>/<name>`. When another
///    install got there first, its own staged folder is deleted and the
///    winner's folder is given, once it is complete.
///
/// It never deletes a model folder or an `-old-` folder, so an app
/// reading a shared copy never has it taken away. With `verify` and
/// without the `models-verify` feature it refuses, before copying.
pub fn install(
    src: &Path,
    root: &Path,
    spec: &ModelSpec,
    needed: &[&str],
    verify: bool,
) -> Result<PathBuf, String> {
    let target = root.join(spec.name);
    if spec.complete(&target, needed).is_ok() {
        return Ok(target);
    }
    if verify && !cfg!(feature = "models-verify") {
        return Err(NEEDS_FEATURE.to_string());
    }
    spec.complete(src, needed)
        .map_err(|why| format!("{}: {why}", src.display()))?;
    let partial = partial_dir(root);
    std::fs::create_dir_all(&partial).map_err(|e| format!("{}: {e}", partial.display()))?;
    let stage = fresh_dir(&partial, spec.name)?;
    let staged = copy_model(src, &stage, spec, needed).and_then(|()| {
        spec.complete(&stage, needed)?;
        if verify {
            check_hashes(&stage, spec, needed)?;
        }
        Ok(())
    });
    if let Err(why) = staged {
        discard(&stage);
        return Err(why);
    }
    if target.exists() {
        if spec.complete(&target, needed).is_ok() {
            discard(&stage);
            return Ok(target);
        }
        let aside = partial.join(format!("{}-old-{}", spec.name, nanos()));
        std::fs::rename(&target, &aside)
            .map_err(|e| format!("{}: not moved aside: {e}", target.display()))?;
        log::info!(
            "models: an incomplete {} moved to {}",
            spec.name,
            aside.display()
        );
    }
    match std::fs::rename(&stage, &target) {
        Ok(()) => {
            log::info!("models: {} installed in {}", spec.name, target.display());
            Ok(target)
        }
        Err(e) => {
            discard(&stage);
            spec.complete(&target, needed)
                .map(|()| target.clone())
                .map_err(|why| format!("{}: {e}; and {why}", target.display()))
        }
    }
}

const NEEDS_FEATURE: &str = "verify needs libvoicexn's models-verify feature";

/// Check the SHA-256 of each file in `needed` in `dir` against the
/// manifest (plan 20261207_01, 2.6 item 3). Sizes are checked first.
#[cfg(feature = "models-verify")]
pub fn verify(dir: &Path, spec: &ModelSpec, needed: &[&str]) -> Result<(), String> {
    spec.complete(dir, needed)?;
    check_hashes(dir, spec, needed)
}

/// Move a copy found in an app's own folder into the shared root (plan
/// 20261207_01, 2.9), and give the shared folder, `<shared_root>/<name>`.
///
/// 1. When the shared root already holds a copy complete for `needed`
///    whose SHA-256 match the manifest, nothing is copied.
/// 2. Otherwise [`install`] copies `needed` and [`ModelSpec::dirs`] there,
///    checking each SHA-256.
/// 3. Then the files moved are deleted from the app's folder, `found.dir`:
///    `needed` and each of [`ModelSpec::dirs`]. Any other file there, such
///    as another quantization, is left, and the folder is removed only
///    when nothing is left in it.
///
/// Only a [`RootKind::App`] copy is moved. On any failure the app's copy is
/// kept and the error is returned. A shared copy that is complete but
/// whose hashes don't match is left alone, and so is the app's.
#[cfg(feature = "models-verify")]
pub fn migrate(
    found: &Found,
    shared_root: &Path,
    spec: &ModelSpec,
    needed: &[&str],
) -> Result<PathBuf, String> {
    if found.kind != RootKind::App {
        return Err(format!(
            "{}: a {:?} copy is not the app's own; only App copies are moved",
            found.dir.display(),
            found.kind
        ));
    }
    let target = shared_root.join(spec.name);
    if spec.complete(&target, needed).is_ok() {
        verify(&target, spec, needed).map_err(|why| format!("{}: {why}", target.display()))?;
        log::info!("models: {} is already in {}", spec.name, target.display());
    } else {
        install(&found.dir, shared_root, spec, needed, true)?;
    }
    let not_deleted = |p: &Path, e: std::io::Error| format!("{}: not deleted: {e}", p.display());
    for path in needed {
        let p = found.dir.join(path);
        std::fs::remove_file(&p).map_err(|e| not_deleted(&p, e))?;
    }
    for sub in spec.dirs {
        let p = found.dir.join(sub);
        std::fs::remove_dir_all(&p).map_err(|e| not_deleted(&p, e))?;
    }
    // Only when empty: other files there are not the library's to delete.
    if std::fs::remove_dir(&found.dir).is_err() {
        log::info!(
            "models: {} keeps files the migration did not need",
            found.dir.display()
        );
    }
    log::info!(
        "models: {} moved from {} to {}",
        spec.name,
        found.dir.display(),
        target.display()
    );
    Ok(target)
}

#[cfg(feature = "models-verify")]
fn check_hashes(dir: &Path, spec: &ModelSpec, needed: &[&str]) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    for path in needed {
        let Some(file) = spec.file(path) else {
            return Err(format!("{path} is not in {}'s manifest", spec.name));
        };
        let mut f = std::fs::File::open(dir.join(path)).map_err(|e| format!("{path}: {e}"))?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf).map_err(|e| format!("{path}: {e}"))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let hex: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if hex != file.sha256 {
            return Err(format!("{path}'s SHA-256 is {hex}, not {}", file.sha256));
        }
    }
    Ok(())
}

#[cfg(not(feature = "models-verify"))]
fn check_hashes(_: &Path, _: &ModelSpec, _: &[&str]) -> Result<(), String> {
    Err(NEEDS_FEATURE.to_string())
}

/// Copy `needed`, and every file in each of `spec.dirs`, from `src` into
/// `stage`.
fn copy_model(src: &Path, stage: &Path, spec: &ModelSpec, needed: &[&str]) -> Result<(), String> {
    let copy = |from: &Path, to: &Path| {
        std::fs::copy(from, to)
            .map(|_| ())
            .map_err(|e| format!("{}: {e}", from.display()))
    };
    for path in needed {
        copy(&src.join(path), &stage.join(path))?;
    }
    for sub in spec.dirs {
        let to = stage.join(sub);
        std::fs::create_dir_all(&to).map_err(|e| format!("{}: {e}", to.display()))?;
        let entries = std::fs::read_dir(src.join(sub)).map_err(|e| format!("{sub}/: {e}"))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("{sub}/: {e}"))?;
            if entry.path().is_file() {
                copy(&entry.path(), &to.join(entry.file_name()))?;
            }
        }
    }
    Ok(())
}

/// A new, empty folder `<name>-<pid>-<nanos>` under `partial`.
fn fresh_dir(partial: &Path, name: &str) -> Result<PathBuf, String> {
    let pid = std::process::id();
    let mut n = nanos();
    loop {
        let dir = partial.join(format!("{name}-{pid}-{n}"));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
    }
}

/// Delete an install's own staged folder; a failure is only logged.
fn discard(stage: &Path) {
    if let Err(e) = std::fs::remove_dir_all(stage) {
        log::warn!("models: {} not removed: {e}", stage.display());
    }
}

fn nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy of `spec` in `root` with `files` at their sizes (sparse),
    /// and a voice in each of its `dirs`.
    fn lay_out(root: &Path, spec: &ModelSpec, files: &[&str]) -> PathBuf {
        let dir = root.join(spec.name);
        std::fs::create_dir_all(&dir).unwrap();
        for path in files {
            let f = std::fs::File::create(dir.join(path)).unwrap();
            f.set_len(spec.file(path).unwrap().size).unwrap();
        }
        for sub in spec.dirs {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
            std::fs::write(dir.join(sub).join("Alfie.safetensors"), "v").unwrap();
        }
        dir
    }

    #[test]
    fn the_first_complete_root_is_taken() {
        let t = tempfile::tempdir().unwrap();
        let (env, shared, app) = (
            t.path().join("env"),
            t.path().join("shared"),
            t.path().join("app"),
        );
        let needed = STT_1B_EN_FR.needed_with("model.q4k.gguf");
        lay_out(&shared, &STT_1B_EN_FR, &needed);
        lay_out(&app, &STT_1B_EN_FR, &needed);
        let roots =
            ModelRoots::from_var(|n| (n == "VOICEXN_MODELS").then(|| env.display().to_string()))
                .shared(&shared)
                .app(&app);
        assert_eq!(
            roots.roots().iter().map(|(k, _)| *k).collect::<Vec<_>>(),
            [RootKind::Env, RootKind::Shared, RootKind::App]
        );
        let found = roots.find(&STT_1B_EN_FR, &needed).unwrap();
        assert_eq!(
            found,
            Found {
                dir: shared.join("stt-1b-en_fr"),
                kind: RootKind::Shared
            }
        );
    }

    #[test]
    fn an_incomplete_root_is_passed_over_with_its_reason() {
        let t = tempfile::tempdir().unwrap();
        let (shared, app) = (t.path().join("shared"), t.path().join("app"));
        let needed = STT_1B_EN_FR.needed_with("model.q4k.gguf");
        lay_out(&shared, &STT_1B_EN_FR, &["config.json", "tokenizer.model"]);
        lay_out(&app, &STT_1B_EN_FR, &needed);
        let roots = ModelRoots::default().shared(&shared).app(&app);
        let found = roots.find(&STT_1B_EN_FR, &needed).unwrap();
        assert_eq!(found.kind, RootKind::App);

        let none = ModelRoots::default()
            .shared(&shared)
            .find(&STT_1B_EN_FR, &needed)
            .unwrap_err();
        assert_eq!(
            none.tried,
            [(shared.clone(), "model.q4k.gguf missing".to_string())]
        );
        assert!(
            none.to_string().contains("model.q4k.gguf missing"),
            "{none}"
        );
    }

    #[test]
    fn a_short_file_is_incomplete() {
        let t = tempfile::tempdir().unwrap();
        let dir = lay_out(
            t.path(),
            &STT_1B_EN_FR,
            &STT_1B_EN_FR.needed_with("model.q4k.gguf"),
        );
        std::fs::File::create(dir.join("config.json"))
            .unwrap()
            .set_len(10)
            .unwrap();
        let why = STT_1B_EN_FR
            .complete(&dir, &STT_1B_EN_FR.needed_with("model.q4k.gguf"))
            .unwrap_err();
        assert_eq!(why, "config.json is 10 bytes, not 1315");
    }

    #[cfg(feature = "stt-moshi-xn")]
    #[test]
    fn needed_for_is_the_quantization_s_file() {
        assert_eq!(
            STT_1B_EN_FR.needed_for(SttQuant::Q4k),
            ["config.json", "tokenizer.model", "model.q4k.gguf"]
        );
    }

    #[test]
    fn another_quantization_may_be_missing() {
        let t = tempfile::tempdir().unwrap();
        let needed = STT_1B_EN_FR.needed_with("model.q8.gguf");
        assert_eq!(needed, ["config.json", "tokenizer.model", "model.q8.gguf"]);
        let dir = lay_out(t.path(), &STT_1B_EN_FR, &needed);
        assert_eq!(STT_1B_EN_FR.complete(&dir, &needed), Ok(()));
        assert_eq!(
            STT_1B_EN_FR.complete(&dir, &STT_1B_EN_FR.needed_with("model.q4k.gguf")),
            Err("model.q4k.gguf missing".to_string())
        );
    }

    #[test]
    fn empty_voices_are_incomplete() {
        let t = tempfile::tempdir().unwrap();
        let all = PHONON_31M_EN.all_files();
        let dir = lay_out(t.path(), &PHONON_31M_EN, &all);
        assert_eq!(PHONON_31M_EN.complete(&dir, &all), Ok(()));
        std::fs::remove_file(dir.join("voices").join("Alfie.safetensors")).unwrap();
        std::fs::write(dir.join("voices").join("README"), "x").unwrap();
        assert_eq!(
            PHONON_31M_EN.complete(&dir, &all),
            Err("voices/ holds no .safetensors".to_string())
        );
    }

    #[test]
    fn a_file_not_in_the_manifest_is_refused() {
        let t = tempfile::tempdir().unwrap();
        let dir = lay_out(t.path(), &PHONON_31M_EN, &[]);
        assert_eq!(
            PHONON_31M_EN.complete(&dir, &["mimi.safetensors"]),
            Err("mimi.safetensors is not in phonon-31m-en's manifest".to_string())
        );
    }

    #[test]
    fn no_roots_and_an_empty_variable() {
        let roots = ModelRoots::from_var(|_| Some(String::new()));
        assert!(roots.roots().is_empty());
        let none = roots.find(&PHONON_31M_EN, &[]).unwrap_err();
        assert_eq!(none.to_string(), "phonon-31m-en: no model roots to look in");
    }

    #[test]
    fn the_shared_root_on_each_desktop() {
        let vars = |pairs: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| v.to_string())
            }
        };
        assert_eq!(
            shared_root_for(Os::Mac, vars(&[("HOME", "/Users/u")])),
            Some(PathBuf::from(
                "/Users/u/Library/Application Support/voicexn/models"
            ))
        );
        assert_eq!(
            shared_root_for(Os::Unix, vars(&[("HOME", "/home/u")])),
            Some(PathBuf::from("/home/u/.local/share/voicexn/models"))
        );
        assert_eq!(
            shared_root_for(
                Os::Unix,
                vars(&[("HOME", "/home/u"), ("XDG_DATA_HOME", "/data")])
            ),
            Some(PathBuf::from("/data/voicexn/models"))
        );
        assert_eq!(
            shared_root_for(
                Os::Windows,
                vars(&[("LOCALAPPDATA", "C:/Users/u/AppData/Local")])
            ),
            Some(
                PathBuf::from("C:/Users/u/AppData/Local")
                    .join("voicexn")
                    .join("models")
            )
        );
        assert_eq!(shared_root_for(Os::Mac, vars(&[])), None);
        assert_eq!(shared_root_for(Os::Windows, vars(&[("HOME", "/x")])), None);
    }

    #[test]
    fn the_shared_root_on_android() {
        assert_eq!(
            android_shared_root(Path::new("/storage/emulated/0")),
            PathBuf::from("/storage/emulated/0/voicexn/models")
        );
    }

    #[test]
    fn links_are_followed() {
        let t = tempfile::tempdir().unwrap();
        let kept = t.path().join("kept");
        let needed = PHONON_31M_EN.all_files();
        lay_out(&kept, &PHONON_31M_EN, &needed);
        let shared = t.path().join("shared");
        std::fs::create_dir_all(&shared).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(kept.join("phonon-31m-en"), shared.join("phonon-31m-en"))
                .unwrap();
            let found = ModelRoots::default()
                .shared(&shared)
                .find(&PHONON_31M_EN, &needed);
            assert_eq!(found.unwrap().dir, shared.join("phonon-31m-en"));
        }
    }

    /// `scripts/models.tsv` is the manifest the scripts read. When it
    /// differs from the constants, this writes it and fails, so the new
    /// file is seen and committed.
    #[test]
    fn models_tsv_matches_the_manifest() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("scripts")
            .join("models.tsv");
        let want = manifest_tsv();
        let have = std::fs::read_to_string(&path).unwrap_or_default();
        if have != want {
            std::fs::write(&path, &want).unwrap();
            panic!(
                "{} was out of date and has been written; commit it",
                path.display()
            );
        }
    }

    /// A small model with real contents, for installs: "hello" and
    /// "world!", and a voice.
    const SMALL: ModelSpec = ModelSpec {
        name: "small",
        source: "the tests",
        files: &[
            ModelFile {
                path: "a.txt",
                size: 5,
                sha256: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
            },
            ModelFile {
                path: "b.txt",
                size: 6,
                sha256: "711e9609339e92b03ddc0a211827dba421f38f9ed8b9d806e1ffdd8c15ffa03d",
            },
        ],
        dirs: &["voices"],
    };
    const BOTH: [&str; 2] = ["a.txt", "b.txt"];

    fn small_source(root: &Path) -> PathBuf {
        let dir = root.join("src").join("small");
        std::fs::create_dir_all(dir.join("voices")).unwrap();
        std::fs::write(dir.join("a.txt"), "hello").unwrap();
        std::fs::write(dir.join("b.txt"), "world!").unwrap();
        std::fs::write(dir.join("voices").join("Alfie.safetensors"), "v").unwrap();
        dir
    }

    /// The folders left under `<root>/.voicexn/partial`.
    fn left(root: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(partial_dir(root))
            .map(|d| {
                d.filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn an_install_into_an_empty_root() {
        let t = tempfile::tempdir().unwrap();
        let src = small_source(t.path());
        let root = t.path().join("shared");
        let dir = install(&src, &root, &SMALL, &BOTH, false).unwrap();
        assert_eq!(dir, root.join("small"));
        assert_eq!(SMALL.complete(&dir, &BOTH), Ok(()));
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "hello");
        assert!(dir.join("voices").join("Alfie.safetensors").is_file());
        assert!(left(&root).is_empty(), "{:?}", left(&root));
    }

    #[test]
    fn an_install_into_a_complete_root_copies_nothing() {
        let t = tempfile::tempdir().unwrap();
        let src = small_source(t.path());
        let root = t.path().join("shared");
        install(&src, &root, &SMALL, &BOTH, false).unwrap();
        // The source is gone: it is not read the second time.
        std::fs::remove_dir_all(&src).unwrap();
        assert_eq!(
            install(&src, &root, &SMALL, &BOTH, false),
            Ok(root.join("small"))
        );
    }

    #[test]
    fn an_incomplete_folder_is_moved_aside() {
        let t = tempfile::tempdir().unwrap();
        let src = small_source(t.path());
        let root = t.path().join("shared");
        std::fs::create_dir_all(root.join("small")).unwrap();
        std::fs::write(root.join("small").join("a.txt"), "hel").unwrap();
        let dir = install(&src, &root, &SMALL, &BOTH, false).unwrap();
        assert_eq!(SMALL.complete(&dir, &BOTH), Ok(()));
        let old = left(&root);
        assert_eq!(old.len(), 1, "{old:?}");
        assert!(old[0].starts_with("small-old-"), "{old:?}");
        let kept = partial_dir(&root).join(&old[0]).join("a.txt");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), "hel");
    }

    #[test]
    fn an_incomplete_source_is_refused() {
        let t = tempfile::tempdir().unwrap();
        let src = small_source(t.path());
        std::fs::remove_file(src.join("b.txt")).unwrap();
        let root = t.path().join("shared");
        let why = install(&src, &root, &SMALL, &BOTH, false).unwrap_err();
        assert!(why.ends_with("b.txt missing"), "{why}");
        assert!(!root.join("small").exists());
    }

    #[test]
    fn two_installs_at_once_leave_one_folder() {
        for _ in 0..20 {
            let t = tempfile::tempdir().unwrap();
            let src = small_source(t.path());
            let root = t.path().join("shared");
            let results: Vec<_> = std::thread::scope(|s| {
                let a = s.spawn(|| install(&src, &root, &SMALL, &BOTH, false));
                let b = s.spawn(|| install(&src, &root, &SMALL, &BOTH, false));
                vec![a.join().unwrap(), b.join().unwrap()]
            });
            for r in &results {
                assert_eq!(r.as_deref(), Ok(root.join("small").as_path()));
            }
            assert_eq!(SMALL.complete(&root.join("small"), &BOTH), Ok(()));
            assert!(left(&root).is_empty(), "{:?}", left(&root));
        }
    }

    #[cfg(not(feature = "models-verify"))]
    #[test]
    fn verify_needs_the_feature() {
        let t = tempfile::tempdir().unwrap();
        let src = small_source(t.path());
        let root = t.path().join("shared");
        assert_eq!(
            install(&src, &root, &SMALL, &BOTH, true),
            Err(NEEDS_FEATURE.to_string())
        );
        assert!(!root.exists());
    }

    #[cfg(feature = "models-verify")]
    #[test]
    fn verify_fails_on_one_changed_byte() {
        let t = tempfile::tempdir().unwrap();
        let src = small_source(t.path());
        assert_eq!(verify(&src, &SMALL, &BOTH), Ok(()));
        std::fs::write(src.join("a.txt"), "hellp").unwrap();
        let why = verify(&src, &SMALL, &BOTH).unwrap_err();
        assert!(why.starts_with("a.txt's SHA-256 is "), "{why}");

        let root = t.path().join("shared");
        let why = install(&src, &root, &SMALL, &BOTH, true).unwrap_err();
        assert!(why.starts_with("a.txt's SHA-256 is "), "{why}");
        assert!(!root.join("small").exists());
        assert!(left(&root).is_empty(), "{:?}", left(&root));
        std::fs::write(src.join("a.txt"), "hello").unwrap();
        assert_eq!(
            install(&src, &root, &SMALL, &BOTH, true),
            Ok(root.join("small"))
        );
    }

    #[cfg(feature = "models-verify")]
    fn app_copy(dir: PathBuf) -> Found {
        Found {
            dir,
            kind: RootKind::App,
        }
    }

    #[cfg(feature = "models-verify")]
    #[test]
    fn a_migrated_copy_moves_and_its_folder_is_gone() {
        let t = tempfile::tempdir().unwrap();
        let src = small_source(t.path());
        // A file the manifest doesn't need, as an unused quantization.
        std::fs::write(src.join("unused.gguf"), "spare").unwrap();
        let root = t.path().join("shared");
        let dir = migrate(&app_copy(src.clone()), &root, &SMALL, &["a.txt"]).unwrap();
        assert_eq!(dir, root.join("small"));
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "hello");
        assert!(!dir.join("b.txt").exists(), "only what is needed is copied");
        assert!(!dir.join("unused.gguf").exists());
        assert!(dir.join("voices").join("Alfie.safetensors").is_file());
        assert!(!src.join("a.txt").exists(), "the moved file is deleted");
        assert!(!src.join("voices").exists());
        assert!(src.join("b.txt").is_file(), "files not moved stay");
        assert!(src.join("unused.gguf").is_file());
        assert!(left(&root).is_empty(), "{:?}", left(&root));
    }

    #[cfg(feature = "models-verify")]
    #[test]
    fn an_emptied_app_folder_is_removed() {
        let t = tempfile::tempdir().unwrap();
        let src = small_source(t.path());
        let root = t.path().join("shared");
        migrate(&app_copy(src.clone()), &root, &SMALL, &BOTH).unwrap();
        assert!(!src.exists());
    }

    #[cfg(feature = "models-verify")]
    #[test]
    fn a_complete_shared_copy_is_kept_and_the_app_s_copy_deleted() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("shared");
        let first = small_source(t.path());
        install(&first, &root, &SMALL, &BOTH, true).unwrap();
        let shared = std::fs::metadata(root.join("small").join("a.txt"))
            .unwrap()
            .modified()
            .unwrap();
        let src = small_source(t.path());
        assert_eq!(
            migrate(&app_copy(src.clone()), &root, &SMALL, &BOTH),
            Ok(root.join("small"))
        );
        assert!(!src.exists());
        let after = std::fs::metadata(root.join("small").join("a.txt"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(shared, after, "the shared copy is not rewritten");
    }

    #[cfg(feature = "models-verify")]
    #[test]
    fn a_bad_hash_keeps_the_app_s_copy() {
        let t = tempfile::tempdir().unwrap();
        let src = small_source(t.path());
        std::fs::write(src.join("a.txt"), "hellp").unwrap();
        let root = t.path().join("shared");
        let why = migrate(&app_copy(src.clone()), &root, &SMALL, &BOTH).unwrap_err();
        assert!(why.starts_with("a.txt's SHA-256 is "), "{why}");
        assert!(src.join("a.txt").is_file(), "the app's copy is kept");
        assert!(!root.join("small").exists());

        // A complete shared copy whose hashes are wrong: both are kept.
        let src = small_source(t.path());
        std::fs::create_dir_all(root.join("small").join("voices")).unwrap();
        std::fs::write(
            root.join("small").join("voices").join("Alfie.safetensors"),
            "v",
        )
        .unwrap();
        std::fs::write(root.join("small").join("a.txt"), "hellp").unwrap();
        std::fs::write(root.join("small").join("b.txt"), "world!").unwrap();
        let why = migrate(&app_copy(src.clone()), &root, &SMALL, &BOTH).unwrap_err();
        assert!(why.contains("a.txt's SHA-256 is "), "{why}");
        assert!(src.join("a.txt").is_file());
        assert_eq!(
            std::fs::read_to_string(root.join("small").join("a.txt")).unwrap(),
            "hellp"
        );
    }

    #[cfg(feature = "models-verify")]
    #[test]
    fn a_shared_copy_is_not_migrated() {
        let t = tempfile::tempdir().unwrap();
        let src = small_source(t.path());
        let found = Found {
            dir: src.clone(),
            kind: RootKind::Shared,
        };
        let why = migrate(&found, &t.path().join("shared"), &SMALL, &BOTH).unwrap_err();
        assert!(why.contains("only App copies are moved"), "{why}");
        assert!(src.join("a.txt").is_file());
    }

    /// This machine's desktop shared root, as `scripts/link-shared.sh`
    /// leaves it, holds a complete copy of each model with every file:
    /// `cargo test -- --ignored --nocapture the_desktop_shared_root_is_complete`.
    #[test]
    #[ignore = "reads this machine's shared models folder"]
    fn the_desktop_shared_root_is_complete() {
        let shared = desktop_shared_root().expect("a desktop shared root");
        let roots = ModelRoots::default().shared(&shared);
        for spec in ALL {
            let found = roots.find(spec, &spec.all_files()).unwrap();
            assert_eq!(found.kind, RootKind::Shared);
            println!("{}: complete in {}", spec.name, found.dir.display());
        }
    }

    /// The real models in `$VOICEXN_MODELS`, hashed and timed: `cargo test
    /// --release --features models-verify -- --ignored --nocapture
    /// verify_the_real_models`.
    #[cfg(feature = "models-verify")]
    #[test]
    #[ignore = "reads the real models in VOICEXN_MODELS"]
    fn verify_the_real_models() {
        let root = PathBuf::from(std::env::var("VOICEXN_MODELS").expect("VOICEXN_MODELS"));
        for spec in ALL {
            let needed = spec.all_files();
            let bytes: u64 = spec.files.iter().map(|f| f.size).sum();
            let start = std::time::Instant::now();
            verify(&root.join(spec.name), spec, &needed).unwrap();
            let secs = start.elapsed().as_secs_f64();
            println!(
                "{}: {} bytes in {secs:.2} s, {:.0} MB/s",
                spec.name,
                bytes,
                bytes as f64 / secs / 1e6
            );
        }
    }
}
