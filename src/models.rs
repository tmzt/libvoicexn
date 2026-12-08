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
}
