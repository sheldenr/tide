use std::collections::HashMap;
use std::f32::consts::TAU;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::pattern::{Event, Pattern, SoundType};

pub const SAMPLE_RATE: u32 = 44100;
const CHUNK_FRAMES: usize = 512;

pub type SampleBank = HashMap<String, Vec<Arc<Vec<f32>>>>;

pub struct SharedAudioState {
    pub playing: bool,
    pub cps: f64,
    pub master_gain: f32,
    pub pattern: Pattern,
    pub current_cycle: f64,
    pub active_spans: Vec<(usize, usize)>,
    pub scope_samples: Vec<f32>,
    pub backend_name: String,
    pub sample_bank: SampleBank,
}

impl Default for SharedAudioState {
    fn default() -> Self {
        Self {
            playing: false,
            cps: 0.5, // 120 BPM (2 beats per cycle = 0.5 cps)
            master_gain: 0.8,
            pattern: Pattern::Empty,
            current_cycle: 0.0,
            active_spans: Vec::new(),
            scope_samples: vec![0.0; 256],
            backend_name: "None".to_string(),
            sample_bank: HashMap::new(),
        }
    }
}

struct Voice {
    sound: SoundType,
    sample_data: Option<Arc<Vec<f32>>>,
    sample_pos: f64,
    sample_start: f64,
    sample_end: f64,
    sample_speed: f64,
    freq: f32,
    gain: f32,
    pan: f32,
    lpf: Option<f32>,
    hpf: Option<f32>,
    attack: f32,
    decay: f32,
    release: f32,
    age: f32,
    duration: f32,
    phase: f32,
    phase2: f32,
    lp_state: f32,
    hp_state: f32,
    hp_prev_in: f32,
    rng: u32,
}

impl Voice {
    fn from_event(ev: &Event, cycle_dur_secs: f32, bank: &SampleBank) -> Self {
        let ev_dur = ((ev.end - ev.start) as f32 * cycle_dur_secs).max(0.05);
        let sample_data = ev.sample_name.as_ref().and_then(|name| {
            bank.get(name).and_then(|list| {
                if list.is_empty() {
                    None
                } else {
                    Some(Arc::clone(&list[ev.sample_index % list.len()]))
                }
            })
        });
        let (sample_start, sample_end, sample_speed, sample_pos) = if let Some(ref buf) = sample_data {
            let len = buf.len() as f64;
            let b = (ev.begin as f64).clamp(0.0, 1.0) * len;
            let e_raw = (ev.sample_end as f64).clamp(0.0, 1.0) * len;
            let e = if e_raw > b { e_raw } else { len };
            let spd = if ev.speed.abs() < 0.01 {
                if ev.speed < 0.0 { -0.01 } else { 1.0 }
            } else {
                ev.speed as f64
            };
            let pos = if spd >= 0.0 { b } else { (e - 1.0).max(b) };
            (b, e, spd, pos)
        } else {
            (0.0, 0.0, 1.0, 0.0)
        };
        Self {
            sound: ev.sound,
            sample_data,
            sample_pos,
            sample_start,
            sample_end,
            sample_speed,
            freq: ev.freq.unwrap_or(220.0),
            gain: ev.gain,
            pan: ev.pan,
            lpf: ev.lpf,
            hpf: ev.hpf,
            attack: ev.attack.max(0.001),
            decay: ev.decay.max(0.01),
            release: ev.release.max(0.01),
            age: 0.0,
            duration: ev_dur,
            phase: 0.0,
            phase2: 0.0,
            lp_state: 0.0,
            hp_state: 0.0,
            hp_prev_in: 0.0,
            rng: 0x1234_5678 ^ (ev.freq.unwrap_or(100.0) as u32).wrapping_mul(2654435761),
        }
    }

    fn next_noise(&mut self) -> f32 {
        // xorshift32
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    fn is_finished(&self) -> bool {
        if self.sample_data.is_some() {
            return if self.sample_speed >= 0.0 {
                self.sample_pos >= self.sample_end
            } else {
                self.sample_pos < self.sample_start
            };
        }
        match self.sound {
            SoundType::Bd => self.age > 0.45,
            SoundType::Sd => self.age > 0.30,
            SoundType::Hh => self.age > 0.08,
            SoundType::Oh => self.age > 0.35,
            SoundType::Cp => self.age > 0.25,
            SoundType::Rim => self.age > 0.07,
            SoundType::Tom => self.age > 0.35,
            SoundType::Cowbell => self.age > 0.25,
            _ => self.age > self.duration + self.release,
        }
    }

    fn next_sample(&mut self, dt: f32) -> (f32, f32) {
        let t = self.age;
        self.age += dt;

        let raw = if let Some(ref buf) = self.sample_data {
            let s = if buf.is_empty() {
                0.0
            } else {
                let idx = (self.sample_pos.floor() as isize).clamp(0, buf.len() as isize - 1) as usize;
                let next_idx = (idx + 1).min(buf.len() - 1);
                let frac = (self.sample_pos - self.sample_pos.floor()) as f32;
                buf[idx] * (1.0 - frac) + buf[next_idx] * frac
            };
            self.sample_pos += self.sample_speed;
            s
        } else {
            match self.sound {
            SoundType::Bd => {
                let f = 45.0 + 110.0 * (-t * 28.0).exp();
                self.phase = (self.phase + f * dt) % 1.0;
                let env = (-t * 10.0).exp();
                (self.phase * TAU).sin() * env * 1.1
            }
            SoundType::Sd => {
                self.phase = (self.phase + 185.0 * dt) % 1.0;
                let body = (self.phase * TAU).sin() * (-t * 22.0).exp() * 0.5;
                let noise = self.next_noise() * (-t * 14.0).exp() * 0.7;
                body + noise
            }
            SoundType::Hh => {
                let n = self.next_noise();
                n * (-t * 55.0).exp() * 0.45
            }
            SoundType::Oh => {
                let n = self.next_noise();
                n * (-t * 10.0).exp() * 0.45
            }
            SoundType::Cp => {
                let n = self.next_noise();
                let burst = if t < 0.03 {
                    (t * 300.0).sin().abs()
                } else {
                    1.0
                };
                n * burst * (-t * 14.0).exp() * 0.65
            }
            SoundType::Rim => {
                self.phase = (self.phase + 820.0 * dt) % 1.0;
                self.phase2 = (self.phase2 + 1640.0 * dt) % 1.0;
                let s = (self.phase * TAU).sin() * 0.6 + (self.phase2 * TAU).sin() * 0.4;
                s * (-t * 60.0).exp() * 0.7
            }
            SoundType::Tom => {
                let f = 75.0 + 110.0 * (-t * 16.0).exp();
                self.phase = (self.phase + f * dt) % 1.0;
                (self.phase * TAU).sin() * (-t * 11.0).exp() * 0.9
            }
            SoundType::Cowbell => {
                self.phase = (self.phase + 540.0 * dt) % 1.0;
                self.phase2 = (self.phase2 + 800.0 * dt) % 1.0;
                let s1 = if self.phase < 0.5 { 1.0 } else { -1.0 };
                let s2 = if self.phase2 < 0.5 { 1.0 } else { -1.0 };
                (s1 + s2) * 0.25 * (-t * 15.0).exp()
            }
            SoundType::Sine | SoundType::Saw | SoundType::Square | SoundType::Tri | SoundType::Fm => {
                self.phase = (self.phase + self.freq * dt) % 1.0;
                let osc = match self.sound {
                    SoundType::Sine => (self.phase * TAU).sin(),
                    SoundType::Saw => self.phase * 2.0 - 1.0,
                    SoundType::Square => {
                        if self.phase < 0.5 {
                            0.7
                        } else {
                            -0.7
                        }
                    }
                    SoundType::Tri => 1.0 - 4.0 * (self.phase - 0.5).abs(),
                    SoundType::Fm => {
                        self.phase2 = (self.phase2 + self.freq * 2.0 * dt) % 1.0;
                        let mod_idx = 2.5 * (-t * 8.0).exp();
                        (self.phase * TAU + mod_idx * (self.phase2 * TAU).sin()).sin()
                    }
                    _ => 0.0,
                };
                // ADSR-ish envelope
                let env = if t < self.attack {
                    t / self.attack
                } else if t < self.duration {
                    let d_t = t - self.attack;
                    0.35 + 0.65 * (-d_t / self.decay).exp()
                } else {
                    let r_t = t - self.duration;
                    0.35 * (1.0 - (r_t / self.release).min(1.0))
                };
                osc * env * 0.5
            }
        }
        };

        let mut sig = raw * self.gain;

        // 1-pole LPF
        if let Some(cutoff) = self.lpf {
            let rc = 1.0 / (TAU * cutoff.clamp(40.0, 18000.0));
            let alpha = dt / (rc + dt);
            self.lp_state += alpha * (sig - self.lp_state);
            sig = self.lp_state;
        }

        // 1-pole HPF
        if let Some(cutoff) = self.hpf {
            let rc = 1.0 / (TAU * cutoff.clamp(20.0, 18000.0));
            let alpha = rc / (rc + dt);
            self.hp_state = alpha * (self.hp_state + sig - self.hp_prev_in);
            self.hp_prev_in = sig;
            sig = self.hp_state;
        }

        let angle = (self.pan + 1.0) * 0.25 * std::f32::consts::PI;
        (sig * angle.cos(), sig * angle.sin())
    }
}

pub struct AudioEngine {
    pub state: Arc<Mutex<SharedAudioState>>,
}

impl AudioEngine {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(SharedAudioState::default()));
        let state_clone = Arc::clone(&state);

        thread::spawn(move || {
            run_audio_loop(state_clone);
        });

        Self { state }
    }
}

fn try_spawn(program: &str, args: &[&str], label: &'static str) -> Option<(Child, &'static str)> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().ok()?;
    // Give the process a moment to connect to the audio daemon; if it exits immediately, try next backend.
    thread::sleep(Duration::from_millis(40));
    match child.try_wait() {
        Ok(None) => Some((child, label)),
        _ => None,
    }
}

fn spawn_audio_sink() -> Option<(Child, &'static str)> {
    if let Some(s) = try_spawn(
        "pw-play",
        &["--raw", "--rate", "44100", "--channels", "2", "--format", "s16", "--latency", "30ms", "-"],
        "PipeWire (pw-play)",
    ) {
        return Some(s);
    }
    if let Some(s) = try_spawn(
        "paplay",
        &["--raw", "--rate=44100", "--channels=2", "--format=s16le", "--latency-msec=30"],
        "PulseAudio (paplay)",
    ) {
        return Some(s);
    }
    if let Some(s) = try_spawn(
        "aplay",
        &["-f", "S16_LE", "-r", "44100", "-c", "2", "-t", "raw", "-"],
        "ALSA (aplay)",
    ) {
        return Some(s);
    }
    if let Some(s) = try_spawn(
        "play",
        &["-q", "-t", "raw", "-r", "44100", "-e", "signed", "-b", "16", "-c", "2", "-"],
        "SoX (play)",
    ) {
        return Some(s);
    }
    if let Some(s) = try_spawn(
        "ffplay",
        &["-nodisp", "-autoexit", "-loglevel", "quiet", "-f", "s16le", "-ar", "44100", "-ac", "2", "-i", "pipe:0"],
        "FFmpeg (ffplay)",
    ) {
        return Some(s);
    }
    None
}

fn run_audio_loop(state: Arc<Mutex<SharedAudioState>>) {
    let mut sink: Option<(Child, &'static str)> = None;

    // Probe backend once at startup so Settings shows the detected audio backend, then close until Play.
    if let Some((mut child, name)) = spawn_audio_sink() {
        if let Ok(mut st) = state.lock() {
            st.backend_name = name.to_string();
        }
        let _ = child.kill();
        let _ = child.wait();
    }

    let dt = 1.0 / SAMPLE_RATE as f32;
    let chunk_dur = Duration::from_secs_f64(CHUNK_FRAMES as f64 / SAMPLE_RATE as f64);
    let mut voices: Vec<Voice> = Vec::new();
    let mut cycle_pos: f64 = 0.0;
    let mut last_queried_cycle: Option<u64> = None;
    let mut pending_events: Vec<(f64, Event)> = Vec::new();
    let mut active_events: Vec<(f64, f64, (usize, usize))> = Vec::new();
    let mut pcm_buf = vec![0u8; CHUNK_FRAMES * 4];
    let mut next_tick = Instant::now();

    loop {
        let (playing, cps, master_gain, pattern) = {
            let st = state.lock().unwrap();
            (st.playing, st.cps, st.master_gain, st.pattern.clone())
        };

        if !playing {
            if let Some((mut child, _)) = sink.take() {
                drop(child.stdin.take());
                let _ = child.kill();
                let _ = child.wait();
            }
            voices.clear();
            pending_events.clear();
            active_events.clear();
            last_queried_cycle = None;
            cycle_pos = 0.0;
            if let Ok(mut st) = state.lock() {
                st.current_cycle = 0.0;
                st.active_spans.clear();
                st.scope_samples.fill(0.0);
            }
            thread::sleep(Duration::from_millis(20));
            next_tick = Instant::now();
            continue;
        }

        if sink.is_none() {
            sink = spawn_audio_sink();
            if let Some((_, name)) = &sink {
                if let Ok(mut st) = state.lock() {
                    st.backend_name = (*name).to_string();
                }
            }
        }

        let cycle_dur_secs = (1.0 / cps) as f32;
        let cycle_step = (CHUNK_FRAMES as f64 / SAMPLE_RATE as f64) * cps;
        let next_cycle_pos = cycle_pos + cycle_step;

        let cur_c = cycle_pos.floor() as u64;
        let nxt_c = next_cycle_pos.floor() as u64;

        for c in cur_c..=nxt_c {
            if last_queried_cycle != Some(c) {
                last_queried_cycle = Some(c);
                for ev in pattern.query(c) {
                    let abs_start = c as f64 + ev.start;
                    let abs_end = c as f64 + ev.end.max(ev.start + 0.05);
                    if let Some(span) = ev.span {
                        active_events.push((abs_start, abs_end, span));
                    }
                    pending_events.push((abs_start, ev));
                }
            }
        }

        // Trigger events that fall within [cycle_pos, next_cycle_pos)
        if !pending_events.is_empty() {
            let st = state.lock().unwrap();
            let mut i = 0;
            while i < pending_events.len() {
                if pending_events[i].0 < next_cycle_pos {
                    let (_, ev) = pending_events.swap_remove(i);
                    voices.push(Voice::from_event(&ev, cycle_dur_secs, &st.sample_bank));
                } else {
                    i += 1;
                }
            }
        }

        // Render audio chunk
        let mut scope_chunk = Vec::with_capacity(64);
        for frame in 0..CHUNK_FRAMES {
            let mut l = 0.0_f32;
            let mut r = 0.0_f32;
            for v in &mut voices {
                let (vl, vr) = v.next_sample(dt);
                l += vl;
                r += vr;
            }
            l = (l * master_gain).tanh();
            r = (r * master_gain).tanh();

            if frame % 8 == 0 {
                scope_chunk.push((l + r) * 0.5);
            }

            let sl = (l * 32767.0).clamp(-32768.0, 32767.0) as i16;
            let sr = (r * 32767.0).clamp(-32768.0, 32767.0) as i16;
            let idx = frame * 4;
            pcm_buf[idx..idx + 2].copy_from_slice(&sl.to_le_bytes());
            pcm_buf[idx + 2..idx + 4].copy_from_slice(&sr.to_le_bytes());
        }

        voices.retain(|v| !v.is_finished());
        cycle_pos = next_cycle_pos;
        active_events.retain(|&(_, end, _)| end > cycle_pos);
        let spans_now: Vec<(usize, usize)> = active_events
            .iter()
            .filter(|&&(start, end, _)| cycle_pos >= start && cycle_pos < end)
            .map(|&(_, _, span)| span)
            .collect();

        if let Ok(mut st) = state.lock() {
            st.current_cycle = cycle_pos;
            st.active_spans = spans_now;
            let n = scope_chunk.len();
            if st.scope_samples.len() >= n {
                st.scope_samples.rotate_left(n);
                let start = st.scope_samples.len() - n;
                st.scope_samples[start..].copy_from_slice(&scope_chunk);
            }
        }

        let mut write_failed = false;
        if let Some((ref mut child, _)) = sink {
            if let Some(ref mut stdin) = child.stdin {
                if stdin.write_all(&pcm_buf).is_err() {
                    write_failed = true;
                }
            } else {
                write_failed = true;
            }
            if write_failed {
                let _ = child.kill();
                let _ = child.wait();
            }
        } else {
            // Fallback pacing if no audio sink is available
            next_tick += chunk_dur;
            let now = Instant::now();
            if next_tick > now {
                thread::sleep(next_tick - now);
            }
        }
        if write_failed {
            sink = spawn_audio_sink();
        }
    }
}

pub fn load_samples_into(bank: &mut SampleBank, dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut loaded = 0usize;
    let mut items: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    items.sort();

    for path in items {
        if path.is_dir() {
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') {
                continue;
            }
            let key = name.to_lowercase();
            if let Ok(sub_entries) = std::fs::read_dir(&path) {
                let mut wavs: Vec<_> = sub_entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
                    })
                    .collect();
                wavs.sort();
                let mut list = Vec::new();
                for wav in wavs {
                    if let Some(samples) = decode_wav_mono_44100(&wav) {
                        list.push(Arc::new(samples));
                        loaded += 1;
                    }
                }
                if !list.is_empty() {
                    bank.insert(key, list);
                }
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        {
            if let Some(stem) = path.file_stem().and_then(|n| n.to_str()) {
                if let Some(samples) = decode_wav_mono_44100(&path) {
                    bank.entry(stem.to_lowercase())
                        .or_default()
                        .push(Arc::new(samples));
                    loaded += 1;
                }
            }
        }
    }
    loaded
}

fn decode_wav_mono_44100(path: &Path) -> Option<Vec<f32>> {
    let data = std::fs::read(path).ok()?;
    if data.len() < 44 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return None;
    }

    let mut pos = 12usize;
    let mut audio_format = 1u16;
    let mut channels = 1u16;
    let mut sample_rate = SAMPLE_RATE;
    let mut bits_per_sample = 16u16;
    let mut pcm_bytes: Option<&[u8]> = None;

    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().ok()?) as usize;
        pos += 8;
        let end = pos.saturating_add(size).min(data.len());
        if id == b"fmt " && end - pos >= 16 {
            audio_format = u16::from_le_bytes(data[pos..pos + 2].try_into().ok()?);
            channels = u16::from_le_bytes(data[pos + 2..pos + 4].try_into().ok()?).max(1);
            sample_rate = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().ok()?).max(1);
            bits_per_sample = u16::from_le_bytes(data[pos + 14..pos + 16].try_into().ok()?);
        } else if id == b"data" {
            pcm_bytes = Some(&data[pos..end]);
            break;
        }
        pos = end + (size % 2);
    }

    let raw = pcm_bytes?;
    let bps = (bits_per_sample / 8) as usize;
    if bps == 0 {
        return None;
    }
    let ch = channels as usize;
    let frame_size = bps * ch;
    if frame_size == 0 {
        return None;
    }
    let num_frames = raw.len() / frame_size;
    let mut mono = Vec::with_capacity(num_frames);

    for f in 0..num_frames {
        let mut sum = 0.0f32;
        for c in 0..ch {
            let off = f * frame_size + c * bps;
            let s = match (audio_format, bits_per_sample) {
                (1, 16) => i16::from_le_bytes([raw[off], raw[off + 1]]) as f32 / 32768.0,
                (1, 24) => {
                    let v = ((raw[off] as i32)
                        | ((raw[off + 1] as i32) << 8)
                        | ((raw[off + 2] as i8 as i32) << 16)) as f32;
                    v / 8388608.0
                }
                (3, 32) => f32::from_le_bytes(raw[off..off + 4].try_into().ok()?),
                _ => return None,
            };
            sum += s;
        }
        mono.push(sum / ch as f32);
    }

    if sample_rate == SAMPLE_RATE || mono.is_empty() {
        return Some(mono);
    }

    // Linear resampling to 44100 Hz
    let ratio = sample_rate as f64 / SAMPLE_RATE as f64;
    let out_len = ((mono.len() as f64) / ratio).round() as usize;
    let mut resampled = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = (src_pos as usize).min(mono.len() - 1);
        let next = (idx + 1).min(mono.len() - 1);
        let frac = (src_pos - idx as f64) as f32;
        resampled.push(mono[idx] * (1.0 - frac) + mono[next] * frac);
    }
    Some(resampled)
}
