use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundType {
    Bd,
    Sd,
    Hh,
    Oh,
    Cp,
    Rim,
    Tom,
    Cowbell,
    Sine,
    Saw,
    Square,
    Tri,
    Fm,
}

impl SoundType {
    pub fn from_str(s: &str) -> Option<Self> {
        let base = s.trim().split(':').next().unwrap_or("").to_lowercase();
        match base.as_str() {
            "bd" | "kick" | "808bd" | "808" | "clubkick" => Some(Self::Bd),
            "sd" | "snare" | "sn" | "808sd" => Some(Self::Sd),
            "hh" | "hat" | "ch" | "hc" | "808cy" => Some(Self::Hh),
            "oh" | "openhat" | "ho" | "808oh" => Some(Self::Oh),
            "cp" | "clap" | "hand" => Some(Self::Cp),
            "rim" | "rs" => Some(Self::Rim),
            "tom" | "lt" | "mt" | "ht" | "808lt" | "808mt" | "808ht" => Some(Self::Tom),
            "cb" | "cowbell" => Some(Self::Cowbell),
            "sine" | "sin" => Some(Self::Sine),
            "saw" | "sawtooth" | "supersaw" | "bass" | "bass3" => Some(Self::Saw),
            "square" | "sq" | "casio" => Some(Self::Square),
            "tri" | "triangle" | "pad" => Some(Self::Tri),
            "fm" | "piano" | "pluck" | "arpy" | "gm_piano" => Some(Self::Fm),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    pub start: f64, // in cycles (0.0..1.0 within a cycle, or absolute)
    pub end: f64,
    pub sound: SoundType,
    pub sample_name: Option<String>,
    pub sample_index: usize,
    pub freq: Option<f32>,
    pub gain: f32,
    pub pan: f32,
    pub lpf: Option<f32>,
    pub hpf: Option<f32>,
    pub attack: f32,
    pub decay: f32,
    pub release: f32,
    pub begin: f32,
    pub sample_end: f32,
    pub speed: f32,
    pub span: Option<(usize, usize)>,
}

impl Default for Event {
    fn default() -> Self {
        Self {
            start: 0.0,
            end: 1.0,
            sound: SoundType::Sine,
            sample_name: None,
            sample_index: 0,
            freq: None,
            gain: 0.8,
            pan: 0.0,
            lpf: None,
            hpf: None,
            attack: 0.005,
            decay: 0.15,
            release: 0.1,
            begin: 0.0,
            sample_end: 1.0,
            speed: 1.0,
            span: None,
        }
    }
}

/// A Pattern can be queried for events in a given cycle `cycle_idx` (integer).
/// Returns events with `start` and `end` in `[0.0, 1.0)` relative to that cycle.
#[derive(Clone, Debug)]
pub enum Pattern {
    Empty,
    Atom(Event),
    Seq(Vec<Pattern>),
    Stack(Vec<Pattern>),
    Alt(Vec<Pattern>),
    Fast(Box<Pattern>, f64),
    Slow(Box<Pattern>, f64),
    Rev(Box<Pattern>),
    MapGain(Box<Pattern>, f32),
    MapPan(Box<Pattern>, f32),
    MapLpf(Box<Pattern>, f32),
    MapHpf(Box<Pattern>, f32),
    MapSound(Box<Pattern>, SoundType),
    MapAttack(Box<Pattern>, f32),
    MapDecay(Box<Pattern>, f32),
    MapRelease(Box<Pattern>, f32),
    CycleTable(Vec<Vec<Event>>),
}

impl Pattern {
    pub fn query(&self, cycle: u64) -> Vec<Event> {
        match self {
            Pattern::Empty => vec![],
            Pattern::Atom(ev) => vec![ev.clone()],
            Pattern::Seq(items) => {
                if items.is_empty() {
                    return vec![];
                }
                let n = items.len() as f64;
                let mut out = Vec::new();
                for (i, item) in items.iter().enumerate() {
                    let slot_start = i as f64 / n;
                    let slot_end = (i + 1) as f64 / n;
                    let span = slot_end - slot_start;
                    for mut ev in item.query(cycle) {
                        ev.start = slot_start + ev.start * span;
                        ev.end = slot_start + ev.end * span;
                        out.push(ev);
                    }
                }
                out
            }
            Pattern::Stack(items) => {
                let mut out = Vec::new();
                for item in items {
                    out.extend(item.query(cycle));
                }
                out
            }
            Pattern::Alt(items) => {
                if items.is_empty() {
                    return vec![];
                }
                let idx = (cycle as usize) % items.len();
                items[idx].query(cycle)
            }
            Pattern::Fast(inner, factor) => {
                let f = factor.max(0.01);
                let reps = f.ceil() as u64;
                let mut out = Vec::new();
                for r in 0..reps {
                    let sub_cycle = cycle.saturating_mul(reps).saturating_add(r);
                    for mut ev in inner.query(sub_cycle) {
                        ev.start = (r as f64 + ev.start) / f;
                        ev.end = (r as f64 + ev.end) / f;
                        if ev.start < 1.0 {
                            ev.end = ev.end.min(1.0);
                            out.push(ev);
                        }
                    }
                }
                out
            }
            Pattern::Slow(inner, factor) => {
                let f = factor.max(0.01);
                let sub_cycle = (cycle as f64 / f).floor() as u64;
                let phase = (cycle as f64 / f).fract();
                let window = 1.0 / f;
                let mut out = Vec::new();
                for mut ev in inner.query(sub_cycle) {
                    if ev.end > phase && ev.start < phase + window {
                        let s = ((ev.start - phase) / window).clamp(0.0, 1.0);
                        let e = ((ev.end - phase) / window).clamp(0.0, 1.0);
                        if e > s {
                            ev.start = s;
                            ev.end = e;
                            out.push(ev);
                        }
                    }
                }
                out
            }
            Pattern::Rev(inner) => {
                let mut out = inner.query(cycle);
                for ev in &mut out {
                    let s = 1.0 - ev.end;
                    let e = 1.0 - ev.start;
                    ev.start = s.clamp(0.0, 1.0);
                    ev.end = e.clamp(0.0, 1.0);
                }
                out.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));
                out
            }
            Pattern::MapGain(inner, g) => {
                let mut out = inner.query(cycle);
                for ev in &mut out {
                    ev.gain *= g;
                }
                out
            }
            Pattern::MapPan(inner, p) => {
                let mut out = inner.query(cycle);
                for ev in &mut out {
                    ev.pan = p.clamp(-1.0, 1.0);
                }
                out
            }
            Pattern::MapLpf(inner, freq) => {
                let mut out = inner.query(cycle);
                for ev in &mut out {
                    ev.lpf = Some(*freq);
                }
                out
            }
            Pattern::MapHpf(inner, freq) => {
                let mut out = inner.query(cycle);
                for ev in &mut out {
                    ev.hpf = Some(*freq);
                }
                out
            }
            Pattern::MapSound(inner, snd) => {
                let mut out = inner.query(cycle);
                for ev in &mut out {
                    ev.sound = *snd;
                }
                out
            }
            Pattern::MapAttack(inner, a) => {
                let mut out = inner.query(cycle);
                for ev in &mut out {
                    ev.attack = *a;
                }
                out
            }
            Pattern::MapDecay(inner, d) => {
                let mut out = inner.query(cycle);
                for ev in &mut out {
                    ev.decay = *d;
                }
                out
            }
            Pattern::MapRelease(inner, r) => {
                let mut out = inner.query(cycle);
                for ev in &mut out {
                    ev.release = *r;
                }
                out
            }
            Pattern::CycleTable(cycles) => {
                if cycles.is_empty() {
                    vec![]
                } else {
                    cycles[(cycle as usize) % cycles.len()].clone()
                }
            }
        }
    }
}

pub struct CompiledProgram {
    pub pattern: Pattern,
    pub cps: Option<f64>,
    pub logs: Vec<String>,
    pub sample_dirs: Vec<String>,
}

#[derive(Debug)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Parse a note name like "c3", "f#4", "bb2", "a4" into frequency in Hz.
pub fn note_to_freq(s: &str) -> Option<f32> {
    let s = s.trim().to_lowercase();
    let mut chars = s.chars().peekable();
    let base = match chars.next()? {
        'c' => 0,
        'd' => 2,
        'e' => 4,
        'f' => 5,
        'g' => 7,
        'a' => 9,
        'b' => 11,
        _ => return None,
    };
    let mut accidental = 0i32;
    while let Some(&c) = chars.peek() {
        match c {
            '#' | 's' => {
                accidental += 1;
                chars.next();
            }
            'b' => {
                accidental -= 1;
                chars.next();
            }
            _ => break,
        }
    }
    let oct_str: String = chars.collect();
    let octave: i32 = if oct_str.is_empty() {
        3
    } else {
        oct_str.parse().ok()?
    };
    let midi = (octave + 1) * 12 + base + accidental;
    Some(440.0 * 2.0_f32.powf((midi as f32 - 69.0) / 12.0))
}

/// Parse mini-notation string. `is_note` determines if tokens are notes (with default Saw/Tri) or drum sounds.
pub fn parse_mini(input: &str, base_offset: usize, is_note: bool) -> Result<Pattern, ParseError> {
    let tokens = tokenize_mini(input, base_offset)?;
    let mut pos = 0;
    parse_mini_seq(&tokens, &mut pos, None, is_note)
}

#[derive(Debug, Clone, PartialEq)]
enum MiniTok {
    LBracket,
    RBracket,
    LAngle,
    RAngle,
    Comma,
    Star(f64),
    Slash(f64),
    Word(String, (usize, usize)),
}

fn tokenize_mini(input: &str, base_offset: usize) -> Result<Vec<MiniTok>, ParseError> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        match b {
            b'[' => {
                out.push(MiniTok::LBracket);
                i += 1;
            }
            b']' => {
                out.push(MiniTok::RBracket);
                i += 1;
            }
            b'<' => {
                out.push(MiniTok::LAngle);
                i += 1;
            }
            b'>' => {
                out.push(MiniTok::RAngle);
                i += 1;
            }
            b',' => {
                out.push(MiniTok::Comma);
                i += 1;
            }
            b'*' | b'/' => {
                let is_star = b == b'*';
                i += 1;
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                    i += 1;
                }
                let num_str = &input[start..i];
                let val: f64 = num_str.parse().map_err(|_| {
                    ParseError(format!(
                        "Invalid number after '{}': '{}'",
                        if is_star { '*' } else { '/' },
                        num_str
                    ))
                })?;
                if is_star {
                    out.push(MiniTok::Star(val));
                } else {
                    out.push(MiniTok::Slash(val));
                }
            }
            _ => {
                let start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(bytes[i], b'[' | b']' | b'<' | b'>' | b',' | b'*' | b'/')
                {
                    i += 1;
                }
                let word = input[start..i].to_string();
                out.push(MiniTok::Word(word, (base_offset + start, base_offset + i)));
            }
        }
    }
    Ok(out)
}

fn parse_mini_seq(
    tokens: &[MiniTok],
    pos: &mut usize,
    stop_at: Option<MiniTok>,
    is_note: bool,
) -> Result<Pattern, ParseError> {
    let mut layers: Vec<Vec<Pattern>> = vec![Vec::new()];

    while *pos < tokens.len() {
        if let Some(ref stop) = stop_at {
            if &tokens[*pos] == stop {
                *pos += 1;
                break;
            }
        }
        if tokens[*pos] == MiniTok::Comma {
            *pos += 1;
            layers.push(Vec::new());
            continue;
        }

        let mut pat = match &tokens[*pos] {
            MiniTok::LBracket => {
                *pos += 1;
                parse_mini_seq(tokens, pos, Some(MiniTok::RBracket), is_note)?
            }
            MiniTok::LAngle => {
                *pos += 1;
                let inner = parse_mini_seq(tokens, pos, Some(MiniTok::RAngle), is_note)?;
                match inner {
                    Pattern::Seq(items) => Pattern::Alt(items),
                    other => other,
                }
            }
            MiniTok::Word(w, span) => {
                *pos += 1;
                if w == "~" || w == "-" {
                    Pattern::Empty
                } else if is_note {
                    if let Some(freq) = note_to_freq(w) {
                        Pattern::Atom(Event {
                            sound: SoundType::Saw,
                            freq: Some(freq),
                            span: Some(*span),
                            ..Default::default()
                        })
                    } else if let Ok(midi) = w.parse::<f32>() {
                        let freq = 440.0 * 2.0_f32.powf((midi - 69.0) / 12.0);
                        Pattern::Atom(Event {
                            sound: SoundType::Saw,
                            freq: Some(freq),
                            span: Some(*span),
                            ..Default::default()
                        })
                    } else {
                        return Err(ParseError(format!("Unknown note: '{}'", w)));
                    }
                } else {
                    let mut parts = w.splitn(2, ':');
                    let base = parts.next().unwrap_or(w).to_lowercase();
                    let idx: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                    let snd = SoundType::from_str(&base).unwrap_or(SoundType::Tom);
                    Pattern::Atom(Event {
                        sound: snd,
                        sample_name: Some(base),
                        sample_index: idx,
                        freq: None,
                        span: Some(*span),
                        ..Default::default()
                    })
                }
            }
            other => {
                return Err(ParseError(format!("Unexpected token in mini-notation: {:?}", other)));
            }
        };

        // Check postfix *n or /n
        while *pos < tokens.len() {
            match tokens[*pos] {
                MiniTok::Star(n) => {
                    *pos += 1;
                    pat = Pattern::Fast(Box::new(pat), n);
                }
                MiniTok::Slash(n) => {
                    *pos += 1;
                    pat = Pattern::Slow(Box::new(pat), n);
                }
                _ => break,
            }
        }

        if let Some(last) = layers.last_mut() {
            last.push(pat);
        }
    }

    if layers.len() == 1 {
        let items = layers.remove(0);
        if items.len() == 1 {
            Ok(items.into_iter().next().unwrap())
        } else {
            Ok(Pattern::Seq(items))
        }
    } else {
        let seqs = layers
            .into_iter()
            .map(|items| {
                if items.len() == 1 {
                    items.into_iter().next().unwrap()
                } else {
                    Pattern::Seq(items)
                }
            })
            .collect();
        Ok(Pattern::Stack(seqs))
    }
}

/// Strip `//` and `/* */` comments while preserving exact byte offsets with `src`.
fn strip_comments(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut in_str = false;
    let mut str_char = b'"';
    while i < bytes.len() {
        if in_str {
            let ch_len = src[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            out.push_str(&src[i..i + ch_len]);
            if bytes[i] == str_char && (i == 0 || bytes[i - 1] != b'\\') {
                in_str = false;
            }
            i += ch_len;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' || bytes[i] == b'`' {
            in_str = true;
            str_char = bytes[i];
            out.push(bytes[i] as char);
            i += 1;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                out.push(' ');
                i += 1;
            }
            continue;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            out.push(' ');
            out.push(' ');
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                out.push(if bytes[i] == b'\n' { '\n' } else { ' ' });
                i += 1;
            }
            if i + 1 < bytes.len() {
                out.push(' ');
                out.push(' ');
                i += 2;
            }
            continue;
        }
        let ch_len = src[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&src[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn slice_offset(base: &str, sub: &str) -> usize {
    (sub.as_ptr() as usize).saturating_sub(base.as_ptr() as usize)
}

pub fn compile_strudel(src: &str) -> Result<CompiledProgram, ParseError> {
    let clean = strip_comments(src);
    let mut cps: Option<f64> = None;
    let mut patterns: Vec<Pattern> = Vec::new();

    // Split top-level statements by `;` or newlines when balanced
    let stmts = split_top_level(&clean);
    for stmt in stmts {
        let s = stmt.trim();
        if s.is_empty() {
            continue;
        }
        if let Some(rest) = s.strip_prefix("setcps(") {
            if let Some(inner) = rest.strip_suffix(')') {
                let val: f64 = inner.trim().parse().map_err(|_| ParseError(format!("Invalid setcps: {}", inner)))?;
                cps = Some(val.clamp(0.05, 10.0));
                continue;
            }
        }
        if let Some(rest) = s.strip_prefix("setcpm(") {
            if let Some(inner) = rest.strip_suffix(')') {
                let val: f64 = inner.trim().parse().map_err(|_| ParseError(format!("Invalid setcpm: {}", inner)))?;
                cps = Some((val / 60.0).clamp(0.05, 10.0));
                continue;
            }
        }
        let pat = parse_expr(s, &clean, &mut cps)?;
        patterns.push(pat);
    }

    let pattern = if patterns.is_empty() {
        Pattern::Empty
    } else if patterns.len() == 1 {
        patterns.remove(0)
    } else {
        Pattern::Stack(patterns)
    };

    Ok(CompiledProgram {
        pattern,
        cps,
        logs: Vec::new(),
        sample_dirs: Vec::new(),
    })
}

fn split_top_level(src: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut str_char = b'"';
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if b == str_char {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            in_str = true;
            str_char = b;
            i += 1;
            continue;
        }
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b';' if depth == 0 => {
                out.push(&src[start..i]);
                start = i + 1;
            }
            b'\n' if depth == 0 => {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let next_is_dot = j < bytes.len() && bytes[j] == b'.';
                let cur_ends_dot = src[start..i].trim_end().ends_with('.');
                if !next_is_dot && !cur_ends_dot {
                    let seg = &src[start..i];
                    if !seg.trim().is_empty() {
                        out.push(seg);
                    }
                    start = i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    if start < bytes.len() && !src[start..].trim().is_empty() {
        out.push(&src[start..]);
    }
    out
}

fn parse_expr(expr: &str, root: &str, cps: &mut Option<f64>) -> Result<Pattern, ParseError> {
    let parts = split_chain(expr.trim())?;
    if parts.is_empty() {
        return Ok(Pattern::Empty);
    }
    let mut pat = parse_call(parts[0], root, cps)?;
    for method in &parts[1..] {
        pat = apply_method(pat, method, cps)?;
    }
    Ok(pat)
}

fn split_chain(expr: &str) -> Result<Vec<&str>, ParseError> {
    let mut parts = Vec::new();
    let bytes = expr.as_bytes();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut str_char = b'"';
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if b == str_char {
                in_str = false;
            }
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            in_str = true;
            str_char = b;
            continue;
        }
        match b {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'.' if depth == 0 => {
                let t = expr[start..i].trim();
                if !t.is_empty() {
                    parts.push(t);
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    let t = expr[start..].trim();
    if !t.is_empty() {
        parts.push(t);
    }
    Ok(parts)
}

fn split_args(args_str: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = args_str.as_bytes();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut str_char = b'"';
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if b == str_char {
                in_str = false;
            }
            continue;
        }
        if b == b'"' || b == b'\'' || b == b'`' {
            in_str = true;
            str_char = b;
            continue;
        }
        match b {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b',' if depth == 0 => {
                out.push(args_str[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    if start <= bytes.len() && !args_str[start..].trim().is_empty() {
        out.push(args_str[start..].trim());
    }
    out
}

fn unquote(s: &str) -> Option<&str> {
    let s = s.trim();
    if (s.starts_with('"') && s.ends_with('"'))
        || (s.starts_with('\'') && s.ends_with('\''))
        || (s.starts_with('`') && s.ends_with('`'))
    {
        Some(&s[1..s.len() - 1])
    } else {
        None
    }
}

fn parse_call_parts(call: &str) -> Result<(&str, &str), ParseError> {
    let call = call.trim();
    let open = call
        .find('(')
        .ok_or_else(|| ParseError(format!("Expected function call: '{}'", call)))?;
    if !call.ends_with(')') {
        return Err(ParseError(format!("Missing closing ')': '{}'", call)));
    }
    let name = call[..open].trim();
    let args = &call[open + 1..call.len() - 1];
    Ok((name, args))
}

fn parse_call(call: &str, root: &str, cps: &mut Option<f64>) -> Result<Pattern, ParseError> {
    let (name, args) = parse_call_parts(call)?;
    match name {
        "s" | "sound" => {
            let inner = unquote(args).ok_or_else(|| ParseError("s() expects a string".into()))?;
            let offset = slice_offset(root, inner);
            parse_mini(inner, offset, false)
        }
        "note" | "n" => {
            let inner = unquote(args).ok_or_else(|| ParseError("note() expects a string".into()))?;
            let offset = slice_offset(root, inner);
            parse_mini(inner, offset, true)
        }
        "stack" => {
            let items = split_args(args)
                .into_iter()
                .map(|a| parse_expr(a, root, cps))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Pattern::Stack(items))
        }
        "cat" | "slowcat" => {
            let items = split_args(args)
                .into_iter()
                .map(|a| parse_expr(a, root, cps))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Pattern::Alt(items))
        }
        "seq" | "fastcat" => {
            let items = split_args(args)
                .into_iter()
                .map(|a| parse_expr(a, root, cps))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Pattern::Seq(items))
        }
        _ => Err(ParseError(format!("Unknown function: '{}'", name))),
    }
}

fn apply_method(pat: Pattern, method: &str, cps: &mut Option<f64>) -> Result<Pattern, ParseError> {
    let (name, args) = parse_call_parts(method)?;
    let arg = args.trim();
    match name {
        "fast" => {
            let v: f64 = arg.parse().map_err(|_| ParseError(format!("fast() expects number, got '{}'", arg)))?;
            Ok(Pattern::Fast(Box::new(pat), v))
        }
        "slow" => {
            let v: f64 = arg.parse().map_err(|_| ParseError(format!("slow() expects number, got '{}'", arg)))?;
            Ok(Pattern::Slow(Box::new(pat), v))
        }
        "rev" => Ok(Pattern::Rev(Box::new(pat))),
        "gain" => {
            let v: f32 = arg.parse().map_err(|_| ParseError(format!("gain() expects number, got '{}'", arg)))?;
            Ok(Pattern::MapGain(Box::new(pat), v))
        }
        "pan" => {
            let v: f32 = arg.parse().map_err(|_| ParseError(format!("pan() expects number, got '{}'", arg)))?;
            Ok(Pattern::MapPan(Box::new(pat), v))
        }
        "lpf" | "cutoff" => {
            let v: f32 = arg.parse().map_err(|_| ParseError(format!("lpf() expects number, got '{}'", arg)))?;
            Ok(Pattern::MapLpf(Box::new(pat), v))
        }
        "hpf" => {
            let v: f32 = arg.parse().map_err(|_| ParseError(format!("hpf() expects number, got '{}'", arg)))?;
            Ok(Pattern::MapHpf(Box::new(pat), v))
        }
        "s" | "sound" => {
            let inner = unquote(arg).ok_or_else(|| ParseError(".s() expects a string".into()))?;
            let snd = SoundType::from_str(inner)
                .ok_or_else(|| ParseError(format!("Unknown sound '{}'", inner)))?;
            Ok(Pattern::MapSound(Box::new(pat), snd))
        }
        "attack" => {
            let v: f32 = arg.parse().map_err(|_| ParseError(format!("attack() expects number, got '{}'", arg)))?;
            Ok(Pattern::MapAttack(Box::new(pat), v))
        }
        "decay" => {
            let v: f32 = arg.parse().map_err(|_| ParseError(format!("decay() expects number, got '{}'", arg)))?;
            Ok(Pattern::MapDecay(Box::new(pat), v))
        }
        "release" => {
            let v: f32 = arg.parse().map_err(|_| ParseError(format!("release() expects number, got '{}'", arg)))?;
            Ok(Pattern::MapRelease(Box::new(pat), v))
        }
        "cpm" => {
            let v: f64 = arg.parse().map_err(|_| ParseError(format!("cpm() expects number, got '{}'", arg)))?;
            *cps = Some((v / 60.0).clamp(0.05, 10.0));
            Ok(pat)
        }
        "cps" => {
            let v: f64 = arg.parse().map_err(|_| ParseError(format!("cps() expects number, got '{}'", arg)))?;
            *cps = Some(v.clamp(0.05, 10.0));
            Ok(pat)
        }
        _ => Err(ParseError(format!("Unknown method: '.{}()'", name))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_default_scratch_pattern() {
        let src = r#"// Press Ctrl+Enter to evaluate, Ctrl+. to stop
setcps(0.5)

stack(
  s("bd [hh hh] sd [hh bd]").gain(0.9),
  note("c2 ~ eb2 g2").s("saw").lpf(900).gain(0.45),
  note("<c4 eb4 g4 bb4>").s("fm").decay(0.25).gain(0.35)
)"#;
        let prog = compile_strudel(src).expect("scratch should compile");
        assert_eq!(prog.cps, Some(0.5));
        let evs = prog.pattern.query(0);
        assert!(!evs.is_empty(), "cycle 0 should produce events");
    }

    #[test]
    fn compiles_multiline_chain() {
        let src = "s(\"bd sd\")\n  .fast(2)\n  .gain(0.8)\nnote(\"c3 e3\")\n  .s(\"tri\")";
        let prog = compile_strudel(src).expect("multiline chain should compile");
        let evs = prog.pattern.query(0);
        assert_eq!(evs.len(), 6);
    }

    #[test]
    fn tracks_exact_source_spans() {
        let src = "// comment\nstack(\n  s(\"bd [hh sd]\"),\n  note(\"c4\")\n)";
        let prog = compile_strudel(src).expect("should compile");
        let evs = prog.pattern.query(0);
        let tokens: Vec<&str> = evs
            .iter()
            .filter_map(|ev| ev.span.map(|(s, e)| &src[s..e]))
            .collect();
        assert_eq!(tokens, vec!["bd", "hh", "sd", "c4"]);
    }
}
