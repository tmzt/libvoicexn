//! voicexn, libvoicexn's demo: Phonon text-to-speech on xn, in a libmorph
//! app (docs/design/20261022_01_PHONON_TTS_ON_ANDROID_PLAN.md), and with
//! `stt-moshi-xn`, Kyutai speech-to-text on xn-moshi that hears an
//! utterance and repeats it with Phonon
//! (docs/design/20261022_02_STT_MOSHI_XN_PLAN.md). The engine is
//! libvoicexn (docs/design/20261022_05_LIBVOICEXN_SPLIT_PLAN.md).

pub mod ui;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;
#[cfg(feature = "stt-moshi-xn")]
use std::time::Instant;

use libcontrols::DrawContext;
use libmorph::{
    AllFilesAccess, AudioSetup, Frame, LimitsRequest, MorphApp, MorphContext, RenderStatus, Touch,
    TouchPhase, wgpu,
};
use libmsdf::GpuSdfRenderer;
use libmsdf::drawlist::DrawList;
use libmsdf::font::{
    BUNDLED_ATLAS_PX_RANGE, FontAtlas, ROBOTO_REGULAR_ASCII, ROBOTO_REGULAR_ATLAS, TextShaper,
};

use crate::ui::{Hit, Layout, Line, SPOKEN, Screen, wrap};
#[cfg(feature = "stt-moshi-xn")]
use crate::ui::{MUTED, TEXT};
use libvoicexn::config::TtsConfig;
use libvoicexn::models::ModelRoots;
use libvoicexn::playback;
#[cfg(feature = "stt-moshi-xn")]
use libvoicexn::stt;
use libvoicexn::tts::{TtsEvent, TtsRequest, TtsWorker};
#[cfg(feature = "vad-earshot")]
use libvoicexn::vad;

/// The frame rate while STT listens: enough for text, and far less heat
/// than the display's 120 Hz.
#[cfg(feature = "stt-moshi-xn")]
const LISTENING_FPS: u32 = 15;

/// Spoken on a tap until something has been heard.
const PHRASE: &str =
    "Phonon turns text into natural speech, right on your device, with no cloud round trip.";

/// Utterances kept on screen.
const HISTORY: usize = 4;

/// How often All files access is read again while it is off.
const ACCESS_POLL: Duration = Duration::from_secs(1);

/// The app's own models folder: `<data dir>` on Android, `models/` in the
/// working directory on the desktop.
fn app_root(ctx: &MorphContext) -> Option<PathBuf> {
    if cfg!(target_os = "android") {
        ctx.data_dir().map(PathBuf::from)
    } else {
        Some(PathBuf::from("models"))
    }
}

/// The value of `--<flag> <value>` on the desktop; Android has no
/// arguments.
fn arg<'a>(ctx: &'a MorphContext, flag: &str) -> Option<&'a str> {
    let args = ctx.args();
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).map(String::as_str)
}

/// Whether All files access is on: `NotRequired` on the desktop. An error
/// is logged and read as `Missing`.
fn access(ctx: &MorphContext) -> AllFilesAccess {
    ctx.all_files_access().unwrap_or_else(|e| {
        log::warn!("models: all files access: {e}");
        AllFilesAccess::Missing
    })
}

/// Where the models are looked for, in order (plan 20261207_01, 2.8 and
/// step 5): `VOICEXN_MODELS`, `--models <root>` on the desktop, the shared
/// root (Android: only with All files access), then the app's own folder.
fn model_roots(ctx: &MorphContext, access: AllFilesAccess) -> ModelRoots {
    let mut roots = ModelRoots::from_env();
    if let Some(dir) = arg(ctx, "--models") {
        roots = roots.explicit(dir);
    }
    let shared = if cfg!(target_os = "android") {
        ctx.external_storage_dir()
            .filter(|_| access == AllFilesAccess::Granted)
            .map(|dir| libvoicexn::models::android_shared_root(&dir))
    } else {
        libvoicexn::models::desktop_shared_root()
    };
    if let Some(dir) = shared {
        roots = roots.shared(dir);
    }
    if let Some(dir) = app_root(ctx) {
        roots = roots.app(dir);
    }
    roots
}

/// Moves each model in the app's own folder into the shared root, on a
/// thread of its own (plan 20261207_01, 2.9 and step 6): Android only, once
/// All files access is granted. Each model it moves sends a status line;
/// the channel closes when it ends.
fn start_migration(ctx: &MorphContext) -> Option<std::sync::mpsc::Receiver<String>> {
    use libvoicexn::models::{PHONON_31M_EN, migrate};
    if !cfg!(target_os = "android") {
        return None;
    }
    let shared = libvoicexn::models::android_shared_root(&ctx.external_storage_dir()?);
    let own = ModelRoots::default().app(app_root(ctx)?);
    #[cfg_attr(not(feature = "stt-moshi-xn"), allow(unused_mut))]
    let mut models = vec![(&PHONON_31M_EN, PHONON_31M_EN.all_files())];
    #[cfg(feature = "stt-moshi-xn")]
    {
        use libvoicexn::models::STT_1B_EN_FR;
        // The quantization STT loads, with its overrides.
        let quant = libvoicexn::config::SttConfig::for_platform("").quant;
        models.push((&STT_1B_EN_FR, STT_1B_EN_FR.needed_for(quant)));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("migrate".into())
        .spawn(move || {
            for (spec, needed) in models {
                let Ok(found) = own.find(spec, &needed) else {
                    continue;
                };
                let _ = tx.send(format!(
                    "moving the {} model to the shared folder\u{2026}",
                    spec.name
                ));
                if let Err(e) = migrate(&found, &shared, spec, &needed) {
                    log::error!("models: {}: not moved: {e}", spec.name);
                    let _ = tx.send(format!("{}: not moved: {e}", spec.name));
                }
            }
        });
    match spawned {
        Ok(_) => Some(rx),
        Err(e) => {
            log::error!("models: no migration thread: {e}");
            None
        }
    }
}

/// Phonon's config: `--model <dir>` on the desktop names its folder;
/// otherwise the first complete copy in `roots`. Without one, the app's
/// own folder, so the worker reports what is missing; the second value
/// says why nothing was found.
fn tts_config(ctx: &MorphContext, roots: &ModelRoots) -> (TtsConfig, Option<String>) {
    if let Some(dir) = arg(ctx, "--model") {
        return (TtsConfig::for_platform(dir), None);
    }
    match TtsConfig::in_roots(roots) {
        Ok(config) => (config, None),
        Err(e) => {
            log::warn!("tts: {e}");
            let dir = app_root(ctx).unwrap_or_default().join("phonon-31m-en");
            (TtsConfig::for_platform(dir), Some(e.to_string()))
        }
    }
}

/// Starts Phonon: a new playback ring, joined to libmorph's output, and a
/// worker over `config`.
fn start_tts(
    ctx: &MorphContext,
    config: TtsConfig,
    #[cfg(feature = "stt-moshi-xn")] speaking: &mut std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> TtsWorker {
    // Two seconds of output; the tts thread waits when it is full.
    // libvoicexn's ends joined to libmorph by two closures (README,
    // "Using libvoicexn in a libmorph app").
    let playback = ctx.audio().format().map(|format| {
        let (producer, mut consumer) = playback::ring(
            format.sample_rate as usize * 2,
            format.channels,
            format.sample_rate,
        );
        #[cfg(feature = "stt-moshi-xn")]
        {
            *speaking = consumer.speaking();
        }
        ctx.audio()
            .add_source(Box::new(move |out: &mut [f32]| consumer.fill(out)));
        log::info!(
            "playback: {} Hz, {} channels",
            format.sample_rate,
            format.channels
        );
        producer
    });
    if playback.is_none() {
        log::warn!("playback: no audio output");
    }
    log::info!("tts: loading {}", config.model_dir.display());
    TtsWorker::spawn(config, playback)
}

/// `--quant`'s value, logging what it takes when it is not one.
#[cfg(feature = "stt-moshi-xn")]
pub fn parse_quant(name: &str) -> Option<libvoicexn::config::SttQuant> {
    let quant = libvoicexn::config::SttQuant::parse(name);
    if quant.is_none() {
        log::error!("--quant {name:?}: one of q4k, q4_0, q8");
    }
    quant
}

pub struct App {
    atlas: FontAtlas,
    shaper: TextShaper,
    sdf: GpuSdfRenderer,
    list: DrawList,
    screen: Screen,
    /// When the next frame may start, while the frame rate is capped.
    #[cfg(feature = "stt-moshi-xn")]
    next_frame: Instant,
    tts: TtsWorker,
    /// Whether Phonon was found; if not, it is looked for again once All
    /// files access is turned on.
    tts_found: bool,
    /// All files access as last read, and when.
    access: AllFilesAccess,
    access_read: std::time::Instant,
    /// The migration's messages, while it runs, and its latest.
    moving: Option<(std::sync::mpsc::Receiver<String>, String)>,
    status: String,
    /// What was heard and repeated, newest first.
    history: VecDeque<String>,
    #[cfg(feature = "stt-moshi-xn")]
    stt: Option<stt::SttWorker>,
    #[cfg(feature = "stt-moshi-xn")]
    stt_status: String,
    /// Whether the microphone is ready, so STT can be started again.
    #[cfg(feature = "stt-moshi-xn")]
    capture_ready: bool,
    /// Whether the STT model was found.
    #[cfg(feature = "stt-moshi-xn")]
    stt_found: bool,
    /// What STT is doing, for the status line: "listening", or with
    /// `vad-earshot`, the gate's state.
    #[cfg(feature = "stt-moshi-xn")]
    stt_doing: &'static str,
    #[cfg(feature = "vad-earshot")]
    gate: vad::GateState,
    /// The utterance being heard.
    #[cfg(feature = "stt-moshi-xn")]
    partial: String,
    /// Set by the audio thread while voicexn is speaking.
    #[cfg(feature = "stt-moshi-xn")]
    speaking: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl App {
    /// Gives the screen what it shows now; it changes only what differs.
    fn lay_out(&mut self, ctx: &MorphContext) {
        let (w, h) = ctx.surface_size();
        let safe = ctx.safe_area();
        let layout = Layout {
            w: w as f32,
            h: h as f32,
            scale: ctx.scale_factor(),
            top: safe.top,
            bottom: safe.bottom,
        };
        #[cfg_attr(not(feature = "stt-moshi-xn"), allow(unused_mut))]
        let mut status = vec![match &self.moving {
            Some((_, text)) if !text.is_empty() => text.clone(),
            _ => self.status.clone(),
        }];
        let mut body = Vec::new();
        let line = |text: String, size: f32, color, gap| Line {
            text,
            size,
            color,
            gap,
        };
        #[cfg(feature = "stt-moshi-xn")]
        {
            status.push(self.stt_status.clone());
            let size = 22.0;
            if self.partial.is_empty() {
                body.push(line("\u{2026}".into(), size, MUTED, 24.0));
            }
            for (i, text) in wrap(&self.partial, layout.columns(size))
                .into_iter()
                .enumerate()
            {
                body.push(line(text, size, TEXT, if i == 0 { 24.0 } else { 0.0 }));
            }
        }
        let size = 19.0;
        for said in &self.history {
            let lines = wrap(&format!("> {said}"), layout.columns(size));
            for (i, text) in lines.into_iter().enumerate() {
                body.push(line(text, size, SPOKEN, if i == 0 { 18.0 } else { 0.0 }));
            }
        }
        let use_shared = self.access == AllFilesAccess::Missing;
        self.screen.set(layout, status, body, use_shared);
    }

    /// Reads All files access again, at most every [`ACCESS_POLL`] while it
    /// is off; when it comes on, the models not found are looked for again.
    fn check_access(&mut self, ctx: &mut MorphContext) {
        if self.access != AllFilesAccess::Missing || self.access_read.elapsed() < ACCESS_POLL {
            return;
        }
        self.access_read = std::time::Instant::now();
        self.access = access(ctx);
        if self.access != AllFilesAccess::Granted {
            return;
        }
        log::info!("models: all files access granted");
        self.moving = start_migration(ctx).map(|rx| (rx, String::new()));
        let roots = model_roots(ctx, self.access);
        if !self.tts_found {
            let (config, missing) = tts_config(ctx, &roots);
            self.tts_found = missing.is_none();
            self.tts.send(TtsRequest::Stop);
            self.tts = start_tts(
                ctx,
                config,
                #[cfg(feature = "stt-moshi-xn")]
                &mut self.speaking,
            );
            self.status = "loading\u{2026}".into();
        }
        #[cfg(feature = "stt-moshi-xn")]
        if self.capture_ready && !self.stt_found {
            self.start_stt(ctx);
        }
    }

    /// Reads the migration's messages; a failure stays in the status line.
    fn poll_migration(&mut self) {
        let Some((rx, text)) = &mut self.moving else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(message) => *text = message,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
        if text.contains("not moved") {
            self.status = std::mem::take(text);
        }
        log::info!("models: migration finished");
        self.moving = None;
    }

    /// The selected voice, if Phonon has loaded its voices.
    fn voice(&self) -> Option<String> {
        self.screen.voices.selected().map(|(_, voice)| voice)
    }

    fn speak(&mut self, text: String) {
        let voice = self.voice();
        log::info!("tts: speak in {voice:?}");
        self.tts.send(TtsRequest::Speak {
            text: text.clone(),
            voice,
        });
        self.history.push_front(text);
        self.history.truncate(HISTORY);
    }

    #[cfg(feature = "stt-moshi-xn")]
    fn poll_stt(&mut self) {
        let Some(worker) = &self.stt else {
            return;
        };
        let mut heard = Vec::new();
        for event in worker.poll() {
            match event {
                stt::SttEvent::Loaded { load_ms } => {
                    log::info!("stt: loaded in {load_ms} ms");
                    self.stt_status = format!("{} \u{b7} STT load {load_ms} ms", self.stt_doing);
                }
                stt::SttEvent::LoadFailed(e) => {
                    log::error!("stt: {e}");
                    self.stt_status = format!("STT model missing: {e}");
                }
                stt::SttEvent::Partial(text) => self.partial = text,
                stt::SttEvent::Utterance(text) => {
                    log::info!("stt: heard {text:?}");
                    self.partial.clear();
                    heard.push(text);
                }
                stt::SttEvent::Speed { step_ms, dropped } => {
                    log::info!("stt: step {step_ms:.1} ms, dropped {dropped}");
                    self.stt_status =
                        format!("{} \u{b7} step {step_ms:.0} ms of 80", self.stt_doing);
                    if dropped > 0 {
                        self.stt_status += &format!(" \u{b7} dropped {dropped}");
                    }
                }
                #[cfg(feature = "vad-earshot")]
                stt::SttEvent::Gate(state) => {
                    log::info!("stt: gate {state:?}");
                    self.gate = state;
                    self.stt_doing = match state {
                        vad::GateState::Idle => "tap to talk",
                        vad::GateState::Armed => "listening\u{2026}",
                        vad::GateState::Open => "hearing",
                        vad::GateState::Closing => "finishing",
                    };
                    self.stt_status = self.stt_doing.into();
                }
                #[cfg(feature = "stt-moshi-xn-boost")]
                stt::SttEvent::Vocabulary { phrases, sequences } => {
                    log::info!("stt: vocabulary {phrases} phrases ({sequences} sequences)");
                }
            }
        }
        for text in heard {
            self.speak(text);
        }
    }
}

#[cfg(feature = "stt-moshi-xn")]
impl App {
    /// Joins a new microphone ring to libmorph's capture and starts STT on
    /// the first complete copy in the model roots.
    fn start_stt(&mut self, ctx: &mut MorphContext) {
        let Some(format) = ctx.audio().capture_format() else {
            return;
        };
        log::info!(
            "capture: {} Hz, {} channels, mode {:?}",
            format.sample_rate,
            format.channels,
            ctx.audio().capture_mode()
        );
        let roots = model_roots(ctx, self.access);
        #[cfg_attr(not(feature = "stt-moshi-xn-boost"), allow(unused_mut))]
        let mut config = match libvoicexn::config::SttConfig::in_roots(&roots) {
            Ok(config) => config,
            Err(e) => {
                log::error!("stt: {e}");
                self.stt_found = false;
                self.stt_status = if self.access == AllFilesAccess::Missing {
                    "STT model not in the app; use shared models".into()
                } else {
                    format!("STT model missing: {e}")
                };
                return;
            }
        };
        self.stt_found = true;
        // A shared root never gives an app its phrase list (plan
        // 20261207_01, 2.8); voicexn keeps its own in its folder.
        #[cfg(feature = "stt-moshi-xn-boost")]
        if config.vocab.is_none() {
            config.vocab = app_root(ctx)
                .map(|dir| dir.join("vocab.txt"))
                .filter(|p| p.is_file());
        }
        // `--quant` on the desktop; Android has no arguments.
        if let Some(quant) = arg(ctx, "--quant").and_then(parse_quant) {
            config.quant = quant;
        }
        // Four seconds of 24 kHz mono, read by the stt thread every frame.
        let (mut mic, capture) = libvoicexn::capture::Mic::new(
            format.sample_rate,
            format.channels,
            self.speaking.clone(),
            4,
        );
        ctx.audio()
            .add_sink(Box::new(move |c: &libmorph::Captured<'_>| {
                mic.push(c.samples)
            }));
        log::info!(
            "stt: loading {} ({:?})",
            config.model_dir.display(),
            config.quant
        );
        self.stt = Some(stt::SttWorker::spawn(config, capture));
        self.stt_status = "loading STT\u{2026}".into();
    }
}

impl MorphApp for App {
    /// libmsdf's fragment stage binds five storage buffers; the downlevel
    /// defaults allow four.
    fn limits(base: &wgpu::Limits) -> LimitsRequest {
        let required = wgpu::Limits {
            max_storage_buffers_per_shader_stage: base.max_storage_buffers_per_shader_stage.max(8),
            ..base.clone()
        };
        LimitsRequest {
            preferred: required.clone(),
            required,
        }
    }

    /// With `stt-moshi-xn`, the microphone too, in Android's preset for
    /// speech recognition (plan 20261022_02, decision 8).
    fn audio_setup(setup: &mut AudioSetup) {
        #[cfg(feature = "stt-moshi-xn")]
        {
            setup.capture = true;
            setup.capture_mode = libmorph::CaptureMode::VoiceRecognition;
        }
        #[cfg(not(feature = "stt-moshi-xn"))]
        let _ = setup;
    }

    fn init(ctx: &mut MorphContext) -> Self {
        let atlas = FontAtlas::from_bytes(ROBOTO_REGULAR_ATLAS).expect("bundled atlas parses");
        let shaper = TextShaper::new(ROBOTO_REGULAR_ASCII.to_vec()).expect("bundled face parses");
        let device = ctx.device().expect("init has a device");
        let queue = ctx.queue().expect("init has a queue");
        let sdf = GpuSdfRenderer::new_with_msdf_layers(
            device,
            ctx.surface_format(),
            atlas.width,
            atlas.height,
            atlas.layer_count(),
        );
        sdf.upload_msdf_atlas(queue, atlas.width, atlas.height, &atlas.to_rgba_bytes());
        sdf.upload_glyph_table(queue, &atlas.glyph_table_u32s());
        #[cfg(feature = "stt-moshi-xn")]
        let mut speaking = std::sync::Arc::default();
        let access = access(ctx);
        log::info!("models: all files access {access:?}");
        let roots = model_roots(ctx, access);
        let (config, missing) = tts_config(ctx, &roots);
        let tts = start_tts(
            ctx,
            config,
            #[cfg(feature = "stt-moshi-xn")]
            &mut speaking,
        );
        Self {
            atlas,
            shaper,
            sdf,
            list: DrawList::new(),
            screen: Screen::new(),
            #[cfg(feature = "stt-moshi-xn")]
            next_frame: Instant::now(),
            tts,
            tts_found: missing.is_none(),
            access,
            access_read: std::time::Instant::now(),
            moving: (access == AllFilesAccess::Granted)
                .then(|| start_migration(ctx))
                .flatten()
                .map(|rx| (rx, String::new())),
            status: "loading\u{2026}".into(),
            history: VecDeque::new(),
            #[cfg(feature = "stt-moshi-xn")]
            stt: None,
            #[cfg(feature = "stt-moshi-xn")]
            stt_status: "waiting for the microphone\u{2026}".into(),
            #[cfg(feature = "stt-moshi-xn")]
            capture_ready: false,
            #[cfg(feature = "stt-moshi-xn")]
            stt_found: false,
            #[cfg(feature = "stt-moshi-xn")]
            stt_doing: if cfg!(feature = "vad-earshot") {
                "tap to talk"
            } else {
                "listening"
            },
            #[cfg(feature = "vad-earshot")]
            gate: vad::GateState::Idle,
            #[cfg(feature = "stt-moshi-xn")]
            partial: String::new(),
            #[cfg(feature = "stt-moshi-xn")]
            speaking,
        }
    }

    #[cfg(feature = "stt-moshi-xn")]
    fn on_capture_ready(&mut self, ctx: &mut MorphContext) {
        self.capture_ready = true;
        self.start_stt(ctx);
    }

    fn update(&mut self, ctx: &mut MorphContext, _dt: Duration) {
        // Hold the frame while STT listens: libmorph renders as fast as
        // presentation allows, and the CPU and GPU heat the phone.
        #[cfg(feature = "stt-moshi-xn")]
        if self.stt.is_some() {
            let now = Instant::now();
            if now < self.next_frame {
                std::thread::sleep(self.next_frame - now);
            }
            let interval = Duration::from_secs(1) / LISTENING_FPS;
            self.next_frame = self.next_frame.max(now) + interval;
        }
        self.check_access(ctx);
        self.poll_migration();
        #[cfg(feature = "stt-moshi-xn")]
        self.poll_stt();
        for event in self.tts.poll() {
            log::info!("tts: {event:?}");
            match event {
                TtsEvent::Loaded { voices, load_ms } => {
                    self.status = format!(
                        "TTS ready \u{b7} load {load_ms} ms \u{b7} {} voices",
                        voices.len()
                    );
                    // Every voice Phonon loaded, in its order (plan
                    // 20261207_01, step 5); the selection stays on its
                    // voice across a reload.
                    self.screen
                        .voices
                        .set_items(voices.into_iter().map(|v| (v.clone(), v)).collect());
                }
                TtsEvent::LoadFailed(e) => self.status = format!("model missing: {e}"),
                TtsEvent::FirstAudio { ms, .. } => self.status = format!("first audio {ms} ms"),
                TtsEvent::Finished {
                    audio_ms, synth_ms, ..
                } => {
                    let rtf = f64::from(synth_ms) / f64::from(audio_ms.max(1));
                    self.status = format!("{} \u{b7} RTF {rtf:.2}", self.status);
                }
                TtsEvent::Stopped { .. } => self.status = "stopped".into(),
                TtsEvent::Failed { error, .. } => self.status = format!("failed: {error}"),
                TtsEvent::Started { .. } => {}
            }
        }
        self.lay_out(ctx);
    }

    /// A tap repeats the last utterance, or says the demo sentence; with
    /// `vad-earshot`, once STT has loaded, it is tap to talk.
    fn on_touch(&mut self, ctx: &mut MorphContext, touch: Touch) {
        // The voice selection and the shared models button take their taps.
        if touch.phase == TouchPhase::Ended {
            match self.screen.tap(touch.x, touch.y) {
                Some(Hit::Voice) => {
                    log::info!("voice: {:?}", self.voice());
                    return;
                }
                Some(Hit::UseShared) => {
                    if let Err(e) = ctx.open_all_files_access_settings() {
                        log::error!("models: all files access settings: {e}");
                    }
                    return;
                }
                None => {}
            }
        }
        // Tap to talk (plan 20261022_03, decision 4): a tap arms, a tap while
        // listening closes, and a tap while voicexn speaks stops it and arms.
        #[cfg(feature = "vad-earshot")]
        if touch.phase == TouchPhase::Ended
            && let Some(stt) = &self.stt
        {
            use std::sync::atomic::Ordering;
            use vad::GateState;
            if self.speaking.load(Ordering::Relaxed) {
                self.tts.send(TtsRequest::Stop);
            }
            match self.gate {
                GateState::Idle => stt.send(stt::SttRequest::Arm),
                GateState::Armed | GateState::Open => stt.send(stt::SttRequest::Close),
                GateState::Closing => {}
            }
            return;
        }
        if touch.phase == TouchPhase::Ended {
            let text = self
                .history
                .front()
                .cloned()
                .unwrap_or_else(|| PHRASE.into());
            self.history.pop_front();
            self.speak(text);
        }
    }

    fn render(&mut self, ctx: &mut MorphContext, frame: &Frame<'_>) -> RenderStatus {
        let draw = DrawContext {
            px_range: BUNDLED_ATLAS_PX_RANGE,
            ..DrawContext::new(Some(&self.atlas), Some(&self.shaper))
        };
        self.screen.draw(&mut self.list, &draw);
        let (w, h) = frame.size;
        let (Some(device), Some(queue)) = (ctx.device(), ctx.queue()) else {
            return RenderStatus::Skipped;
        };
        self.sdf
            .render_draw_list(device, queue, frame.view, w, h, 1.0, &self.list, 0.0);
        RenderStatus::Drawn
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: libmorph::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("voicexn"),
    );
    // Before the tts thread starts: rayon's default of one thread per core
    // is too many on phones that mix fast and slow cores (plan section 4).
    // VOICEXN_THREADS at build time overrides it, to compare thread counts.
    // STT needs 4 on the S23 to keep up with 80 ms frames.
    let default = if cfg!(feature = "stt-moshi-xn") {
        "4"
    } else {
        "2"
    };
    let threads = option_env!("VOICEXN_THREADS").unwrap_or(default);
    // SAFETY: no other thread has started yet.
    unsafe { std::env::set_var("RAYON_NUM_THREADS", threads) };
    // VOICEXN_STT_QUANT at build time overrides the platform's q4k, through
    // SttConfig::for_platform.
    #[cfg(feature = "stt-moshi-xn")]
    if let Some(quant) = option_env!("VOICEXN_STT_QUANT") {
        // SAFETY: as above.
        unsafe { std::env::set_var("VOICEXN_STT_QUANT", quant) };
    }
    libmorph::run_android::<App>(app);
}
