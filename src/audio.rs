//! Son partagé : le son d'un ordinateur joue dans le casque branché sur l'autre, et le micro
//! de ce casque sert sur l'ordinateur piloté (via un micro virtuel : « Traverse Micro » sur Mac,
//! VB-Cable sur Windows).
//!
//! Format sur le réseau : PCM 16 bits, 48 kHz, paquets de 5 ms dans le canal UDP chiffré
//! (≈ 1,5 Mbit/s en stéréo). Pas de codec : sur un réseau local, c'est plus simple et plus
//! rapide. Un ordinateur n'envoie jamais son son à celui dont il joue déjà le son (pas d'écho).

use crate::config;
use crate::proto::Msg;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const RATE: u32 = 48_000;
/// 5 ms par paquet.
const CHUNK: usize = 240;
pub const SOUND: u8 = 0;
pub const MIC: u8 = 1;
/// Délai avant de commencer à jouer (absorbe les irrégularités du Wi-Fi).
const PREFILL: usize = 1_920; // 40 ms
/// Au-delà, on rattrape le retard.
const TOO_MUCH: usize = 9_600; // 200 ms
const KEEP: usize = 2_880; // 60 ms
/// Une demande ou une capacité non renouvelée expire.
const FRESH: Duration = Duration::from_secs(3);

type Sender = Arc<dyn Fn(u64, Msg) + Send + Sync>;

struct Source {
    kind: u8,
    channels: usize,
    buf: VecDeque<f32>,
    playing: bool,
    pos: f64,
    last: Instant,
}

impl Source {
    fn frames(&self) -> usize {
        self.buf.len() / self.channels
    }
}

#[derive(Default)]
struct Shared {
    sender: Option<Sender>,
    enabled: bool,
    /// Ceux qui veulent entendre mon son (dernière demande).
    want_my_sound: HashMap<u64, Instant>,
    /// Ceux qui ont un micro virtuel prêt à recevoir mon micro.
    mic_sinks: HashMap<u64, Instant>,
    /// Ceux dont je veux entendre le son.
    listening: HashSet<u64>,
    /// Où part mon son, où part mon micro.
    sound_to: Vec<u64>,
    mic_to: Option<u64>,
    /// Micro virtuel présent ici.
    mic_sink_here: bool,
    sources: HashMap<(u64, u8), Source>,
    seq: u16,
    mic_seq: u16,
    /// Appareils choisis ("" = celui du système) et listes disponibles.
    out_dev: String,
    mic_dev: String,
    mute_local: bool,
    out_list: Vec<String>,
    in_list: Vec<String>,
    /// « Celui que je pilote » : pendant que je pilote un autre ordinateur, le son des applis
    /// d'ici est coupé (on n'entend que lui).
    silence_here: bool,
}

static S: LazyLock<Mutex<Shared>> = LazyLock::new(|| Mutex::new(Shared::default()));

/// Branche l'envoi (appelé une fois, au démarrage) et lance le fil audio.
pub fn start(sender: impl Fn(u64, Msg) + Send + Sync + 'static) {
    S.lock().unwrap().sender = Some(Arc::new(sender));
    std::thread::Builder::new().name("audio".into()).spawn(audio_thread).ok();
}

/// Réglages du son.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Listen {
    /// Le son de l'ordinateur que je pilote.
    Follow,
    /// Le son de tous les ordinateurs connectés.
    Always,
    Never,
}

impl Listen {
    pub fn parse(s: &str) -> Listen {
        match s {
            "always" => Listen::Always,
            "never" => Listen::Never,
            _ => Listen::Follow,
        }
    }
}

/// Appareils choisis dans les réglages ("" = ceux du système) et coupure du son d'ici quand
/// il part vers un autre ordinateur.
pub fn set_devices(out_dev: &str, mic_dev: &str, mute_local: bool) {
    let mut s = S.lock().unwrap();
    s.out_dev = out_dev.to_string();
    s.mic_dev = mic_dev.to_string();
    s.mute_local = mute_local;
}

/// Sorties et micros disponibles (pour les réglages).
pub fn device_lists() -> (Vec<String>, Vec<String>) {
    let s = S.lock().unwrap();
    (s.out_list.clone(), s.in_list.clone())
}

/// Appelé régulièrement (fil principal) : décide qui écoute qui, et l'annonce aux autres.
pub fn tick(enabled: bool, listen: Listen, share: bool, mic: bool, peers: &[u64], controlling: Option<u64>) {
    let (sender, hello) = {
        let mut s = S.lock().unwrap();
        s.enabled = enabled;
        let now = Instant::now();
        s.want_my_sound.retain(|id, t| now.duration_since(*t) < FRESH && peers.contains(id));
        s.mic_sinks.retain(|id, t| now.duration_since(*t) < FRESH && peers.contains(id));
        s.silence_here = enabled && listen == Listen::Follow && controlling.is_some();
        s.listening = if !enabled {
            HashSet::new()
        } else {
            match listen {
                Listen::Follow => controlling.into_iter().collect(),
                Listen::Always => peers.iter().copied().collect(),
                Listen::Never => HashSet::new(),
            }
        };
        let listening = s.listening.clone();
        // Pas d'écho : je n'envoie pas mon son à celui dont je joue le son.
        s.sound_to = if enabled && share {
            s.want_my_sound.keys().copied().filter(|id| !listening.contains(id)).collect()
        } else {
            Vec::new()
        };
        s.mic_to = if enabled && mic { controlling.filter(|id| s.mic_sinks.contains_key(id)) } else { None };
        let sink = enabled && s.mic_sink_here;
        s.sources.retain(|(id, kind), src| {
            now.duration_since(src.last) < Duration::from_secs(2) && (*kind == MIC || listening.contains(id))
        });
        let hello: Vec<(u64, Msg)> =
            peers.iter().map(|&id| (id, Msg::AudioHello { want_sound: listening.contains(&id), mic_sink: sink })).collect();
        (s.sender.clone(), hello)
    };
    if let Some(send) = sender {
        for (id, m) in hello {
            send(id, m);
        }
    }
}

/// Un autre ordinateur dit ce qu'il veut de nous.
pub fn on_hello(from: u64, want_sound: bool, mic_sink: bool) {
    let mut s = S.lock().unwrap();
    let now = Instant::now();
    if want_sound {
        s.want_my_sound.insert(from, now);
    } else {
        s.want_my_sound.remove(&from);
    }
    if mic_sink {
        s.mic_sinks.insert(from, now);
    } else {
        s.mic_sinks.remove(&from);
    }
}

/// Paquet de son reçu (fil réseau : rien de lent ici).
pub fn on_audio(from: u64, kind: u8, data: &[u8]) {
    let mut s = S.lock().unwrap();
    if !s.enabled || (kind == SOUND && !s.listening.contains(&from)) || (kind == MIC && !s.mic_sink_here) {
        return;
    }
    let channels = if kind == MIC { 1 } else { 2 };
    let src = s.sources.entry((from, kind)).or_insert_with(|| Source {
        kind,
        channels,
        buf: VecDeque::with_capacity(TOO_MUCH * 2),
        playing: false,
        pos: 0.0,
        last: Instant::now(),
    });
    src.last = Instant::now();
    src.buf.extend(data.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0));
    let frames = src.frames();
    if frames > TOO_MUCH {
        // Trop de retard accumulé : on saute au présent.
        let drop = (frames - KEEP) * src.channels;
        src.buf.drain(..drop);
    }
    if !src.playing && src.frames() >= PREFILL {
        src.playing = true;
    }
}

/// Texte d'état pour les réglages.
pub fn status(names: &dyn Fn(u64) -> String) -> String {
    let s = S.lock().unwrap();
    let mut parts = Vec::new();
    let hearing: Vec<String> = s.sources.iter().filter(|((_, k), src)| *k == SOUND && src.playing).map(|((id, _), _)| names(*id)).collect();
    if !hearing.is_empty() {
        parts.push(crate::i18n::trf("You're hearing {}", &[&hearing.join(", ")]));
    }
    if !s.sound_to.is_empty() {
        let to: Vec<String> = s.sound_to.iter().map(|id| names(*id)).collect();
        parts.push(crate::i18n::trf("This computer's sound goes to {}", &[&to.join(", ")]));
    }
    if let Some(id) = s.mic_to {
        parts.push(crate::i18n::trf("Your microphone goes to {}", &[&names(id)]));
    }
    parts.join(" · ")
}

// ---------------------------------------------------------------- fil audio

/// Marque laissée pendant que la sortie est coupée par nous (si Traverse s'arrête net, on
/// remet le son au démarrage suivant).
fn mute_mark() -> std::path::PathBuf {
    config::dir().join("muted-by-traverse")
}

/// Au démarrage : un son coupé par une session précédente est remis.
pub fn restore_mute() {
    if mute_mark().exists() {
        crate::platform::set_output_muted(false);
        let _ = std::fs::remove_file(mute_mark());
        config::log("son : sortie remise (coupée par la session précédente)");
    }
}

fn audio_thread() {
    let mut sound_in: Option<cpal::Stream> = None;
    let mut mic_in: Option<cpal::Stream> = None;
    let mut out: Option<cpal::Stream> = None;
    let mut mic_out: Option<cpal::Stream> = None;
    // Appareil et options avec lesquels chaque flux a été ouvert (changés → on rouvre).
    let mut opened: HashMap<&'static str, String> = HashMap::new();
    // Coupure de la sortie d'ici (Windows) : état d'avant, pour le remettre.
    let mut muted_before: Option<bool> = None;
    // Mac : capture « muette » (rien n'est envoyé) qui coupe le son des autres applis.
    let mut silencer: Option<cpal::Stream> = None;
    let mut silenced_at: Option<Instant> = None;
    let mut last_scan = Instant::now() - Duration::from_secs(60);
    // Sortie et micro du système (changent quand on branche ou débranche un casque) : le son
    // des autres et le micro envoyé les suivent.
    let (mut default_out, mut default_in) = (String::new(), String::new());
    let mut failed: HashMap<&'static str, Instant> = HashMap::new();
    let can_retry = |failed: &HashMap<&str, Instant>, k: &str| failed.get(k).is_none_or(|t| t.elapsed() > Duration::from_secs(15));
    loop {
        std::thread::sleep(Duration::from_millis(100));
        if last_scan.elapsed() > Duration::from_secs(2) {
            last_scan = Instant::now();
            let here = mic_sink_device().is_some();
            let host = cpal::default_host();
            let virt = |n: &String| {
                let l = n.to_lowercase();
                l.contains("traverse micro") || l.starts_with("cable ")
            };
            let outs: Vec<String> = host.output_devices().map(|d| d.map(|x| name_of(&x)).filter(|n| !n.is_empty() && !virt(n)).collect()).unwrap_or_default();
            let ins: Vec<String> = host.input_devices().map(|d| d.map(|x| name_of(&x)).filter(|n| !n.is_empty() && !virt(n)).collect()).unwrap_or_default();
            let def_out = host.default_output_device().map(|d| name_of(&d)).unwrap_or_default();
            let def_in = host.default_input_device().map(|d| name_of(&d)).unwrap_or_default();
            if def_out != default_out && !default_out.is_empty() {
                config::log(&format!("son : sortie du système changée → {def_out}"));
            }
            if def_in != default_in && !default_in.is_empty() {
                config::log(&format!("son : micro du système changé → {def_in}"));
            }
            (default_out, default_in) = (def_out, def_in);
            let mut s = S.lock().unwrap();
            s.mic_sink_here = here;
            s.out_list = outs;
            s.in_list = ins;
        }
        let (want_sound_in, want_mic_in, want_out, want_mic_out, out_dev, mic_dev, mute, silence) = {
            let s = S.lock().unwrap();
            (
                !s.sound_to.is_empty(),
                s.mic_to.is_some(),
                s.sources.values().any(|x| x.kind == SOUND),
                s.sources.values().any(|x| x.kind == MIC),
                s.out_dev.clone(),
                s.mic_dev.clone(),
                s.mute_local,
                s.silence_here,
            )
        };
        // On n'entend que l'ordinateur piloté : le son des applis d'ici est coupé.
        if silence {
            if cfg!(target_os = "macos") {
                if silencer.is_none() && sound_in.is_none() {
                    match start_silencer() {
                        Ok(st) => {
                            config::log("son : applis de ce Mac coupées (tu pilotes un autre ordinateur)");
                            silencer = Some(st);
                        }
                        Err(e) => {
                            config::log(&format!("son : coupure impossible ({e})"));
                            failed.insert("coupure", Instant::now());
                        }
                    }
                }
            } else if silenced_at.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
                if silenced_at.is_none() {
                    config::log("son : applis de ce PC coupées (tu pilotes un autre ordinateur)");
                }
                crate::platform::silence_others(true);
                silenced_at = Some(Instant::now());
            }
        } else {
            if silencer.take().is_some() {
                config::log("son : applis de ce Mac remises");
            }
            if silenced_at.take().is_some() {
                crate::platform::silence_others(false);
                config::log("son : applis de ce PC remises");
            }
        }
        // Réglage changé pendant qu'un flux tourne : on le rouvre avec le nouveau.
        let mut reopen = |slot: &mut Option<cpal::Stream>, key: &'static str, now: String| {
            if slot.is_some() && opened.get(key).is_some_and(|v| *v != now) {
                *slot = None;
            }
            opened.insert(key, now);
        };
        reopen(&mut sound_in, "capture", format!("{mute}"));
        // « Celui du système » (ou l'appareil choisi débranché) : on suit le système.
        let (outs_now, ins_now) = device_lists();
        let out_key = if out_dev.is_empty() || !outs_now.contains(&out_dev) { format!("={default_out}") } else { out_dev.clone() };
        let mic_key = if mic_dev.is_empty() || !ins_now.contains(&mic_dev) { format!("={default_in}") } else { mic_dev.clone() };
        reopen(&mut mic_in, "micro", mic_key);
        reopen(&mut out, "lecture", out_key);
        // Son d'ici coupé pendant qu'il part dans le casque d'un autre (Windows ; le Mac le
        // fait à la capture).
        let want_mute = want_sound_in && mute;
        if want_mute && muted_before.is_none() {
            muted_before = crate::platform::set_output_muted(true);
            if muted_before.is_some() {
                let _ = std::fs::write(mute_mark(), b"1");
            }
        } else if !want_mute {
            if let Some(was) = muted_before.take() {
                crate::platform::set_output_muted(was);
                let _ = std::fs::remove_file(mute_mark());
            }
        }
        reconcile(&mut sound_in, want_sound_in, "son d'ici", &mut failed, &can_retry, || start_sound_capture(mute));
        reconcile(&mut mic_in, want_mic_in, "micro", &mut failed, &can_retry, || start_mic_capture(&mic_dev));
        reconcile(&mut out, want_out, "lecture", &mut failed, &can_retry, || start_playback(SOUND, &out_dev));
        reconcile(&mut mic_out, want_mic_out, "micro virtuel", &mut failed, &can_retry, || start_playback(MIC, ""));
    }
}

fn reconcile(
    slot: &mut Option<cpal::Stream>,
    want: bool,
    what: &'static str,
    failed: &mut HashMap<&'static str, Instant>,
    can_retry: &dyn Fn(&HashMap<&str, Instant>, &str) -> bool,
    start: impl FnOnce() -> Result<cpal::Stream, String>,
) {
    if want && slot.is_none() && can_retry(failed, what) {
        match start() {
            Ok(st) => {
                config::log(&format!("son : {what} démarré"));
                *slot = Some(st);
            }
            Err(e) => {
                config::log(&format!("son : {what} impossible ({e})"));
                failed.insert(what, Instant::now());
            }
        }
    } else if !want && slot.is_some() {
        *slot = None;
        config::log(&format!("son : {what} arrêté"));
    }
}

fn name_of(d: &cpal::Device) -> String {
    d.description().map(|x| x.name().to_string()).unwrap_or_default()
}

/// Micro virtuel où l'on joue le micro reçu : « Traverse Micro » (Mac), VB-Cable (Windows).
fn mic_sink_device() -> Option<cpal::Device> {
    let host = cpal::default_host();
    host.output_devices().ok()?.find(|d| {
        let n = name_of(d).to_lowercase();
        n.contains("traverse micro") || n.starts_with("cable input")
    })
}

/// Mac : capture qui ne sert qu'à couper le son des autres applis (les données sont jetées).
fn start_silencer() -> Result<cpal::Stream, String> {
    #[cfg(target_os = "macos")]
    if !crate::platform::loopback_supported() {
        return Err("macOS 14.6 ou plus récent requis".into());
    }
    std::env::set_var("TRAVERSE_TAP_MUTE", "1");
    let dev = cpal::default_host().default_output_device().ok_or("pas de sortie son")?;
    let sc = dev.default_output_config().map_err(|e| e.to_string())?;
    let st = dev
        .build_input_stream_raw(sc.config(), sc.sample_format(), |_data: &cpal::Data, _: &cpal::InputCallbackInfo| {}, |_| {}, None)
        .map_err(|e| e.to_string())?;
    st.play().map_err(|e| e.to_string())?;
    Ok(st)
}

/// Appareil choisi par son nom, sinon celui du système.
fn pick(list: Option<Vec<cpal::Device>>, name: &str) -> Option<cpal::Device> {
    if name.is_empty() {
        return None;
    }
    list?.into_iter().find(|d| name_of(d) == name)
}

/// Capture du son de l'ordinateur (bouclage de la sortie par défaut). `mute` : ce son n'est
/// plus joué ici pendant la capture (Mac ; Windows coupe la sortie à part).
fn start_sound_capture(mute: bool) -> Result<cpal::Stream, String> {
    #[cfg(target_os = "macos")]
    if !crate::platform::loopback_supported() {
        return Err("macOS 14.6 ou plus récent requis".into());
    }
    std::env::set_var("TRAVERSE_TAP_MUTE", if mute { "1" } else { "0" });
    let dev = cpal::default_host().default_output_device().ok_or("pas de sortie son")?;
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    build_capture(&dev, cfg, SOUND)
}

fn start_mic_capture(name: &str) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let dev = pick(host.input_devices().ok().map(|d| d.collect()), name).or_else(|| host.default_input_device()).ok_or("pas de micro")?;
    let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
    build_capture(&dev, cfg, MIC)
}

fn build_capture(dev: &cpal::Device, sc: cpal::SupportedStreamConfig, kind: u8) -> Result<cpal::Stream, String> {
    let fmt = sc.sample_format();
    let cfg: cpal::StreamConfig = sc.into();
    let st = match fmt {
        SampleFormat::F32 => capture_stream::<f32>(dev, &cfg, kind),
        SampleFormat::I16 => capture_stream::<i16>(dev, &cfg, kind),
        SampleFormat::I32 => capture_stream::<i32>(dev, &cfg, kind),
        SampleFormat::U16 => capture_stream::<u16>(dev, &cfg, kind),
        f => return Err(format!("format {f:?} non géré")),
    }?;
    st.play().map_err(|e| e.to_string())?;
    Ok(st)
}

/// Convertit vers 48 kHz (interpolation linéaire), découpe en paquets de 5 ms, envoie.
struct Packer {
    kind: u8,
    out_ch: usize,
    step: f64,
    pos: f64,
    input: Vec<f32>,
    pending: Vec<i16>,
}

impl Packer {
    fn push_frames(&mut self, frames: &[f32], in_ch: usize) {
        // Ramène chaque trame à out_ch canaux.
        for f in frames.chunks_exact(in_ch) {
            if self.out_ch == 1 {
                self.input.push(f.iter().sum::<f32>() / in_ch as f32);
            } else {
                let l = f[0];
                let r = if in_ch > 1 { f[1] } else { f[0] };
                self.input.extend_from_slice(&[l, r]);
            }
        }
        let ch = self.out_ch;
        let n = self.input.len() / ch;
        while self.pos + 1.0 < n as f64 {
            let i = self.pos as usize;
            let t = (self.pos - i as f64) as f32;
            for c in 0..ch {
                let a = self.input[i * ch + c];
                let b = self.input[(i + 1) * ch + c];
                self.pending.push(((a + (b - a) * t).clamp(-1.0, 1.0) * 32767.0) as i16);
            }
            self.pos += self.step;
        }
        let used = (self.pos as usize).min(n);
        self.input.drain(..used * ch);
        self.pos -= used as f64;
        while self.pending.len() >= CHUNK * ch {
            let chunk: Vec<i16> = self.pending.drain(..CHUNK * ch).collect();
            self.send(&chunk);
        }
    }

    fn send(&self, chunk: &[i16]) {
        let (sender, targets, seq) = {
            let mut s = S.lock().unwrap();
            let targets: Vec<u64> = if self.kind == SOUND { s.sound_to.clone() } else { s.mic_to.into_iter().collect() };
            let seq = if self.kind == SOUND {
                s.seq = s.seq.wrapping_add(1);
                s.seq
            } else {
                s.mic_seq = s.mic_seq.wrapping_add(1);
                s.mic_seq
            };
            (s.sender.clone(), targets, seq)
        };
        let Some(send) = sender else { return };
        if targets.is_empty() {
            return;
        }
        let data: Vec<u8> = chunk.iter().flat_map(|v| v.to_le_bytes()).collect();
        for id in targets {
            send(id, Msg::Audio { kind: self.kind, seq, data: data.clone() });
        }
    }
}

fn capture_stream<T>(dev: &cpal::Device, cfg: &cpal::StreamConfig, kind: u8) -> Result<cpal::Stream, String>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let in_ch = cfg.channels as usize;
    let mut packer = Packer {
        kind,
        out_ch: if kind == MIC { 1 } else { 2 },
        step: cfg.sample_rate as f64 / RATE as f64,
        pos: 0.0,
        input: Vec::new(),
        pending: Vec::new(),
    };
    let mut tmp: Vec<f32> = Vec::new();
    dev.build_input_stream(
        cfg.clone(),
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            tmp.clear();
            tmp.extend(data.iter().map(|s| f32::from_sample(*s)));
            packer.push_frames(&tmp, in_ch.max(1));
        },
        |e| config::log(&format!("son : erreur de capture ({e})")),
        None,
    )
    .map_err(|e| e.to_string())
}

fn start_playback(kind: u8, name: &str) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let dev = if kind == MIC {
        mic_sink_device().ok_or("micro virtuel absent")?
    } else {
        pick(host.output_devices().ok().map(|d| d.collect()), name).or_else(|| host.default_output_device()).ok_or("pas de sortie son")?
    };
    let sc = dev.default_output_config().map_err(|e| e.to_string())?;
    let fmt = sc.sample_format();
    let cfg: cpal::StreamConfig = sc.into();
    let st = match fmt {
        SampleFormat::F32 => play_stream::<f32>(&dev, &cfg, kind),
        SampleFormat::I16 => play_stream::<i16>(&dev, &cfg, kind),
        SampleFormat::I32 => play_stream::<i32>(&dev, &cfg, kind),
        SampleFormat::U16 => play_stream::<u16>(&dev, &cfg, kind),
        f => return Err(format!("format {f:?} non géré")),
    }?;
    st.play().map_err(|e| e.to_string())?;
    Ok(st)
}

fn play_stream<T>(dev: &cpal::Device, cfg: &cpal::StreamConfig, kind: u8) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32> + Send + 'static,
{
    let out_ch = cfg.channels as usize;
    let step = RATE as f64 / cfg.sample_rate as f64;
    let mut mix: Vec<f32> = Vec::new();
    dev.build_output_stream(
        cfg.clone(),
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            let frames = data.len() / out_ch.max(1);
            mix.clear();
            mix.resize(frames * 2, 0.0);
            fill(kind, &mut mix, frames, step);
            for (i, f) in data.chunks_exact_mut(out_ch.max(1)).enumerate() {
                let (l, r) = (mix[i * 2], mix[i * 2 + 1]);
                for (c, s) in f.iter_mut().enumerate() {
                    let v = match c {
                        0 => l,
                        1 => r,
                        _ => 0.0,
                    };
                    *s = T::from_sample(v.clamp(-1.0, 1.0));
                }
            }
        },
        |e| config::log(&format!("son : erreur de lecture ({e})")),
        None,
    )
    .map_err(|e| e.to_string())
}

/// Mélange toutes les sources de ce type dans `mix` (stéréo), au rythme de la sortie.
fn fill(kind: u8, mix: &mut [f32], frames: usize, step: f64) {
    let Ok(mut s) = S.try_lock() else { return };
    for src in s.sources.values_mut().filter(|x| x.kind == kind) {
        if !src.playing {
            continue;
        }
        let ch = src.channels;
        for i in 0..frames {
            let k = src.pos as usize;
            if (k + 1) * ch >= src.buf.len() {
                src.playing = false; // plus rien en réserve : on attend de nouveau un peu
                break;
            }
            let t = (src.pos - k as f64) as f32;
            for c in 0..2 {
                let cc = c.min(ch - 1);
                let a = src.buf[k * ch + cc];
                let b = src.buf[(k + 1) * ch + cc];
                mix[i * 2 + c] += a + (b - a) * t;
            }
            src.pos += step;
        }
        let used = src.pos as usize;
        let used = used.min(src.buf.len() / ch);
        src.buf.drain(..used * ch);
        src.pos -= used as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packer_resamples_and_chunks() {
        let mut p = Packer { kind: MIC, out_ch: 1, step: 44_100.0 / 48_000.0, pos: 0.0, input: Vec::new(), pending: Vec::new() };
        // 100 ms en 44,1 kHz stéréo → ~4800 trames mono à 48 kHz.
        let input: Vec<f32> = (0..4410 * 2).map(|i| ((i / 2) as f32 * 0.01).sin() * 0.5).collect();
        p.push_frames(&input, 2);
        let produced = p.pending.len() + 0;
        // Les paquets complets sont partis (pas d'envoi branché : simplement vidés).
        assert!(produced < CHUNK, "il ne reste qu'un bout de paquet");
        assert!(p.input.len() < 4, "presque tout consommé");
    }

    #[test]
    fn no_echo_and_follow_mode() {
        {
            let mut s = S.lock().unwrap();
            *s = Shared::default();
        }
        // L'autre (2) veut mon son, et je pilote 2 en mode « suit la souris » : j'écoute 2,
        // donc je ne lui renvoie pas mon son.
        on_hello(2, true, false);
        tick(true, Listen::Follow, true, true, &[2, 3], Some(2));
        {
            let s = S.lock().unwrap();
            assert!(s.listening.contains(&2));
            assert!(s.sound_to.is_empty(), "pas d'écho");
            assert_eq!(s.mic_to, None, "pas de micro virtuel chez 2");
        }
        on_hello(2, true, true);
        tick(true, Listen::Follow, true, true, &[2, 3], Some(2));
        assert_eq!(S.lock().unwrap().mic_to, Some(2));
        // Je ne pilote plus : je n'écoute plus 2, et il reçoit mon son.
        tick(true, Listen::Follow, true, true, &[2, 3], None);
        let s = S.lock().unwrap();
        assert!(s.listening.is_empty());
        assert_eq!(s.sound_to, vec![2]);
        assert_eq!(s.mic_to, None);
    }
}
