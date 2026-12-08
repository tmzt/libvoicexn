---
title: A shared models folder, so every app using libvoicexn on a machine or a phone loads one copy of the voice models
date: 2026-12-07
status: In implementation
covers:
  - "A `models` module: a built-in manifest of the two models (their
    files, sizes and SHA-256), an ordered list of model roots, and a
    lookup that takes the first complete copy"
  - "The shared root on each platform: under the user's application
    data folder on the desktop, and `voicexn/models` on Android's primary
    shared storage (the internal \"sdcard\", `/storage/emulated/0`)"
  - "How an Android app reads the shared root (All files access, through
    libmorph's existing `mobile-all-files-access`), and what happens
    without it"
  - "Installing a model into a shared root without breaking a copy
    another app is reading: staged, checked, renamed into place, never
    deleted by the library"
  - "The scripts that fill the shared root: `push-shared.sh` over adb,
    and `link-shared.sh` on the desktop"
  - "`SttConfig::in_roots` and `TtsConfig::in_roots`, and why a shared
    root never supplies `vocab.txt`"
sources:
  - "The owner, 2026-12-07: \"plan to add support in libvoicexn for a
    shared models folder, and support a shared voicexn models cache on
    desktop and mobile (might need a shared_storage base location
    accessible from multiple apps, such as internal sdcard). research
    before writing the plan\""
  - "libvoicexn 0.4.0 today: `SttConfig::for_platform(model_dir)` and
    `TtsConfig::for_platform(model_dir)` take one folder; `vocab.txt` is
    found in the working directory or next to the model folder
    (`src/config.rs`); `Stt::load` opens `model_dir/<quant file>`
    (`src/stt.rs`)"
  - "The push scripts (`scripts/push-model.sh`, `scripts/push-stt.sh`):
    each app gets its own copy in its data directory through `run-as`,
    about 1.1 GB per app (`model.q4k.gguf` alone is 1 021 730 304 bytes)"
  - "The apps: the voicexn example and each app built on libvoicexn pick
    `<data dir>/<model>` on Android and `models/<model>` (relative to
    the working directory) on the desktop. A desktop app opened from
    the Finder has `/` as its working directory, so it finds no models"
  - "This Mac: `models/phonon-31m-en` and `models/stt-1b-en_fr` in this
    repository are links into a folder of models shared by hand"
  - "libmobile `docs/design/20261119_01_ALL_FILES_ACCESS_PLAN.md` (In
    implementation, released in 0.5.3) and libmorph's wrapper
    (`MorphContext::all_files_access`,
    `open_all_files_access_settings` and `external_storage_dir`,
    feature `mobile-all-files-access`; the build script declares the
    permission with `gradle_project(id).all_files_access()`)"
  - "Android's developer documentation, read 2026-12-07: \"Manage all
    files on a storage device\"
    (developer.android.com/training/data-storage/manage-all-files): with
    `MANAGE_EXTERNAL_STORAGE`, an app reads and writes non-media files
    across shared storage by path, but not other apps' `Android/data/`
    folders; Google Play reviews apps that ask for it. \"Access shared
    datasets\"
    (developer.android.com/training/data-storage/shared/datasets):
    `BlobStoreManager`, API 30, blobs named by SHA-256 with
    `allowSameSignatureAccess`, leases, and reads through a
    `ParcelFileDescriptor`"
related:
  - docs/design/20261029_01_SESSION_PLAN.md
  - docs/design/20261022_06_MIMI_ENCODER_ONLY_PLAN.md
---

# A shared models folder

## 1. What it is

Every app that uses libvoicexn has its own copy of the models today. On a
phone that's about 1.1 GB per app, pushed separately with `run-as`.
Each push copies the files twice: once to a staging folder, then into the
app. On the desktop, each app reads `models/` relative to its working
directory. An app opened from the Finder therefore finds nothing.

This plan gives each machine one shared folder of models that every
app reads. Each app looks first in its explicit locations, then in the
shared folder, then in its own data directory. It takes the first
complete copy. A complete copy is one with every file the app needs, at
the sizes the built-in manifest gives.

The library downloads nothing. Two scripts fill the shared folder: one
over adb, one on the desktop. An app may also copy its own models into
it with `models::install`.

### Not in this plan

- Downloading in the app. The fetch scripts stay as they are.
- `BlobStoreManager` (open question 3).
- Secondary volumes (SD cards, USB drives).
- What each app shows in its settings. Section 5 says what an app needs
  to do. Each app's own plan decides how it looks.

## 2. Decisions

### 2.1 The layout of a root

1. A root is a folder holding one folder per model, named as today:
   `<root>/phonon-31m-en/` and `<root>/stt-1b-en_fr/`. So the folder of
   models already shared by hand on this Mac can be a root as it is.
2. `<root>/.voicexn/partial/` is where installs are staged (2.6). Nothing
   else is written to a root by the library.
3. On Android, the scripts also write an empty `voicexn/.nomedia`, so
   the media scanner skips the folder.

### 2.2 The built-in manifest

1. `libvoicexn::models` holds one `ModelSpec` per model, built into the
   library:

   ```rust
   pub struct ModelFile {
       /// Relative to the model's folder.
       pub path: &'static str,
       pub size: u64,
       /// Lower-case hex.
       pub sha256: &'static str,
   }

   pub struct ModelSpec {
       /// The folder name: "stt-1b-en_fr".
       pub name: &'static str,
       /// Where the fetch script gets it, with its revision.
       pub source: &'static str,
       pub files: &'static [ModelFile],
       /// Folders that must hold at least one `.safetensors`.
       pub dirs: &'static [&'static str],
   }

   pub const PHONON_31M_EN: ModelSpec;
   pub const STT_1B_EN_FR: ModelSpec;
   ```

2. Their files, as fetched and converted by the scripts at their pinned
   revisions (measured 2026-12-07 on this Mac):

   | Model | File | Bytes | SHA-256 |
   | --- | --- | --- | --- |
   | phonon-31m-en | `config.json` | 4 634 | `b5d0f88353638370d94035b7d73d7d6577c0554d78f8d7ecfd40490aae39ae85` |
   | phonon-31m-en | `model.q8.gguf` | 64 512 352 | `a7d9aad2cd6dc66473f24a08bc6d2939030ef4d751ef82349361fbef3272dbae` |
   | phonon-31m-en | `tokenizer.json` | 277 967 | `691a00068fa7b989f2f3e5ae5daa2d1a5bb319f2d5360deafcfb19a8bb6e7936` |
   | phonon-31m-en | `default-voice.safetensors` | 256 136 | `dc537478eaadc1a5257fcda2e3501ab81e14c111a5d95a5838f350db2afd0f1a` |
   | stt-1b-en_fr | `config.json` | 1 315 | `a3f1c6f7a39fca1fb1bbff68eaabc560b8037d2cdc68aa1f489859949a4223de` |
   | stt-1b-en_fr | `tokenizer.model` | 120 378 | `cd87dd5d17169151782ac700280ec057e5d658a9afbe238a048ea5ff318cce69` |
   | stt-1b-en_fr | `model.q4k.gguf` | 1 021 730 304 | `f904f7cc93e8b7f0536f3b0fd478c7395803c5f9b47f2a46bfcd0d2be88f9d76` |
   | stt-1b-en_fr | `model.q4_0.gguf` | 1 021 730 304 | `b5f14daa188ab3cffbee7f68a858d359aad4b47e700e03fdf408e33025d11ca9` |
   | stt-1b-en_fr | `model.q8.gguf` | 1 432 772 096 | `548a7dcb5e34baf9ad8eaded31518b2a05e4c04f86cfe78a15cdafcce2ff00d4` |

   phonon-31m-en also has `dirs: &["voices"]`: 37 voices, about 9 MB,
   checked for at least one `.safetensors` but not hashed one by one.
   The STT GGUFs are converted locally by `fetch-stt.sh`, so their hashes
   are those of its pinned xn-moshi revision. A change to that revision
   also changes the manifest, and is a release of its own.

3. What a load needs, `needed`:
   - STT: `config.json`, `tokenizer.model` and the quantization's file
     (`SttQuant::file()`). `STT_1B_EN_FR.needed_for(quant)` gives these.
   - TTS: every file of `PHONON_31M_EN`, and its `voices` folder.
   Other quantizations may be missing from a copy without making it
   incomplete.

### 2.3 Roots, and the order they are tried in

1. The API:

   ```rust
   #[non_exhaustive]
   pub enum RootKind { Env, Explicit, Shared, App }

   pub struct ModelRoots { /* ordered (RootKind, PathBuf) */ }

   impl ModelRoots {
       /// VOICEXN_MODELS, when set, as an Env root; else empty.
       pub fn from_env() -> Self;
       pub fn explicit(self, dir: impl Into<PathBuf>) -> Self;
       pub fn shared(self, dir: impl Into<PathBuf>) -> Self;
       pub fn app(self, dir: impl Into<PathBuf>) -> Self;
       pub fn roots(&self) -> &[(RootKind, PathBuf)];
       /// The first root where `spec` is complete for `needed`.
       pub fn find(&self, spec: &ModelSpec, needed: &[&str]) -> Result<Found, NotFound>;
   }

   pub struct Found { pub dir: PathBuf, pub kind: RootKind }

   /// Each root tried, and why it was passed over.
   pub struct NotFound { pub tried: Vec<(PathBuf, String)> }

   /// The desktop's shared root (2.4), or None (Android, no HOME).
   pub fn desktop_shared_root() -> Option<PathBuf>;
   /// `<external storage dir>/voicexn/models`.
   pub fn android_shared_root(external_storage_dir: &Path) -> PathBuf;
   ```

2. Roots are tried in the order they were added. An app builds them in
   this order: `from_env()`, then its explicit folders (a `--models`
   argument), then the shared root, then its own data directory.
3. **Complete:** every file in `needed` is present at the manifest's
   size, and every folder in `dirs` holds at least one `.safetensors`.
   Only file sizes are checked at load. Hashes are checked when a model
   is installed or pushed (2.6, 2.7). Hashing 1 GB at every start would
   add seconds on a phone.
4. A root that is missing, unreadable or incomplete is logged at `info`
   with its reason ("stt: /storage/emulated/0/voicexn/models:
   model.q4k.gguf missing") and skipped. Symbolic links are followed.

### 2.4 The shared root on each platform

1. **macOS:** `$HOME/Library/Application Support/voicexn/models`.
2. **Linux:** `$XDG_DATA_HOME/voicexn/models`, else
   `$HOME/.local/share/voicexn/models`.
3. **Windows:** `%LOCALAPPDATA%\voicexn\models`.
4. **Android:** `<primary shared volume>/voicexn/models`, usually
   `/storage/emulated/0/voicexn/models`, the internal storage the Files
   app shows. libvoicexn doesn't depend on libmorph (plan 20261029_01),
   so the app passes the volume in. With libmorph, that's
   `ctx.external_storage_dir()`, wrapped with `android_shared_root`.

These use only `std::env`, so there's no new dependency.

### 2.5 Reading the shared root on Android

1. Since Android 11, an app can read non-media files it didn't create
   on shared storage only with **All files access**
   (`MANAGE_EXTERNAL_STORAGE`). That covers files pushed by adb or
   written by another app. With it, it reads them by path, as libvoicexn
   already does. Without it, the files can't be read, `find` passes the
   root over (2.3 item 4), and the app's own copy is used.
2. An app that wants the shared root:
   - declares the permission with libmorph-build's
     `gradle_project(id).all_files_access()`;
   - builds with libmorph's `mobile-all-files-access`;
   - reads `ctx.all_files_access()` in `init` and `on_resume`;
   - when it's `Missing` and `voicexn/models` exists, offers
     `ctx.open_all_files_access_settings()`.
   Google Play reviews apps that ask for this. The apps here are
   installed directly, so that doesn't apply to them (open question 3
   covers an app on Play).
3. Shared storage is served through FUSE, so loading from it may be
   slower than from the app's data directory. The models are read once
   per load. Step 5 measures the difference on a device.
4. **Considered and not chosen:**
   - **`BlobStoreManager`** (API 30): blobs named by SHA-256, shared
     with apps of the same signature. But only an app can publish a
     blob, so adb can't push one. Its lease quota isn't stated, and the
     docs don't say whether its file descriptor can be mapped. It stays
     open question 3.
   - **The Storage Access Framework:** each app's user picks the folder
     once, but it gives `content://` URIs, not paths, so every read
     goes through JNI.
   - **`sharedUserId`:** deprecated, and it can't be added to an app
     that is already installed.
   - **`Android/data/<package>`:** private to each app since Android 11.

### 2.6 Installing into a root

1. `models::install(src: &Path, root: &Path, spec: &ModelSpec, needed:
   &[&str], verify: bool) -> Result<PathBuf, String>` copies a model
   folder into a root:
   1. When `<root>/<name>` is already complete for `needed`, it
      returns that folder and copies nothing.
   2. Otherwise it copies `needed` and `dirs` from `src` into
      `<root>/.voicexn/partial/<name>-<pid>-<nanos>/`. It checks each
      size, and with `verify`, each SHA-256.
   3. It renames the staged folder to `<root>/<name>`. When a folder of
      that name exists but is incomplete, it is first renamed to
      `<root>/.voicexn/partial/<name>-old-<nanos>/` and left there.
   4. When two installs race, the second rename fails because the
      target exists and isn't empty. That install deletes its own
      staged folder and returns the winner's, after checking it is
      complete.
2. The library never deletes a model folder from a root, and never
   deletes an `-old-` folder. A reader of a shared copy can't have it
   removed by another app's install. Clearing `-old-` folders is a
   script's or a person's job (`push-shared.sh --clean`).
3. `models::verify(dir, spec, needed) -> Result<(), String>` checks
   the hashes. It and `install`'s `verify` are under a new feature,
   `models-verify`, which adds the `sha2` dependency. Without it,
   `install` checks sizes only, and `verify` doesn't exist.

### 2.7 The scripts

1. `scripts/push-shared.sh [--clean]` pushes both models to
   `/sdcard/voicexn/models/` over adb. It doesn't use `run-as`, so no
   app needs to be debuggable:
   - it writes `voicexn/.nomedia`;
   - it stages each model in `.voicexn/partial/<name>/`, skipping
     files already there at full size and retrying as `push-stt.sh`
     does;
   - it compares each file's `sha256sum` on the device with the
     manifest's;
   - it moves the staged folder into place with `mv`, which is a rename
     on the same volume;
   - `STT_QUANTS` chooses the quantizations, as for `push-stt.sh`;
   - `--clean` removes `.voicexn/partial/`.
   It sources the manifest from `scripts/models.tsv`, generated from the
   Rust constants by a test (step 1). The two can't drift apart.
2. `scripts/link-shared.sh` on the desktop creates the shared root
   (2.4) and links `<root>/<name>` to `$VOICEXN_MODELS/<name>` for each
   model, so apps started from the Finder use a folder of models kept
   elsewhere. It refuses to replace a folder that isn't a link.
3. `push-model.sh` and `push-stt.sh` stay as they are, for an app's own
   copy.

### 2.8 The configs, and `vocab.txt`

1. `SttConfig::in_roots(roots: &ModelRoots) -> Result<SttConfig,
   NotFound>` chooses the quantization as `for_platform` does
   (`VOICEXN_STT_QUANT` and the platform's default), finds
   `STT_1B_EN_FR` for it, and fills `model_dir`.
   `TtsConfig::in_roots(roots) -> Result<TtsConfig, NotFound>` does
   the same for `PHONON_31M_EN`.
2. `vocab.txt` is an app's own list, never shared. In `in_roots`, the
   fallback "`vocab.txt` next to the model folder" applies only when
   the copy found is of kind `App` or `Explicit`. `VOICEXN_VOCAB` and
   `vocab.txt` in the working directory apply as before. An app may
   still set `vocab` itself.
3. `for_platform` is unchanged.

## 3. Versions

libvoicexn 0.4.0 to **0.4.1**. Everything is added: the `models`
module, the `in_roots` constructors, and the `models-verify` feature.
Nothing existing changes, so this is a patch. One entry in
`VERSIONS.md`, tagged `v0.4.1`. The examples are `publish = false` and
not versioned.

## 4. Steps

1. **The manifest, roots and lookup.**
   - `src/models.rs` holds 2.2, 2.3 and 2.4.
   - Tests in a temporary folder:
     - the order of roots;
     - an incomplete root passed over with its reason;
     - another quantization missing, still complete;
     - an empty `voices`, incomplete;
     - `desktop_shared_root` for each platform's variables (injected,
       as `with_env` does in `config.rs`);
     - `android_shared_root`'s join.
   - A test writes `scripts/models.tsv` from the constants and fails
     when the file in the tree differs.

   **Done when:** `cargo test` passes, and `models.tsv` is committed.

2. **Install and verify.**
   - 2.6 and the `models-verify` feature.
   - Tests:
     - an install into an empty root;
     - an install into a complete root copies nothing;
     - an incomplete folder is moved aside to `-old-`;
     - two installs from two threads leave one complete folder and no
       staged folder;
     - `verify` fails on one changed byte.

   **Done when:** `cargo test --features models-verify` passes, and
   nothing in the tests deletes a model folder.

3. **The configs, and 0.4.1.**
   - 2.8.
   - Tests:
     - `in_roots` picks the shared copy over the app's;
     - a shared copy gives no `vocab.txt` from its root;
     - an `App` copy still does.
   - The `VERSIONS.md` entry, and the tag `v0.4.1`.

   **Done when:** `cargo fmt --check`, `cargo clippy --all-targets`
   and `cargo test --all-features` pass, and `v0.4.1` is tagged.

4. **The scripts.**
   - `push-shared.sh` and `link-shared.sh` (2.7), and a "Shared
     models" section in the README.

   **Done when:**
   - on the Tab S9+, `/storage/emulated/0/voicexn/models` holds both
     models, each file's device-side SHA-256 matching the manifest;
   - on this Mac, `link-shared.sh` gives a shared root that
     `ModelRoots::find` reports complete;
   - both are recorded in `out/models/LOG.md`.

5. **The voicexn example uses the shared root.**
   - It moves to a libmorph revision with `mobile-all-files-access`,
     declares the permission, and builds its roots as 2.3 item 2 says.
   - It shows a "Use shared models" button when the shared root exists
     but All files access is `Missing`.
   - It logs which root each model came from.

   **Done when:**
   - on the Tab S9+, with no copy in the example's data directory, it
     speaks and transcribes from `/storage/emulated/0/voicexn/models`;
   - the load time of each model from the shared root, and from a copy
     in the data directory, is recorded in
     `out/models/<YYYYMMDD_NN_load_times>/` and the log;
   - on this Mac, the example opened from the Finder finds both models
     in the shared root.

## 5. For an app using libvoicexn

This section is guidance. Each app's own plan decides the details.

1. Build `ModelRoots` as 2.3 item 2 says, and load with `in_roots`.
2. On Android, ask for All files access as 2.5 item 2 says, only when
   the shared root exists and the app has no complete copy of its own.
3. When the shared copy is complete, an app may offer to delete its own
   copy to free about 1.1 GB, by deleting only its own data directory's
   model folders.
4. An app that only has its own copy may offer to share it, with
   `models::install` into the shared root.

## 6. Open questions

1. **The folder on Android:** top-level `voicexn/models`, or under
   `Download/voicexn/models`? Both need the same access.
   **Recommended:** top-level, as written. It stays out of Downloads,
   where people clear things out.
2. **macOS location:** `Application Support` or `Caches`?
   **Recommended:** `Application Support`, as written. Cleanup tools
   empty `Caches`, and the STT models take minutes to fetch and convert.
3. **`BlobStoreManager`:** add it later, as a second kind of shared
   root for an app distributed on Google Play, where All files access
   would be refused?
   **Recommended:** not now. Measure its quota, and whether its file
   descriptors can be mapped, on the S9 first.
4. **The fetch scripts' default destination:** should they fetch into
   the shared root instead of this repository's `models/`?
   **Recommended:** no. Keep `models/`, and use `link-shared.sh`.
5. **Checking hashes at load:** should a load ever check hashes?
   **Recommended:** sizes only at load, and hashes at install and push,
   as written.

## Amendment — 2026-12-07 21:15 EST: approved with the recommended answers

The owner approved this plan on 2026-12-07 ("yes, approve with the
recommended answers"). Section 6's open questions are settled as
recommended, and the body already says so, so nothing in it changes:

1. The Android shared root is top-level `voicexn/models`
   (`/storage/emulated/0/voicexn/models`), not under `Download/`.
2. On macOS it is under `Application Support`, not `Caches`.
3. No `BlobStoreManager` in this plan. Its lease quota, and whether
   `openBlob`'s descriptor can be mapped, are measured on the Tab S9+
   before any later plan adds it.
4. The fetch scripts keep fetching into this repository's `models/`;
   `link-shared.sh` links the shared root to it.
5. A load checks sizes only; hashes are checked by `install` with
   `verify`, by `models::verify` and by `push-shared.sh`.

The status stays `Draft` until the first commit that implements step 1
sets `In implementation` (Rule 1.5).

## Amendment — 2026-12-07 21:19 EST: implementation started; the document is now immutable

Step 1 is implemented in the commit that adds this amendment: `src/models.rs`
with the manifest (2.2), `ModelRoots`, `Found`, `NotFound`,
`desktop_shared_root` and `android_shared_root` (2.3, 2.4), and
`manifest_tsv`, with `scripts/models.tsv` committed just before it. From
here this document changes only on the owner's explicit instruction, and
departures are recorded in CHANGES.md (Rule 1.7).

## Amendment — 2026-12-07 21:55 EST: step 5 adds a voice selection, and names the libraries

On the owner's instruction of 2026-12-07 ("since we're touching it, add a
model selection with selectable label", then: "it's in [an app] already,
but that version filters the voices, this version should list them all",
and "dynamic ChoiceLabel should move into libcontrols as a plan"), step
5 gains two items. The rest of step 5, and its **Done when:**, stay as
written.

1. **The libraries.** The example moves from libmorph `bb0174d` (0.3.x)
   to libmorph 0.13.2 (`57ac4614`), the first set with
   `mobile-all-files-access` and a libcontrols with a run-time choice
   control. It also moves to libmorph-build `3a790801`, libmsdf 0.7.0
   (`97b0f075`, the revision libcontrols pins) and libcontrols 0.14.2.
   All four use wgpu 30.0.1.
2. **The voice selection.** The example shows a libcontrols
   `ChoiceLabel<String>` (libcontrols' `docs/design/20261207_01_CHOICE_LABEL_PLAN.md`)
   under its status lines.
   - Its items are set from `TtsEvent::Loaded { voices }`: every voice
     Phonon loaded, in that order, the character voices included, with
     none filtered out.
   - Each `TtsRequest::Speak` carries the selected voice.
   - A tap on the label's chevrons steps through the voices and doesn't
     speak or arm listening.
   - The choice lasts for the run.

   Added to the **Done when:** on the Tab S9+, the label steps through all
   37 voices, and the next utterance is spoken in the voice shown.

## Amendment — 2026-12-07 22:16 EST: step 6, apps move their own copies into the shared root

On the owner's instruction of 2026-12-07 ("it should migrate them. I have
other apps which use the same library/models. we can remove the other
quants which aren't being used"), approved as proposed. This adds a
step 6 and a decision 2.9. Decision 2.6 item 2 is narrowed as item 4 says;
the rest of the plan is unchanged.

### 2.9 Moving an app's copy into the shared root

1. `models::migrate(found: &Found, shared_root: &Path, spec: &ModelSpec,
   needed: &[&str]) -> Result<PathBuf, String>`, under `models-verify`,
   moves a copy found in an app's own folder (`RootKind::App`) into the
   shared root:
   1. When `<shared_root>/<name>` is already complete for `needed` and
      its SHA-256 match the manifest, nothing is copied.
   2. Otherwise it calls `install(found.dir, shared_root, spec, needed,
      true)`, which copies only `needed` (and `dirs`) and checks each
      SHA-256.
   3. Then it deletes the app's whole model folder, `found.dir`,
      including files `needed` doesn't name, such as unused
      quantizations, and returns the shared folder.
   4. A copy of any other kind is refused with an error. On any failure
      the app's copy is kept, and the error is returned.
2. Apps call it on Android only, once All files access is `Granted`, on a
   background thread. The app keeps running on its own copy meanwhile:
   deleting a file Android has open is safe. From the next launch the
   model loads from the shared root.
3. Not moved:
   - `vocab.txt`, which is the app's own (2.8).
   - Desktop copies: the example's `models/` folder is in the
     repository, and `scripts/link-shared.sh` covers the Mac.
4. Decision 2.6 item 2 ("the library never deletes a model folder from a
   root") still holds for the shared root. The one folder the library
   deletes is an app's own copy, in `migrate`, and only after the
   shared copy has been verified.

### Versions

libvoicexn 0.4.1 → **0.4.2**: `migrate` is additive.

### Step 6: apps move their own copies into the shared root

- `models::migrate` (2.9) with tests: a copy moves and its folder is
  gone; an extra file in the app's copy is not copied; a complete shared
  copy is kept and the app's copy is deleted; a bad hash keeps the app's
  copy; a `Shared` copy is refused.
- The voicexn example calls it for each model found in its data folder,
  once access is `Granted`, on a thread of its own, and shows "moving the
  <name> model to the shared folder…" in its status line until it ends.
- The `VERSIONS.md` entry, and the tag `v0.4.2`.

**Done when:**
- `cargo fmt --check`, `cargo clippy --all-targets` and `cargo test
  --all-features` pass, and `v0.4.2` is tagged;
- on the S23, Phonon, still in the example's data folder, moves to the
  shared root on the first launch with access on, and the next launch
  loads both models from the shared root, with only `vocab.txt` left in
  the data folder.

## Amendment — 2026-12-07 22:22 EST: migrate deletes only what it moved

On the owner's instruction of 2026-12-07 ("the code shouldn't delete the
unused sizes, that was because we pushed them manually"). This replaces
the 22:16 EST amendment's 2.9 item 1.3, and the step 6 test "an extra
file in the app's copy is not copied"; the rest of that amendment
stands.

- 2.9 item 1.3 now reads: then the files moved are deleted from the app's
  folder, `found.dir`: each file in `needed`, and each of `spec.dirs`.
  Any other file there, such as another quantization, is left. The folder
  is removed only when nothing is left in it.
- Step 6's tests: a file `needed` doesn't name is neither copied nor
  deleted; an app's folder left empty is removed.
- The S23's unused quantizations were removed by hand, on the owner's
  instruction, because they had been pushed by hand. That is no part of
  what the library does.

## Amendment — 2026-12-07 22:18 EST: a correction to the previous amendment's time

The amendment headed "2026-12-07 22:22 EST: migrate deletes only what it
moved" was written at 22:17 EST by the system clock; its heading's time
was mistyped. Its text stands.
