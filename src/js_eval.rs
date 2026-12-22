use std::io::Write;
use std::process::{Command, Stdio};

use crate::pattern::{compile_strudel, CompiledProgram, Event, ParseError, Pattern, SoundType};

const PRELUDE_JS: &str = include_str!("strudel_prelude.js");

const RUNNER_JS: &str = r#"
const fs = require('fs');
const vm = require('vm');
const userCode = fs.readFileSync(0, 'utf8');

function preprocessStrudelLabels(src) {
  const KEYWORDS = new Set([
    'const', 'let', 'var', 'function', 'class', 'if', 'else', 'for', 'while',
    'do', 'switch', 'try', 'catch', 'finally', 'return', 'throw', 'import',
    'export', 'default', 'async', 'await', 'new', 'typeof', 'void', 'delete',
    'in', 'of', 'case', 'break', 'continue', 'debugger', 'with', 'yield'
  ]);
  const CONT_PREV = new Set([
    '=', '+', '-', '*', '/', '%', '&', '|', '^', '?', ':', ',', '.', '=>',
    '<', '>', '!', '~', '&&', '||', '??', '+=', '-=', '*=', '/='
  ]);
  const REGEX_PREV = new Set([
    null, '(', '[', '{', ',', ';', ':', '?', '=', '!', '&', '|', '^', '~',
    '+', '-', '*', '/', '%', '<', '>', '=>', '&&', '||', '??', 'return',
    'typeof', 'void', 'case', 'throw', 'delete', 'in', 'of', 'await', 'else'
  ]);

  const n = src.length;
  function skipWsAndComments(idx) {
    while (idx < n) {
      const c = src[idx];
      if (c === ' ' || c === '\t' || c === '\r' || c === '\n') {
        idx++;
      } else if (c === '/' && src[idx + 1] === '/') {
        idx += 2;
        while (idx < n && src[idx] !== '\n') idx++;
      } else if (c === '/' && src[idx + 1] === '*') {
        idx += 2;
        while (idx + 1 < n && !(src[idx] === '*' && src[idx + 1] === '/')) idx++;
        idx = Math.min(n, idx + 2);
      } else {
        break;
      }
    }
    return idx;
  }

  function nextNonWsStartsContinuation(idx) {
    const p = skipWsAndComments(idx);
    if (p >= n) return false;
    const ch = src[p];
    if (ch === '.' || ch === '?' || ch === ':' || ch === ',' || ch === ')' || ch === ']' || ch === '}') return true;
    const two = src.slice(p, p + 2);
    if (two === '&&' || two === '||' || two === '??' || two === '=>') return true;
    if ((ch === '+' || ch === '-' || ch === '*' || ch === '/' || ch === '%') && two !== '++' && two !== '--' && two !== '//' && two !== '/*') return true;
    return false;
  }

  let out = '';
  let i = 0;
  let depth = 0;
  const tmplStack = [];
  let atStmtStart = true;
  let prevTok = null;
  let activeLabel = null; // { name, muted, buf }

  function emit(s) {
    if (activeLabel) activeLabel.buf += s;
    else out += s;
  }

  function closeLabel() {
    if (!activeLabel) return;
    const body = activeLabel.buf.trim();
    if (activeLabel.muted) {
      out += body ? `void (false && (${body}\n));` : '';
    } else {
      out += body ? `__strudelChan(${JSON.stringify(activeLabel.name)}, (${body}\n));` : '';
    }
    activeLabel = null;
  }

  while (i < n) {
    const ch = src[i];

    // Template literal continuation after }
    if (tmplStack.length > 0 && tmplStack[tmplStack.length - 1] === depth && ch === '}') {
      tmplStack.pop();
      emit('}');
      i++;
      while (i < n) {
        const tc = src[i];
        if (tc === '\\') {
          emit(src.slice(i, i + 2));
          i += 2;
        } else if (tc === '`') {
          emit('`');
          i++;
          prevTok = '`';
          break;
        } else if (tc === '$' && src[i + 1] === '{') {
          emit('${');
          i += 2;
          tmplStack.push(depth);
          depth++;
          break;
        } else {
          emit(tc);
          i++;
        }
      }
      continue;
    }

    // Horizontal whitespace
    if (ch === ' ' || ch === '\t' || ch === '\r') {
      emit(ch);
      i++;
      continue;
    }

    // Newline
    if (ch === '\n') {
      emit('\n');
      i++;
      if (depth === 0) {
        const prevContinues = CONT_PREV.has(prevTok) || KEYWORDS.has(prevTok);
        if (!prevContinues && !nextNonWsStartsContinuation(i)) {
          closeLabel();
          atStmtStart = true;
          prevTok = null;
        }
      }
      continue;
    }

    // Line comment
    if (ch === '/' && src[i + 1] === '/') {
      const start = i;
      i += 2;
      while (i < n && src[i] !== '\n') i++;
      emit(src.slice(start, i));
      continue;
    }

    // Block comment
    if (ch === '/' && src[i + 1] === '*') {
      const start = i;
      i += 2;
      while (i + 1 < n && !(src[i] === '*' && src[i + 1] === '/')) i++;
      i = Math.min(n, i + 2);
      emit(src.slice(start, i));
      continue;
    }

    // Strings
    if (ch === '"' || ch === "'") {
      const q = ch;
      const start = i;
      i++;
      while (i < n) {
        if (src[i] === '\\') { i += 2; continue; }
        if (src[i] === q) { i++; break; }
        i++;
      }
      emit(src.slice(start, i));
      atStmtStart = false;
      prevTok = q;
      continue;
    }

    // Template literal
    if (ch === '`') {
      const start = i;
      i++;
      while (i < n) {
        if (src[i] === '\\') { i += 2; continue; }
        if (src[i] === '`') { i++; prevTok = '`'; break; }
        if (src[i] === '$' && src[i + 1] === '{') {
          i += 2;
          emit(src.slice(start, i));
          tmplStack.push(depth);
          depth++;
          prevTok = '${';
          break;
        }
        i++;
      }
      if (prevTok !== '${') {
        emit(src.slice(start, i));
        atStmtStart = false;
        prevTok = '`';
      }
      continue;
    }

    // Regex literal
    if (ch === '/' && REGEX_PREV.has(prevTok)) {
      const start = i;
      i++;
      let inClass = false;
      while (i < n) {
        if (src[i] === '\\') { i += 2; continue; }
        if (src[i] === '[') { inClass = true; i++; continue; }
        if (src[i] === ']') { inClass = false; i++; continue; }
        if (src[i] === '/' && !inClass) { i++; break; }
        if (src[i] === '\n') break;
        i++;
      }
      while (i < n && /[a-z]/i.test(src[i])) i++;
      emit(src.slice(start, i));
      atStmtStart = false;
      prevTok = 'regex';
      continue;
    }

    // Semicolon
    if (ch === ';') {
      if (depth === 0 && activeLabel) {
        closeLabel();
        i++;
        atStmtStart = true;
        prevTok = null;
        continue;
      }
      emit(';');
      i++;
      if (depth === 0) {
        atStmtStart = true;
        prevTok = null;
      } else {
        prevTok = ';';
      }
      continue;
    }

    // Brackets
    if (ch === '(' || ch === '[' || ch === '{') {
      depth++;
      emit(ch);
      i++;
      atStmtStart = false;
      prevTok = ch;
      continue;
    }
    if (ch === ')' || ch === ']' || ch === '}') {
      depth = Math.max(0, depth - 1);
      emit(ch);
      i++;
      atStmtStart = false;
      prevTok = ch;
      continue;
    }

    // Identifiers
    if (/[A-Za-z_$]/.test(ch)) {
      const start = i;
      i++;
      while (i < n && /[A-Za-z0-9_$]/.test(src[i])) i++;
      const ident = src.slice(start, i);

      if (atStmtStart && depth === 0 && !KEYWORDS.has(ident)) {
        const afterWs = skipWsAndComments(i);
        if (afterWs < n && src[afterWs] === ':' && src[afterWs + 1] !== ':') {
          closeLabel();
          activeLabel = {
            name: ident,
            muted: ident.startsWith('_'),
            buf: '',
          };
          i = afterWs + 1;
          atStmtStart = false;
          prevTok = ':';
          continue;
        }
      }

      emit(ident);
      atStmtStart = false;
      prevTok = ident;
      continue;
    }

    // Numbers
    if (/[0-9]/.test(ch)) {
      const start = i;
      while (i < n && /[0-9.xXbBoOeE_]/.test(src[i])) i++;
      emit(src.slice(start, i));
      atStmtStart = false;
      prevTok = 'num';
      continue;
    }

    // Multi-char operators
    const two = src.slice(i, i + 2);
    if (['=>', '&&', '||', '??', '++', '--', '+=', '-=', '*=', '/=', '==', '!=', '<=', '>='].includes(two)) {
      emit(two);
      i += 2;
      atStmtStart = false;
      prevTok = two;
      continue;
    }

    emit(ch);
    i++;
    atStmtStart = false;
    prevTok = ch;
  }

  closeLabel();
  return out;
}

try {
  const transformed = preprocessStrudelLabels(userCode);
  const result = vm.runInThisContext(transformed, { filename: 'pattern.strudel' });
  if (_cps !== null) {
    process.stdout.write('CPS ' + _cps + '\n');
  }
  for (const dir of _sampleDirs) {
    process.stdout.write('SDIR ' + dir.replace(/\r?\n/g, ' ') + '\n');
  }
  for (const line of _logs) {
    process.stdout.write('LOG ' + line.replace(/\r?\n/g, ' ') + '\n');
  }
  let finalPattern = _channels.length > 0 ? stack(..._channels) : result;
  if (_allTransforms.length > 0 && finalPattern instanceof Pattern) {
    for (const fn of _allTransforms) {
      finalPattern = fn(finalPattern);
    }
  }
  if (finalPattern instanceof Pattern) {
    const numCycles = 256;
    for (let c = 0; c < numCycles; c++) {
      process.stdout.write('C ' + c + '\n');
      const haps = finalPattern.query(c);
      for (const h of haps) {
        if (typeof h.hasOnset === 'function' && !h.hasOnset()) continue;
        const ctx = h.ctx || {};
        const snd = ctx.sound || (ctx.freq != null ? 'saw' : null);
        if (!snd) continue;
        const safeSnd = String(snd).trim().replace(/\s+/g, '_');
        if (!safeSnd) continue;
        const idx = Math.max(0, Math.floor(Number(ctx.sampleIndex) || 0));
        const freq = (ctx.freq != null && Number.isFinite(Number(ctx.freq))) ? Number(ctx.freq) : '-';
        const baseGain = Number.isFinite(Number(ctx.gain)) ? Number(ctx.gain) : 0.8;
        const postGain = Number.isFinite(Number(ctx.postgain)) ? Number(ctx.postgain) : 1.0;
        const gain = baseGain * postGain;
        const pan = Number.isFinite(Number(ctx.pan)) ? Number(ctx.pan) : 0.0;
        const lpf = (ctx.lpf != null && Number.isFinite(Number(ctx.lpf))) ? Number(ctx.lpf) : '-';
        const hpf = (ctx.hpf != null && Number.isFinite(Number(ctx.hpf))) ? Number(ctx.hpf) : '-';
        const att = Number.isFinite(Number(ctx.attack)) ? Number(ctx.attack) : 0.005;
        const dec = Number.isFinite(Number(ctx.decay)) ? Number(ctx.decay) : 0.15;
        const rel = Number.isFinite(Number(ctx.release)) ? Number(ctx.release) : 0.1;
        const beg = Number.isFinite(Number(ctx.begin)) ? Number(ctx.begin) : 0.0;
        const end = Number.isFinite(Number(ctx.sampleEnd)) ? Number(ctx.sampleEnd) : 1.0;
        const spd = Number.isFinite(Number(ctx.speed)) ? Number(ctx.speed) : 1.0;
        process.stdout.write(
          `E ${h.start} ${h.end} ${safeSnd} ${idx} ${freq} ${gain} ${pan} ${lpf} ${hpf} ${att} ${dec} ${rel} ${beg} ${end} ${spd}\n`
        );
      }
    }
  }
} catch (err) {
  process.stderr.write((err && err.stack ? err.stack : String(err)) + '\n');
  process.exit(1);
}
"#;

fn needs_js_runtime(src: &str) -> bool {
    let js_markers = [
        "function ",
        "function(",
        "const ",
        "let ",
        "var ",
        "=>",
        "if ",
        "if(",
        "for ",
        "for(",
        "while ",
        "while(",
        "samples(",
        "register(",
        "setCps(",
        "setCpm(",
        "setBpm(",
        "setbpm(",
        "slider(",
        "sine.",
        "cosine.",
        "saw.",
        "tri.",
        "rand.",
        "perlin.",
        "arrange(",
        "timeCat(",
        "choose(",
        "irand(",
        "pick(",
        "setGainCurve(",
        "hush(",
        "all(",
        "n(",
        "$:",
        "_:",
        ": ",
        ":\n",
        ":\r",
        "@",
        "|",
        "!",
        "?",
        "..",
        ".range(",
        ".rangex(",
        ".scale(",
        ".fmap(",
        ".innerJoin(",
        ".outerJoin(",
        ".join(",
        ".map(",
        ".filter(",
        ".forEach(",
        ".mask(",
        ".struct(",
        ".restart(",
        ".speed(",
        ".begin(",
        ".end(",
        ".jux(",
        ".every(",
        ".sometimes(",
        ".sometimesBy(",
        ".often(",
        ".rarely(",
        ".almostNever(",
        ".almostAlways(",
        ".never(",
        ".always(",
        ".degradeBy(",
        ".superimpose(",
        ".layer(",
        ".postgain(",
        ".ply(",
        ".room(",
        ".delay(",
        ".bank(",
        ".clip(",
        ".o(",
        ".orbit(",
        ".duck(",
        ".duckdepth(",
        ".duckattack(",
        ".chop(",
        ".slice(",
        ".splice(",
        ".loopAt(",
        ".fit(",
        ".punchcard(",
        ".pianoroll(",
        ".theme(",
        ".trans(",
        ".transpose(",
        ".ribbon(",
        ".seg(",
        ".segment(",
        ".euclid(",
        "console.log",
        "{",
        "}",
        "...",
    ];
    js_markers.iter().any(|m| src.contains(m))
}

pub fn evaluate_strudel(src: &str) -> Result<CompiledProgram, ParseError> {
    if !needs_js_runtime(src) {
        if let Ok(prog) = compile_strudel(src) {
            return Ok(prog);
        }
    }
    eval_via_node(src).or_else(|js_err| {
        if js_err.0.starts_with("Node.js not found") {
            compile_strudel(src)
        } else {
            Err(js_err)
        }
    })
}

fn eval_via_node(src: &str) -> Result<CompiledProgram, ParseError> {
    let script = format!("{PRELUDE_JS}\n{RUNNER_JS}");
    let mut cmd = Command::new("node");
    cmd.args(["-e", &script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| ParseError(format!("Node.js not found ({})", e)))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(src.as_bytes());
    }

    let output = child
        .wait_with_output()
        .map_err(|e| ParseError(format!("JS evaluation failed: {}", e)))?;

    if !output.status.success() {
        let err_str = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let concise = err_str.lines().take(8).collect::<Vec<_>>().join("\n");
        return Err(ParseError(if concise.is_empty() {
            "JavaScript evaluation error".to_string()
        } else {
            concise
        }));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut cps: Option<f64> = None;
    let mut logs: Vec<String> = Vec::new();
    let mut sample_dirs: Vec<String> = Vec::new();
    let mut cycles: Vec<Vec<Event>> = Vec::new();

    for line in stdout.lines() {
        if let Some(rest) = line.strip_prefix("CPS ") {
            cps = rest.trim().parse().ok();
        } else if let Some(rest) = line.strip_prefix("SDIR ") {
            sample_dirs.push(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("LOG ") {
            logs.push(rest.to_string());
        } else if line.starts_with("C ") {
            cycles.push(Vec::new());
        } else if let Some(rest) = line.strip_prefix("E ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 12 {
                let raw_snd = parts[2].to_lowercase();
                let snd = SoundType::from_str(&raw_snd).unwrap_or(SoundType::Tom);
                let sample_idx = parts[3].parse().unwrap_or(0);
                let ev = Event {
                    start: parts[0].parse().unwrap_or(0.0),
                    end: parts[1].parse().unwrap_or(1.0),
                    sound: snd,
                    sample_name: Some(raw_snd),
                    sample_index: sample_idx,
                    freq: if parts[4] == "-" { None } else { parts[4].parse().ok() },
                    gain: parts[5].parse().unwrap_or(0.8),
                    pan: parts[6].parse().unwrap_or(0.0),
                    lpf: if parts[7] == "-" { None } else { parts[7].parse().ok() },
                    hpf: if parts[8] == "-" { None } else { parts[8].parse().ok() },
                    attack: parts[9].parse().unwrap_or(0.005),
                    decay: parts[10].parse().unwrap_or(0.15),
                    release: parts[11].parse().unwrap_or(0.1),
                    begin: parts.get(12).and_then(|s| s.parse().ok()).unwrap_or(0.0),
                    sample_end: parts.get(13).and_then(|s| s.parse().ok()).unwrap_or(1.0),
                    speed: parts.get(14).and_then(|s| s.parse().ok()).unwrap_or(1.0),
                    span: None,
                };
                if let Some(last) = cycles.last_mut() {
                    last.push(ev);
                }
            }
        }
    }

    let pattern = if cycles.is_empty() {
        Pattern::Empty
    } else {
        Pattern::CycleTable(cycles)
    };

    Ok(CompiledProgram {
        pattern,
        cps,
        logs,
        sample_dirs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_user_block_arrange_js() {
        let src = r#"
samples('github:tidalcycles/dirt-samples')
setCps(140/60/4)
function blockArrange(patArr, modifiers = []) {
  return stack(
    ...patArr.map(([pat, maskPat]) => {
      pat = [pat].flat()
      return maskPat.fmap(m => {
       return stack(...pat.map(p => {
         if (m == 0) {
           return
         }
         const ms = m.toString()
         let newPat = p
         if (ms.includes('R')){
           newPat = newPat.restart(1)
         }
         if (ms.includes('B')) {
           newPat = newPat.rev().speed(-1)
         }
         modifiers.forEach(([mod, callback]) => {
          if (mod(ms)) {
           newPat = callback(newPat)
         }
         })
         return newPat
       }).filter(Boolean))
      }).innerJoin()
    }).flat()
  )
}

blockArrange([
  [s("bd sd"), n("1 0 R B")]
])
"#;
        let prog = evaluate_strudel(src).expect("blockArrange + samples() JS should evaluate cleanly");
        let evs = prog.pattern.query(0);
        assert!(!evs.is_empty(), "blockArrange should produce events");
    }

    #[test]
    fn evaluates_full_fail_safe_track_and_labels() {
        let src = r#"
/* @title Fail-safe */
function blockArrange(patArr, modifiers = []) {
  return stack(
    ...patArr.map(([pat, maskPat]) => {
      pat = [pat].flat()
      return maskPat.fmap(m => {
       return stack(...pat.map(p => {
         if (m == 0) {
           return
         }
         const ms = m.toString()
         let newPat = p
         if (ms.includes('R')){
           newPat = newPat.restart(1)
         }
         if (ms.includes('B')) {
           newPat = newPat.rev().speed(-1)
         }
         modifiers.forEach(([mod, callback]) => {
          if (mod(ms)) {
           newPat = callback(newPat)
         }
         })
         return newPat
       }).filter(Boolean))
      }).innerJoin()
    }).flat()
  )
}

samples('github:tidalcycles/dirt-samples')
setCps(140/60/4)

const Structures = [
  "{~}",
  "x*4",
]
const beat = 01
const energy = slider(10000, 300, 10000)

const kick =  s("tech:5").duck(2).postgain(5.5).duckdepth(1).duckattack("0.15:0.25").hpf(75).speed(0.5).end(0.2).struct(pick(Structures, beat))
const clap = s(" [ ~ cp]").bank("[KorgDDM110, RolandTR707]").speed(0.8).postgain(0.2).end(0.5).fast(2)
const hhc =  s("{hh*16}%1").postgain(0.35).room(0.5).bank("RolandTR808").lpf(10000).speed(1).end(0.1).distort(1).gain(0.5).o(2)
const hhc2 =  s("{hh*16}%1").postgain(0.2).room(0.5).bank("ace").lpf(5000).speed(0.7).end(0.2).distort(1).gain(0.4).o(2).jux(rev)
const hho =   s("~ hh").bank("RolandTR808").speed(0.5).gain(0.7).fast(4).room(0).o(2)
const perc =  s("psr:[2|12|24|25]".fast(8)).hpf(2000).speed(1).gain(0.25).ply(2).o(2).lpf(energy).jux(rev)
const breaks =  s("breaks165").gain(0.5).loopAt(1).chop(16).fit().o(2).jux(rev)
const fx = s("fx").struct("- x".fast(4)).gain(2).end(0.5)

const lead = n(irand("6").seg(8).slow(2)).scale("c#4:minor:pentatonic")
  .fast("[8]").slow(4).trans("[12,0]")
  .sound("[supersaw, square]").delay(0.1)
  .room(1).rfade(30)
  .lpf(slider(4000, 300, 4000))
  .almostNever(mask(0)).postgain(0.3).ribbon("<4 5>".slow(2), 1).o(2)

const bassline = note("{c#3@3 a2@2 e2@3 c#3@0.5 f#2@2.5 a2@2 e2@3}%8"
  .seg(16).slow(2))
  .trans("[0, -12]")
  .rarely(trans("12"))
  .distort(2)
  .sound("[supersaw, square]")
  .postgain(0.18)
  .lpf(energy).o(2)

const chops = s("CHOPS").clip(1).note("c2").postgain(0.6)
  .jux(rev).room(0.5).delay(1).lpf(slider(3000, 300, 3000))
.slice(16, "[0|1|2|3|4|5|6|7|8|9|10|11|12|13|14|15]".fast(4)).ply(2).o(2)

const bg_vox = s("BG_VOX").loopAt(8).chop(4).clip(1).o(2).postgain(1)
const gang = s("GANG_VOX").loopAt(8).chop(16).clip(1).o(2).postgain(1.5)
const verse1 = s("VERSE1").loopAt(16).slice(2, "1 0".slow(16)).chop(16).clip(1).o(2).postgain(1)
const verse2 = s("VERSE2").loopAt(16).slice(2, "1 0".slow(16)).chop(16).clip(1).o(2).postgain(1)

_$: blockArrange(
  [
    [[kick],       "<0@7.5 0@0.5 1@8 1@7 0 1@8 1@8 0@0.25 1@7.75 1@7 0                       0@8 0@8 0@8   1@8 1@7.5 0@0.5 1@8 1@7 0@0 1@8 0@100>"],
    [[clap],       "<W@7.5 0@0.5 1@8 1@8   0@2 0@2 0@2 0@2 0@2 0@2 0@2 0@2 0@0.25 1@7.75 1@8 0@8 0@8 Z@7 0 1@8 1@8 1@8 1@8 0@100>"],
    [[perc],       "<0@7.5 0@0.5 1@8 1@8   0@2 1@2 0@2 1@2 0@2 1@2 0@2 1@2 0@0.25 1@7.75 1@8 0@8 0@8 Z@7 0 1@8 1@8 1@8 1@8 Y@8 0@100>"],
    [[hhc],        "<0@7.5 0@0.5 1@8 1@8   0@2 1@2 0@2 1@2 0@2 1@2 0@2 1@2 0@0.25 1@7.75 1@8 0@8 Y@8 Z@7 0 1@8 1@8 1@8 1@8 0@100>"],
    [[hho],        "<X@7.5 0@0.5 1@8 1@8   0@2 0@2 0@2 0@2 0@2 0@2 0@2 Z@2 0@0.25 1@7.75 1@8 0@8 Y@8 Z@7 0 1@8 1@8 1@8 1@8 0@100>"],
    [[fx],         "<0@7.5 0@0.5 0@8 0@8   0@2 0@2 0@2 0@2 0@2 0@2 0@2 0@2 1@0.25 0@128 0@100>"],
    [[lead],       "<V@4 X@3.5 Y@0.5 0@8 0@8 0@8 0@8 0@8 0@8 0@8 0@8>"],
    [[bg_vox],     "<0@8 1@7.5 1@0.5 1@8 0@8         0@8 0@8 0@8 X@8 Y@8 W@7.5 1@0.5 1@8 1@8   1@8 1@8 0@100>"],
    [[chops],      "<S 0@3 S 0@3   0@8 0@8 0@8 0@2 W@2 0@2     X@2 0@2 Y@2 0@2 Z@2 0@2 1@2 0@2 1@2 0@2 0@32  1@2 0@2 1@2 1@100>"],
    [[verse1],    "<0@8 0@8 0@8 1@8 1@8 0@8 0@8 0@8    0@1000>"],
    [[verse2],    "<0@8 0@8 0@8 0@8 0@8 1@8 1@8                0@8 X@8 Y@8 0@8 0@8 0@8 0@8 0@100         0@8 0@8   0@8 0@8 0@100>"],
    [[gang],       "<0@8 0@8 0@8 0@8 0@8 0@8 0@8                W@8 X@8 Y@8 0@8 0@8 Y@8 Z@8 0@100>"],
    [[bassline],   "<V@4 W@3.5 0@0.5 1@8 1@8 W@8 W@8 0@0.25 Z@7.75 Z@8 W@8 X@8 Y@7.5 0@0.5 1@8 1@8 1@8 1@8 Y@8 W@100>"],
  ],
  [[(m) => m.includes('S') , (x) => x.lpf(1000)],
   [(m) => m.includes('T') , (x) => x.hpf(600)],
   [(m) => m.includes('G') , (x) => x.ply(4)],
   [(m) => m.includes('V') , (x) => x.lpf(200)],
   [(m) => m.includes('W') , (x) => x.lpf(500)],
   [(m) => m.includes('X') , (x) => x.lpf(1000)],
   [(m) => m.includes('Y') , (x) => x.lpf(2500)],
   [(m) => m.includes('Z') , (x) => x.lpf(5000)],
   [(m) => m.includes('A') , (x) => x.room(0.75)],
  ]
)
// ^ this is the whole song structure

.punchcard({vertical:true})
// ^comment this out if you dont want to see the punchcard

.theme("bluescreen")

DRUMS: stack (
  s("tech:5").duck(2).postgain(5.5).duckdepth(0.9).duckattack("0.15:0.25").hpf(75).speed(0.5).end(0.2).struct(pick(Structures, beat)),
  s(" [ ~ cp]").bank("[KorgDDM110, RolandTR707]").speed(0.8).postgain(0.2).end(0.5).fast(2),
  s("~ hh").bank("RolandTR808").speed(0.5).gain(0.7).fast(4).room(0).o(2),
)

_LEAD: n(irand("6").seg(8).slow(2)).scale("c#4:minor:pentatonic")
  .fast("[8]").slow(4).trans("[12,0]")
  .sound("[supersaw, square]").delay(0.1)
  .room(1).rfade(30)
  .lpf(slider(4000, 300, 4000))
  .almostNever(mask(0)).postgain(0.3).ribbon("<4 5>".slow(2), 1).o(2)

BASSLINE: note("{c#3@3 a2@2 e2@3 c#3@0.5 f#2@2.5 a2@2 e2@3}%8"
  .seg(16).slow(2)).trans("[0, -12]").rarely(trans("12"))
  .sound("[supersaw, square]").distort(2)
  .postgain(0.18).hpf(150).lpf(energy).o(2)

CHOPS: s("CHOPS").clip(1).note("c2").distort(1).postgain(0.1)
  .jux(rev).room(0.5).delay(1).lpf(slider(3000, 300, 3000))
.slice(16, "[0|1|2|3|4|5|6|7|8|9|10|11|12|13|14|15]".fast(4)).ply(2).o(2)

_BG_VOX: s("BG_VOX").loopAt(8).chop(4).clip(1).o(2).postgain(1)
_GANG_VOX: s("GANG_VOX").loopAt(8).chop(16).clip(1).o(2).postgain(1.5)
_VERSE1: s("VERSE1").loopAt(16).slice(2, "1 0".slow(16)).chop(16).clip(1).o(2).postgain(1)
_VERSE2: s("VERSE2").loopAt(16).slice(2, "1 0".slow(16)).chop(16).clip(1).o(2).postgain(1)
"#;
        let prog = evaluate_strudel(src).expect("Full Fail-safe track should evaluate without errors");
        assert!((prog.cps.unwrap() - (140.0 / 60.0 / 4.0)).abs() < 1e-6);
        let evs = prog.pattern.query(0);
        // Should contain DRUMS (4 kicks, 2 claps, 4 hh), BASSLINE (supersaw+square * 2 octaves * 8 notes), CHOPS (jux * 4 slices * ply 2)
        assert!(evs.iter().any(|e| e.sample_name.as_deref() == Some("tech")), "DRUMS kick should play");
        assert!(evs.iter().any(|e| e.sample_name.as_deref() == Some("chops")), "CHOPS should play");
        assert!(evs.iter().any(|e| e.sample_name.as_deref() == Some("supersaw") && e.freq.is_some()), "BASSLINE should play with freq");
        // Muted _VERSE1/_BG_VOX should NOT play
        assert!(!evs.iter().any(|e| e.sample_name.as_deref() == Some("verse1")));
        assert!(!evs.iter().any(|e| e.sample_name.as_deref() == Some("bg_vox")));
    }

    #[test]
    fn evaluates_scale_polymeter_struct_and_slicing() {
        // Scale mapping: C4 minor pentatonic degree 0 = C4 (~261.63 Hz), degree 1 = Eb4 (~311.13 Hz)
        let prog = evaluate_strudel(r#"n("0 1").scale("c4:minor:pentatonic").sound("saw")"#).unwrap();
        let evs = prog.pattern.query(0);
        assert_eq!(evs.len(), 2);
        assert!((evs[0].freq.unwrap() - 261.625).abs() < 0.5);
        assert!((evs[1].freq.unwrap() - 311.127).abs() < 0.5);

        // struct("x*4") produces 4 kicks per cycle
        let prog_k = evaluate_strudel(r#"s("tech:5").struct("x*4")"#).unwrap();
        assert_eq!(prog_k.pattern.query(0).len(), 4);

        // struct("{~}") produces 0 kicks
        let prog_rest = evaluate_strudel(r#"s("tech:5").struct("{~}")"#).unwrap();
        assert_eq!(prog_rest.pattern.query(0).len(), 0);

        // String prototype + pipe choice + sample colon pattern
        let prog_p = evaluate_strudel(r#"s("psr:[2|12|24|25]".fast(4))"#).unwrap();
        let evs_p = prog_p.pattern.query(0);
        assert_eq!(evs_p.len(), 4);
        assert!(evs_p.iter().all(|e| e.sample_name.as_deref() == Some("psr")));
        assert!(evs_p.iter().all(|e| [2, 12, 24, 25].contains(&e.sample_index)));

        // Slice + ply
        let prog_sl = evaluate_strudel(r#"s("chops").slice(4, "0 2").ply(2)"#).unwrap();
        let evs_sl = prog_sl.pattern.query(0);
        assert_eq!(evs_sl.len(), 4);
        assert!((evs_sl[0].begin - 0.0).abs() < 1e-6);
        assert!((evs_sl[0].sample_end - 0.25).abs() < 1e-6);
        assert!((evs_sl[2].begin - 0.5).abs() < 1e-6);
        assert!((evs_sl[2].sample_end - 0.75).abs() < 1e-6);
    }

    #[test]
    fn evaluates_unmuted_block_arrange_section_timing() {
        let src = r#"
const Structures = ["{~}", "x*4"]
const beat = 01
const kick = s("tech:5").struct(pick(Structures, beat))
const lead = n(irand("6").seg(8).slow(2)).scale("c#4:minor:pentatonic").sound("[supersaw, square]")
function blockArrange(patArr, modifiers = []) {
  return stack(
    ...patArr.map(([pat, maskPat]) => {
      pat = [pat].flat()
      return maskPat.fmap(m => {
       return stack(...pat.map(p => {
         if (m == 0) return
         const ms = m.toString()
         let newPat = p
         modifiers.forEach(([mod, callback]) => {
           if (mod(ms)) newPat = callback(newPat)
         })
         return newPat
       }).filter(Boolean))
      }).innerJoin()
    }).flat()
  )
}

$: blockArrange(
  [
    [[kick], "<0@7.5 0@0.5 1@8 1@7 0 1@8 1@8 0@0.25 1@7.75>"],
    [[lead], "<V@4 X@3.5 Y@0.5 0@8>"],
  ],
  [
    [(m) => m.includes('V'), (x) => x.lpf(200)],
    [(m) => m.includes('X'), (x) => x.lpf(1000)],
    [(m) => m.includes('Y'), (x) => x.lpf(2500)],
  ]
)
.punchcard({vertical:true})
.theme("bluescreen")
"#;
        let prog = evaluate_strudel(src).unwrap();
        // Cycle 0: no kicks, lead has lpf 200
        let c0 = prog.pattern.query(0);
        assert!(!c0.iter().any(|e| e.sample_name.as_deref() == Some("tech")));
        assert!(c0.iter().any(|e| e.lpf == Some(200.0)));

        // Cycle 7: lead transitions from X (lpf 1000) to Y (lpf 2500) at t=0.5
        let c7 = prog.pattern.query(7);
        assert!(c7.iter().any(|e| e.start < 0.5 && e.lpf == Some(1000.0)));
        assert!(c7.iter().any(|e| e.start >= 0.5 && e.lpf == Some(2500.0)));

        // Cycle 8: 4 kicks
        let c8 = prog.pattern.query(8);
        assert_eq!(c8.iter().filter(|e| e.sample_name.as_deref() == Some("tech")).count(), 4);

        // Cycle 40: 0@0.25 1@7.75 -> 3 kicks (0.25, 0.5, 0.75)
        let c40 = prog.pattern.query(40);
        let k40: Vec<f64> = c40.iter().filter(|e| e.sample_name.as_deref() == Some("tech")).map(|e| e.start).collect();
        assert_eq!(k40.len(), 3);
        assert!((k40[0] - 0.25).abs() < 1e-6);
    }
}
