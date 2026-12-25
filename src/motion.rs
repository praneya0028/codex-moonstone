//! All movement. It rides on the frames Codex already draws while it works, plus a few short moments of our own.

use std::collections::HashMap;

use crate::color::{Color, Theme};
use crate::grid::Cell;
use crate::sprite::{CORE_BLINK, CORE_BOOT, CORE_TURN, Eyes, PULSE_LEVELS, PULSE_TURN, Pose};

const STEP: i64 = 33;
const COMET_MS: f64 = 2600.0;
const COMET_TAIL: f64 = 34.0;
const COMET_HEAD: f64 = 9.0;
const SETTLE_MS: i64 = 480;
const REVEAL_MS: f64 = 240.0;
const WAKE_MS: i64 = 900;
const FADE_MS: i64 = 260;
/// For the first part of that time a letter is still a sign.
const SIGN: f64 = 0.13;
/// A letter takes this long to flow in, and all that come at once not longer than that.
const LETTER_MS: f64 = 3.0;
const LUMP_MS: i64 = 200;
/// The energy on the track: rows a second, how long its tail is, and the rows between two of them.
const FLOW_SPEED: f64 = 20.0;
const FLOW_TAIL: f64 = 7.0;
const FLOW_APART: f64 = 26.0;
const DONE_SPEED: f64 = 85.0;
const DONE_TAIL: f64 = 22.0;
const NAME_MS: i64 = 3000;
/// The phases of the moon, from new to full and back.
const SPINNER: [char; 8] = ['○', '◔', '◑', '◕', '●', '◕', '◑', '◔'];
const PHASE_MS: i64 = 140;
/// How long the light needs to cross the avatar, with a pause after it.
const GLEAM_MS: f64 = 2300.0;
/// The line above the input glows where you type.
const TYPED_MS: i64 = 420;
const TYPED_WIDTH: f64 = 7.0;
/// It smiles for a moment when the work is done.
const HAPPY_MS: i64 = 1500;
const JUST_MS: i64 = 1000;
/// Pictures change on these beats, all of them at once: a terminal draws everything again for each new one.
const BEAT: i64 = STEP * 3;
const WAVE_BEAT: i64 = STEP * 2;
/// How far its mouth is open, step by step, and how much text has to arrive for it to speak.
const MOUTH: [u8; 8] = [1, 3, 2, 0, 2, 3, 1, 2];
const SPEAKS: f64 = 0.04;
/// So many new letters at once make the wave as high as it gets, and in this time it falls to half.
const ENERGY_FULL: f64 = 160.0;
const ENERGY_HALF_MS: f64 = 260.0;
/// The large reactor: how long it starts, turns, slows down, and the time of one step.
const CORE_START_MS: i64 = 1100;
const CORE_TURNS_MS: i64 = 5000;
const CORE_TYPED_MS: i64 = 1000;
const KEY_FIRST_MS: i64 = 350;
const CORE_SLOWS_MS: f64 = 900.0;
const CORE_STEP_MS: f64 = 66.0;
/// A message you send rolls out from left to right.
const SENT_MS: f64 = 260.0;

const SIGNS: [char; 12] = ['/', '=', '+', '<', '>', '-', ':', '.', '|', '\\', '*', '~'];

const VERBS: [(&str, &str); 20] = [
    ("Forging", "Forged"),
    ("Weaving", "Wove"),
    ("Composing", "Composed"),
    ("Orbiting", "Orbited"),
    ("Tuning", "Tuned"),
    ("Crafting", "Crafted"),
    ("Mapping", "Mapped"),
    ("Refining", "Refined"),
    ("Shaping", "Shaped"),
    ("Charting", "Charted"),
    ("Distilling", "Distilled"),
    ("Assembling", "Assembled"),
    ("Polishing", "Polished"),
    ("Sculpting", "Sculpted"),
    ("Synthesizing", "Synthesized"),
    ("Navigating", "Navigated"),
    ("Brewing", "Brewed"),
    ("Engineering", "Engineered"),
    ("Illuminating", "Illuminated"),
    ("Harmonizing", "Harmonized"),
];

type Line = Vec<char>;

struct Flow {
    rows: Vec<Line>,
    born: Vec<Vec<i64>>,
}

#[derive(Default)]
pub struct Motion {
    /// For people who prefer no movement. Colors stay, nothing travels, fades or blinks.
    pub still: bool,
    pub now: i64,
    pub until: i64,
    woke_at: Option<i64>,
    working_since: Option<i64>,
    /// A question or another view covers the input box, so nobody can see whether the work goes on.
    on_hold: bool,
    settled_at: i64,
    panel: (String, i64),
    verb: usize,
    /// The verb of each finished line, and when it was finished here.
    names: HashMap<String, (usize, Option<i64>)>,
    flow: Option<Flow>,
    /// When the last letter that has arrived is on the screen.
    flows_until: i64,
    /// The column of the cursor, and when it last moved.
    cursor: Option<usize>,
    typed_at: i64,
    /// When a key was pressed.
    pub key_at: i64,
    /// How much new text has just arrived, from 0 to 1.
    energy: f64,
    /// How loud you are while the microphone is open, from 0 to 1.
    pub hearing: Option<f64>,
    /// Your assistant is speaking.
    pub talking: bool,
    /// The large reactor: when it started, how far it has turned and until when it keeps turning.
    core_since: Option<i64>,
    core_turned: f64,
    core_until: i64,
    /// When the companion left it to stand next to the title.
    moved_at: Option<i64>,
}

impl Motion {
    pub fn tick(&mut self, now: i64) {
        let before = self.now;
        self.now = now / STEP * STEP;
        let passed = (self.now - before).clamp(0, 100) as f64;
        self.energy *= 0.5f64.powf(passed / ENERGY_HALF_MS);
        if let Some(since) = self.core_since {
            let speed = ((self.core_until - self.now) as f64 / CORE_SLOWS_MS).clamp(0.0, 1.0);
            if self.now - since > CORE_START_MS && !self.is_typing() {
                let step = if self.is_going() { BEAT as f64 } else { CORE_STEP_MS };
                self.core_turned += passed * speed / step;
            }
        }
    }

    pub fn keep(&mut self, ms: i64) {
        self.until = self.until.max(self.now + ms);
    }

    pub fn is_busy(&self) -> bool {
        self.working_since.is_some()
    }

    /// `on` is unknown while something covers the input box. The work is not over then, only out of sight.
    pub fn work(&mut self, on: Option<bool>) {
        self.on_hold = on.is_none();
        match on {
            Some(true) if self.working_since.is_none() => {
                self.working_since = Some(self.now);
                self.verb = (self.now / 1000) as usize % VERBS.len();
            }
            Some(false) if self.working_since.take().is_some() => {
                self.settled_at = self.now;
                self.keep(HAPPY_MS + 100);
            }
            _ => {}
        }
    }

    pub fn is_going(&self) -> bool {
        self.going().is_some()
    }

    /// Since when Codex works where you can see it.
    fn going(&self) -> Option<i64> {
        self.working_since.filter(|_| !self.on_hold)
    }

    pub fn verb(&self) -> &'static str {
        VERBS[self.verb].0
    }

    pub fn spinner(&self) -> char {
        if self.still { SPINNER[2] } else { SPINNER[(self.now / PHASE_MS) as usize % SPINNER.len()] }
    }

    pub fn shimmer(&self, theme: &Theme, x: usize) -> Color {
        let turn = if self.still { 0.0 } else { self.now as f64 / 1900.0 };
        theme.glow(turn - x as f64 / 26.0)
    }

    /// The finished line keeps the verb it was working under. Older chats get one from the line itself, so it never changes.
    /// Also tells how much it still glows.
    pub fn done(&mut self, line: String) -> (&'static str, f64) {
        let ours = self.is_busy() || (self.settled_at > 0 && self.now - self.settled_at < NAME_MS);
        let (verb, now) = (self.verb, self.now);
        let &mut (pick, born) = self.names.entry(line).or_insert_with_key(|line| {
            let sum = line.chars().fold(0u32, |sum, ch| sum.wrapping_mul(31).wrapping_add(ch as u32));
            if ours { (verb, Some(now)) } else { (sum as usize % VERBS.len(), None) }
        });
        let glow = born.filter(|_| !self.still).map_or(0.0, |born| (1.0 - (now - born) as f64 / HAPPY_MS as f64).max(0.0));
        (VERBS[pick].1, glow)
    }

    /// A light travels along the line above the input while Codex works. The whole line glows once when it is done.
    pub fn rule(&self, theme: &Theme, x: usize, width: usize, color: Color) -> Cell {
        if self.still {
            return Cell::of('─').fg(color);
        }
        let x = x as f64;
        if let Some(since) = self.going() {
            let turn = ((self.now - since) as f64 % COMET_MS) / COMET_MS;
            let head = ease((turn / 0.86).min(1.0)) * (width as f64 + COMET_TAIL);
            let behind = head - x;
            if !(0.0..=COMET_TAIL).contains(&behind) {
                return Cell::of('─').fg(color);
            }
            let light = theme.glow(x / 60.0 + self.now as f64 / 2400.0);
            let line = if behind < COMET_HEAD { '━' } else { '─' };
            return Cell::of(line).fg(color.mix(light, (1.0 - behind / COMET_TAIL).powf(1.3)));
        }
        let left = 1.0 - (self.now - self.settled_at) as f64 / SETTLE_MS as f64;
        let glowing = left > 0.0 && left <= 1.0;
        Cell::of('─').fg(if glowing { color.mix(theme.glow(x / 60.0), left * 0.9) } else { self.near_cursor(theme, x, color) })
    }

    /// A soft light on the lines follows your typing.
    pub fn near_cursor(&self, theme: &Theme, x: f64, color: Color) -> Color {
        let fresh = 1.0 - (self.now - self.typed_at) as f64 / TYPED_MS as f64;
        let Some(cursor) = self.cursor.filter(|_| fresh > 0.0 && fresh <= 1.0 && !self.is_busy()) else { return color };
        let near = (-((x - cursor as f64) / TYPED_WIDTH).powi(2)).exp() * fresh;
        if near < 0.03 { color } else { color.mix(theme.glow(cursor as f64 / 60.0 + x / 90.0), near) }
    }

    /// A new question draws its line from left to right.
    pub fn reveal(&mut self, key: &str) -> f64 {
        if self.panel.0 != key {
            self.panel = (key.to_string(), self.now);
            if !key.is_empty() {
                self.keep(REVEAL_MS as i64);
            }
        }
        if self.still { 1.0 } else { ((self.now - self.panel.1) as f64 / REVEAL_MS).min(1.0) }
    }

    /// The avatar opens its eyes and light runs over the title once, when the session starts.
    pub fn wake(&mut self) -> f64 {
        let at = *self.woke_at.get_or_insert(self.now);
        if at == self.now {
            self.keep(WAKE_MS);
        }
        if self.still { 1.0 } else { ((self.now - at) as f64 / WAKE_MS as f64).min(1.0) }
    }

    /// How bright the avatar shines on this diagonal, from 0 to 1.
    pub fn gleam(&self, diagonal: usize) -> f64 {
        let Some(since) = self.going() else { return 0.0 };
        let turn = (self.now - since) as f64 % GLEAM_MS / GLEAM_MS;
        let head = turn * 34.0 - 3.0;
        (1.0 - (diagonal as f64 - head).abs() / 2.4).max(0.0)
    }

    /// It floats up and down while Codex works and jumps twice when the work is done.
    pub fn lift(&self) -> usize {
        let done = self.now - self.settled_at;
        match self.going() {
            _ if self.still => 0,
            Some(since) => ((self.now - since) / 640 % 2) as usize,
            None if self.settled_at > 0 && (0..SETTLE_MS).contains(&done) => (done / 120 % 2 == 0) as usize,
            None => 0,
        }
    }

    pub fn step(&self) -> usize {
        self.going().map_or(0, |since| ((self.now - since) / 210) as usize)
    }

    /// Where it looks: around while Codex works, at your cursor while you type.
    pub fn look(&self) -> isize {
        match self.going() {
            _ if self.still => 0,
            Some(since) => [0, 0, 1, 1, 0, -1][((self.now - since) / 900 % 6) as usize],
            None => (self.cursor.is_some_and(|x| x > 24)) as isize,
        }
    }

    pub fn blink(&self) -> bool {
        self.is_going() && !self.still && self.now % 2600 < 160
    }

    /// Letters settle from left to right when the session starts, like a display that locks on.
    pub fn lock_on(&self, theme: &Theme, cells: &mut [Cell], row: usize, wake: f64) {
        if self.still {
            return;
        }
        let head = (wake * 1.45 - row as f64 * 0.1) * (cells.len() as f64 + 12.0);
        for (i, cell) in cells.iter_mut().enumerate() {
            let behind = head - i as f64;
            if behind >= 8.0 || (cell.width == 1 && cell.is(' ')) {
                continue;
            }
            *cell = if behind < 0.0 || cell.width != 1 {
                Cell::default()
            } else {
                Cell::of(SIGNS[(i * 7 + row * 13 + (self.now / STEP) as usize) % SIGNS.len()]).fg(theme.glow(i as f64 / 40.0))
            };
        }
    }

    /// Which picture of the large reactor is due. It turns for a while and whenever you type, then it rests and costs nothing.
    pub fn core(&mut self, ready: bool) -> Option<usize> {
        if !ready {
            self.keep(STEP * 3);
            return None;
        }
        if self.still {
            return Some(CORE_BOOT);
        }
        let since = *self.core_since.get_or_insert_with(|| {
            self.core_until = self.now + CORE_START_MS + CORE_TURNS_MS;
            self.now
        });
        // It never rests while something goes on.
        if self.is_going() || self.talking || self.hearing.is_some() {
            self.core_until = self.core_until.max(self.now + CORE_TYPED_MS);
        }
        if self.now < self.core_until {
            self.keep(STEP * 3);
        }
        let start = ((self.now - since) * CORE_BOOT as i64 / CORE_START_MS) as usize;
        let mut step = self.core_turned as usize % CORE_TURN;
        // It never comes to rest with its eyes closed.
        if self.now >= self.core_until && CORE_BLINK.contains(&step) {
            step = CORE_BLINK.end;
        }
        Some(if start < CORE_BOOT { start } else { CORE_BOOT + step })
    }

    /// A letter never waits behind a large picture, so it only turns in the pauses.
    pub fn is_typing(&self) -> bool {
        self.now - self.key_at < KEY_FIRST_MS
    }

    /// The reactor is still being drawn.
    pub fn look_again(&mut self) {
        self.keep(STEP * 3);
    }

    /// What had to wait is drawn when you stop typing, also when Codex draws nothing more.
    pub fn follow_up(&mut self) {
        self.until = self.until.max(self.key_at + KEY_FIRST_MS + STEP * 3);
    }

    /// How far its start is, for the words around it.
    pub fn core_start(&self) -> f64 {
        if self.still { 1.0 } else { self.core_since.map_or(0.0, |since| ((self.now - since) as f64 / (CORE_START_MS as f64 * 1.3)).min(1.0)) }
    }

    /// The work ended only a moment ago.
    pub fn just_ended(&self, now: i64) -> bool {
        self.settled_at > 0 && now - self.settled_at < JUST_MS
    }

    /// How bright the track is in this row, from 0 to 1. Energy runs down along it while Codex works.
    pub fn flow(&self, y: usize) -> f64 {
        if self.still {
            return 0.0;
        }
        let Some(since) = self.going() else {
            // Once it is done, light runs through all of it.
            let behind = (self.now - self.settled_at) as f64 / 1000.0 * DONE_SPEED - y as f64;
            return if self.settled_at > 0 && (0.0..DONE_TAIL).contains(&behind) { 1.0 - behind / DONE_TAIL } else { 0.0 };
        };
        let head = (self.now - since) as f64 / 1000.0 * FLOW_SPEED;
        let behind = (head - y as f64).rem_euclid(FLOW_APART);
        (1.0 - behind / FLOW_TAIL).max(0.0)
    }

    /// What a letter looks like in its first moment: always the same sign in the same place, so it never flickers.
    pub fn sign(&self, y: usize, x: usize, age: f64) -> Option<char> {
        (age < SIGN && !self.still).then(|| SIGNS[(x * 7 + y * 13) % SIGNS.len()])
    }

    /// When Codex began to work on this.
    pub fn since(&self) -> Option<i64> {
        self.working_since
    }

    /// A light that runs along a line, from 0 at its start to 1 at its end.
    pub fn sweep(&self, at: f64) -> f64 {
        if self.still {
            return 0.0;
        }
        let head = (self.now as f64 / 1500.0).fract() * 1.5 - 0.25;
        (1.0 - (at - head).abs() / 0.16).max(0.0)
    }

    /// The reactor powers up again, in another place.
    pub fn restart_core(&mut self) {
        self.core_since = None;
    }

    pub fn is_in_core(&self) -> bool {
        self.core_since.is_some() && self.moved_at.is_none()
    }

    /// The companion moves from the reactor to the title, or back. A new chat starts it again.
    pub fn move_companion(&mut self, in_core: bool, chat_is_empty: bool) {
        if in_core {
            self.moved_at = None;
        } else if self.core_since.is_some() && self.moved_at.is_none() {
            self.moved_at = Some(self.now);
            self.keep(WAKE_MS);
        }
        if !in_core && !chat_is_empty {
            self.core_since = None;
        }
    }

    /// The live wave: how much happens and where it is in its turn.
    pub fn pulse(&self) -> Option<(u8, u8)> {
        if self.still || !(self.talking || self.hearing.is_some() || self.is_going()) {
            return None;
        }
        let time = self.now as f64 / 1000.0;
        let strength = if let Some(loud) = self.hearing {
            (0.12 + loud * 1.3).min(1.0)
        } else if self.talking {
            0.6 + 0.4 * (time * 9.0).sin() * (time * 5.3).sin()
        } else {
            0.22 + 0.1 * (time * 2.1).sin() + 0.7 * self.energy
        };
        Some(((strength * (PULSE_LEVELS - 1) as f64).round() as u8, (self.now / WAVE_BEAT * 2 % PULSE_TURN as i64) as u8))
    }

    pub fn talk(&mut self, on: bool, now: i64) {
        self.talking = on;
        if on {
            self.until = self.until.max(now + STEP * 6);
        }
    }

    /// This moment for the companion that is drawn as a picture.
    pub fn pose(&self, asking: bool) -> Pose {
        let since = self.moved_at.or(self.woke_at);
        let wake = since.map_or(1.0, |at| ((self.now - at) as f64 / WAKE_MS as f64).clamp(0.0, 1.0));
        let look = (self.look() * 2) as i8;
        if self.still {
            return Pose { wake: 16, ..Pose::default() };
        }
        let done = self.now - self.settled_at;
        let happy = self.settled_at > 0 && !self.is_busy() && (0..HAPPY_MS).contains(&done);
        let eyes = match () {
            _ if asking => Eyes::Wide,
            _ if wake < 0.75 || self.blink() => Eyes::Closed,
            _ if happy => Eyes::Happy,
            _ => Eyes::Open,
        };
        let turn = |since: i64| ((self.now / BEAT - since / BEAT) % 32 * 2) as u8;
        let hop = if happy && done < 720 { ((done as f64 / 360.0 * std::f64::consts::PI).sin().abs() * 5.0) as i8 } else { 0 };
        let swing = self.going().map_or(if happy { turn(self.settled_at) } else { 0 }, turn);
        let mouth = if self.talking { MOUTH[(self.now / BEAT % 8) as usize] } else { 0 };
        Pose { swing, eyes, look, lift: hop, orbit: self.going().map(turn), wake: (wake * 16.0) as u8, mouth }
    }

    /// The same moment for the small face. Its mouth moves with the words that arrive.
    pub fn face(&self, asking: bool, thinking: bool) -> Pose {
        let pose = self.pose(asking);
        let mouth = if self.energy > SPEAKS && !self.still && !thinking { MOUTH[(self.now / BEAT % 8) as usize] } else { pose.mouth };
        Pose { swing: 0, lift: 0, wake: 16, orbit: pose.orbit.filter(|_| thinking), mouth, ..pose }
    }

    /// Remembers where the cursor is, so the line above can glow there.
    pub fn follow(&mut self, x: usize) {
        if self.cursor.replace(x).is_some_and(|old| old != x) && !self.is_busy() && !self.still {
            self.typed_at = self.now;
            self.core_until = self.core_until.max(self.now + KEY_FIRST_MS + CORE_TYPED_MS);
            self.keep(TYPED_MS);
        }
    }

    /// How far the last message has rolled out.
    pub fn sent(&mut self) -> f64 {
        let Some(since) = self.going().filter(|_| !self.still) else { return 1.0 };
        ((self.now - since) as f64 / SENT_MS).min(1.0)
    }

    /// New text at the end of the chat fades in. Older text, and text that scrolls into view, never does.
    /// Afterwards `age` tells how far each character has come.
    pub fn arrive(&mut self, rows: Vec<Line>, calm: bool) {
        let active = !self.still && (self.is_busy() || self.now - self.settled_at < FADE_MS);
        if !active || calm {
            self.flow = None;
            return;
        }
        let mut born = vec![Vec::new(); rows.len()];
        let mut arrived = 0;
        if let Some(before) = &self.flow
            && let Some(shift) = shift_of(&before.rows, &rows)
        {
            let last = before.rows.iter().rposition(|row| !is_blank(row)).unwrap_or(0);
            for (y, row) in rows.iter().enumerate() {
                let old = y + shift;
                let same = before.rows.get(old).map_or(0, |was| row.iter().zip(was).take_while(|(a, b)| a == b).count());
                let earlier = before.born.get(old).filter(|born| !born.is_empty());
                let fresh = old >= last && !is_blank(&row[same..]);
                if earlier.is_none() && !fresh {
                    continue;
                }
                let first = arrived;
                arrived += if fresh { row.iter().rposition(|ch| !ch.is_whitespace()).map_or(0, |last| (last + 1).saturating_sub(same)) } else { 0 };
                born[y] = (0..row.len())
                    .map(|x| {
                        if x < same {
                            earlier.map_or(0, |born| born[x])
                        } else if fresh {
                            // First its place in this lump of text. The time follows when all of it is counted.
                            -((first + x - same) as i64) - 1
                        } else {
                            0
                        }
                    })
                    .collect();
            }
        }
        // A lump of text flows in from left to right, a long one faster.
        // The next lump waits for the last one, but nothing is ever later than this.
        let latest = self.now + LUMP_MS;
        let start = self.flows_until.clamp(self.now, latest);
        let step = LETTER_MS.min((latest - start) as f64 / arrived.max(1) as f64);
        for time in born.iter_mut().flatten().filter(|time| **time < 0) {
            *time = start + ((-*time - 1) as f64 * step) as i64;
        }
        self.flows_until = start + (arrived as f64 * step) as i64;
        self.energy = (self.energy + arrived as f64 / ENERGY_FULL).min(1.0);
        self.flow = Some(Flow { rows, born });
    }

    /// From 0, just arrived, to 1, settled. Below 0 it is still on its way.
    pub fn age(&self, y: usize, x: usize) -> f64 {
        let born = self.flow.as_ref().and_then(|flow| flow.born.get(y)?.get(x)).copied().unwrap_or(0);
        if born == 0 { 1.0 } else { ((self.now - born) as f64 / FADE_MS as f64).min(1.0) }
    }
}

fn ease(t: f64) -> f64 {
    if t < 0.5 { 4.0 * t.powi(3) } else { 1.0 - (2.0 - 2.0 * t).powi(3) / 2.0 }
}

fn is_blank(row: &[char]) -> bool {
    row.iter().all(|ch| ch.is_whitespace())
}

/// How many lines the chat has moved up since the last frame.
fn shift_of(before: &[Line], after: &[Line]) -> Option<usize> {
    let mut known: Vec<usize> = (0..before.len()).filter(|&y| !is_blank(&before[y])).collect();
    known.pop();
    let known = &known[known.len().saturating_sub(13)..];
    if known.is_empty() {
        return Some(0);
    }
    (0..before.len()).find(|&shift| {
        let seen: Vec<usize> = known.iter().copied().filter(|&y| y >= shift).collect();
        let hits = seen.iter().filter(|&&y| after.get(y - shift) == Some(&before[y])).count();
        !seen.is_empty() && hits as f64 >= (seen.len() as f64 * 0.7).max(1.0)
    })
}
