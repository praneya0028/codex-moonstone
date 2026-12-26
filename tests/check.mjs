// Runs codex and moonstone side by side against a fake model, presses the same keys and compares every screen and every request.
//   node check.mjs [path to moonstone] [group ...]
import { execFileSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { StringDecoder } from 'node:string_decoder'
import { setTimeout as sleep } from 'node:timers/promises'
import pty from 'node-pty'
import headless from '@xterm/headless'
import { norm } from './norm.mjs'
import { modern } from './wide.mjs'
import SCRIPTS from './scripts.mjs'

const here = import.meta.dirname
const [moonstone = 'moonstone', ...only] = process.argv.slice(2)
const groups = fs.readdirSync(path.join(here, 'steps')).map(file => path.basename(file, '.json')).filter(name => !only.length || only.includes(name))
// Both sides get folder names of the same length, so lines wrap at the same place.
const root = fs.realpathSync(fs.mkdtempSync('/tmp/look-'))
const SLOW = { input: 2200 }
const PIXEL = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg=='
const SIDES = { codex: ['codex', '--no-daemon'], moonstone: [moonstone, '--no-daemon'] }
let port = 21000 + (process.pid * 37 % 40000)

fs.writeFileSync(path.join(root, 'editor.sh'), '#!/bin/sh\nprintf "from editor" >> "$1"\n', { mode: 0o755 })

// A home folder with nothing of yours in it.
function prepare(group, side) {
  const home = path.join(root, { codex: 'a', moonstone: 'b' }[side], 'home', group)
  const work = path.join(root, { codex: 'a', moonstone: 'b' }[side], 'work', group)
  for (const folder of [home, work]) {
    fs.rmSync(folder, { recursive: true, force: true, maxRetries: 5 })
    fs.mkdirSync(folder, { recursive: true })
  }
  execFileSync('git', ['init', '-q', work])
  fs.writeFileSync(path.join(work, 'dot.png'), Buffer.from(PIXEL, 'base64'))
  fs.writeFileSync(path.join(work, 'readme.md'), 'hello\n')
  const models = path.join(os.homedir(), '.codex', 'models_cache.json')
  if (fs.existsSync(models)) fs.copyFileSync(models, path.join(home, 'models_cache.json'))
  const [url, log] = [`http://127.0.0.1:${++port}/v1`, path.join(home, 'requests.jsonl')]
  fs.writeFileSync(log, '')
  fs.writeFileSync(path.join(home, 'config.toml'), `model_provider = "mock"
check_for_update_on_startup = false
[model_providers.mock]
name = "mock"
base_url = "${url}"
env_key = "MOCK_KEY"
wire_api = "responses"
[projects."${fs.realpathSync(work)}"]
trust_level = "trusted"
[mcp_servers.echo]
command = "${process.execPath}"
args = ["${path.join(here, 'server.mjs')}"]
[tui]
screen_reader_detection_done = true
recap_2026_seen = true
`)
  return { home, work: fs.realpathSync(work), log, port, group }
}

// With STEPS=1 every step is shown in full. With PANEL=1 and CHATS=1 our window is wider, so Codex gets the same columns next to our sides.
// With WIDE=1 somebody has dragged both sides to another width.
const sides = (cols, rows) => {
  const right = process.env.PANEL && cols >= 150 && rows >= 28 ? 40 : 0
  const left = process.env.CHATS && rows >= 16 && cols >= 136 + right ? 36 : 0
  if (!process.env.WIDE) return [left, right]
  const fit = (normal, own, least, other) => normal && Math.max(least, Math.min(own, cols - 78 - other))
  const wide = fit(right, 60, 32, fit(left, 50, 28, 32))
  return [fit(left, 50, 28, wide), wide]
}
function around(cols, rows) {
  for (let all = cols; all < cols + 120; all++) if (all - sides(all, rows)[0] - sides(all, rows)[1] === cols) return all
  return cols
}

async function drive({ home, work, port, log, group }, command, isOurs = false) {
  const server = spawn(process.execPath, [path.join(here, 'mock.mjs'), port, log, work, SLOW[group] ?? 200], { stdio: 'ignore' })
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => !/^(ORCA|MOONSTONE|CODEX|CLAUDE)/.test(name)))
  // Never the real microphone, editor or settings.
  Object.assign(env, { CODEX_HOME: home, XDG_CONFIG_HOME: home, MOCK_KEY: 'x', TERM: 'xterm-256color', COLORTERM: 'truecolor', MOONSTONE_AUDIO_FILE: '/dev/null', EDITOR: path.join(root, 'editor.sh'), VISUAL: path.join(root, 'editor.sh') })
  fs.mkdirSync(path.join(home, 'moonstone'), { recursive: true })
  fs.writeFileSync(path.join(home, 'moonstone', 'config.toml'), `panel = ${Boolean(process.env.PANEL)}\nchats = ${Boolean(process.env.CHATS)}\nsteps = ${Boolean(process.env.STEPS)}\n${process.env.WIDE ? 'chats_width = 50\npanel_width = 60\n' : ''}`)
  if (process.env.PICTURES) Object.assign(env, { TERM_PROGRAM: 'Orca', ORCA_IMAGE_PROTOCOL: 'kitty' })
  let [cols, rows] = [110, 44]
  const all = () => isOurs ? around(cols, rows) : cols
  const left = () => isOurs ? sides(all(), rows)[0] : 0
  const term = modern(new headless.Terminal({ cols: all(), rows, allowProposedApi: true, scrollback: 0, logLevel: 'off' }))
  let [last, drawing, cursor, exited] = [0, false, true, false]
  for (const [final, on] of [['h', true], ['l', false]]) {
    term.parser.registerCsiHandler({ prefix: '?', final }, modes => {
      if (modes.includes(2026)) drawing = on
      if (modes.includes(25)) cursor = on
      return false
    })
  }
  const child = pty.spawn(command[0], command.slice(1), { cols: all(), rows, cwd: work, env, name: 'xterm-256color', encoding: null })
  const letters = new StringDecoder('utf8')
  child.onExit(() => { exited = true })
  child.onData(data => {
    const text = Buffer.from(data).toString('latin1')
    last = Date.now()
    term.write(letters.write(data))
    if (text.includes('\x1b]11;?')) child.write('\x1b]11;rgb:2424/2727/2e2e\x1b\\')
    if (text.includes('\x1b]10;?')) child.write('\x1b]10;rgb:ffff/ffff/ffff\x1b\\')
    for (const [, id] of text.matchAll(/\x1b_G(i=1837\d+),[^\x1b]*a=q/g)) child.write(`\x1b_G${id};OK\x1b\\`)
  })
  term.onData(data => child.write(data))
  const screen = () => Array.from({ length: term.rows }, (_, y) => term.buffer.active.getLine(y).translateToString(true, left(), left() + cols).trimEnd())
  const screens = {}
  const steps = JSON.parse(fs.readFileSync(path.join(here, 'steps', `${group}.json`), 'utf8').replaceAll('IMG', path.join(work, 'dot.png')))
  for (const step of steps) {
    if (exited) break
    if (step.until) {
      const end = Date.now() + (step.max ?? 9000)
      while (Date.now() < end && !exited && !new RegExp(step.until).test(screen().join('\n'))) await sleep(25)
      await sleep(step.after ?? 150)
    }
    if (step.resize) {
      [cols, rows] = step.resize
      term.resize(all(), rows)
      child.resize(all(), rows)
    }
    // A click stands in the window, wherever Codex starts in it.
    if (step.key) child.write(step.key.replace(/\x1b\[<(\d+);(\d+);/g, (_, button, x) => `\x1b[<${button};${+x + left()};`))
    if (step.wait) await sleep(step.wait)
    if (!step.snap) continue
    // A command can start a turn. On a slow computer one of them is still at work when the other is done.
    if (group.startsWith('commands') && /esc to interrupt/.test(screen().join('\n'))) {
      for (const end = Date.now() + 5000; Date.now() < end && /esc to interrupt/.test(screen().join('\n'));) await sleep(25)
      await sleep(700)
    }
    for (const end = Date.now() + 500; Date.now() < end && Date.now() - last < 60;) await sleep(10)
    for (let i = 0; i < 200; i++) {
      await new Promise(done => term.write('', done))
      if (!drawing) break
      await sleep(1)
    }
    const { cursorX, cursorY } = term.buffer.active
    screens[step.snap] = { rows: screen(), cursor: cursor ? `${cursorX - left()},${cursorY}` : 'hidden' }
  }
  if (!exited) {
    for (let i = 0; i < 2 && !exited; i++) { child.write('\x03'); await sleep(250) }
    await sleep(400)
    if (!exited) child.kill('SIGTERM')
  }
  server.kill()
  return { screens, ended: exited }
}

// Times, ids and folders differ from run to run.
const steady = text => text.replaceAll(/look-\w+\/\w\//g, 'look/').replaceAll(/…\/[ab]\/work/g, '…/work').replaceAll(/\d{1,2}:\d\d(:\d\d)? ?[AP]M/g, 'TIME').replaceAll(/<?\d+(\.\d+)?m?s\b/g, 'DUR')
  .replaceAll(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f-]{20,}/g, 'ID').replaceAll(/pid \d+/g, 'PID').replace(/Tip: .*/, 'Tip')

function words({ rows }) {
  const out = []
  const skip = {}
  // The thin line in the empty first column is ours.
  rows.map(row => row.replace(/^│/, ' ').replaceAll('││', '│ ')).forEach((row, y) => row.split('│').forEach((part, side) => {
    if ((skip[side] ?? -1) >= y) return
    const header = />_ OpenAI Codex/.test(part) ? 1 : /Moonstone \d/.test(part) ? 2 : 0
    if (header) skip[side] = y + header
    const line = header ? 'HEADER' : norm(steady(part))
    // The link and the cross that our look adds to a thumbnail.
    if (line && !(process.env.PICTURES && ['view', '×'].includes(line))) out.push(line)
  }))
  return out
}

// The lines of scripts.mjs that can be read on this screen without a single letter missing.
function whole(screen) {
  const plain = text => text.replaceAll(/[\s\u200b\u00ad]/g, '')
  const rows = (screen?.rows ?? []).map(plain)
  return SCRIPTS.filter(line => rows.some(row => row.includes(plain(line))))
}

function requests(log) {
  const sorted = value => value && typeof value === 'object' && !Array.isArray(value) ? Object.fromEntries(Object.keys(value).sort().map(key => [key, sorted(value[key])])) : Array.isArray(value) ? value.map(sorted) : value
  return fs.readFileSync(log, 'utf8').split('\n').filter(Boolean).map(line => {
    const { client_metadata, ...body } = JSON.parse(line).body
    for (const item of body.input ?? []) {
      // Codex keeps answers in an unordered map.
      if (typeof item.output === 'string' && item.output.startsWith('{')) item.output = sorted(JSON.parse(item.output))
    }
    return steady(JSON.stringify(sorted(body))).replaceAll(/\b1[78]\d{8,11}\b/g, 'STAMP').replaceAll(/(Wall time:? |Duration: )[\d.]+/g, '$1N').replaceAll(/\d\d:\d\d:\d\d(\.\d+)?Z?/g, 'T')
  }).sort()
}

// Rows that only our look has: the facts around the reactor, where Codex has an empty row or its logo. They are listed at the end.
const added = new Set()
const LOGO = /^[\s\u2800-\u28ff]*$/
function withoutFacts(plain, ours) {
  if (!process.env.PICTURES || !ours) return [plain, ours]
  const middle = y => y > plain.rows.length * 0.2 && y < plain.rows.length * 0.8 && LOGO.test(plain.rows[y])
  // While they appear, the end of every word is signs for a moment: `MOD*-/   ME.+`.
  const starts = (text, pairs) => pairs.some(([left, right]) => [...left, ''].some((_, i) => text.startsWith(left.slice(0, i)) && right.startsWith(text.slice(i))))
  const FACTS = [['MODEL', 'MEMORY'], ['BRANCH', 'VOICE'], ['FOLDER', 'VOICE'], ['Codex', `${/(\d+)% free/.exec(ours.rows.join())?.[1] ?? ''}%free`], ['main', 'holdspace'], ['main', 'off'], ['master', 'holdspace'], ['master', 'off']]
  const isFact = row => /─•|•─/.test(row) || starts(row.replace(/[\s/=+<>:.|\\*~•─-]/g, ''), FACTS)
  return [
    { ...plain, rows: plain.rows.map((row, y) => middle(y) ? '' : row) },
    { ...ours, rows: ours.rows.map((row, y) => middle(y) && isFact(row) ? (added.add(row.replace(/\s+/g, ' ').trim()), '') : row) },
  ]
}

// Our commands stand above the list that Codex opens for `/`. What is behind them is not compared.
const OWN = /^[❯ ] \/(steps|chess|map|notes|talk|play|chats|panel|deck) {2,}\S/
function withoutOwn(plain, ours) {
  const is = y => OWN.test(ours?.rows[y] ?? '')
  return [plain, ours].map(screen => screen && { ...screen, rows: screen.rows.map((row, y) => is(y) ? '' : row) })
}

// With steps in full, everything below the last one is the same, and so is every screen without steps.
const STEP = /^[•◦] (Ran|Edited|Added|Deleted|Explored|Called|Viewed|Searched|Generated|Updated Plan|Running|Calling|Exploring|Searching|Exited)\b|^ {2,6}[▸▾⌕] |^ {2}└ .*\(\+\d+ -\d+\)/
function belowSteps(plain, ours) {
  const last = process.env.STEPS && ours ? plain.rows.findLastIndex(row => STEP.test(row)) : -1
  if (last < 0) return [plain, ours]
  let end = last + 1
  while (end < plain.rows.length && plain.rows[end].trim() && !/^[•◦]/.test(plain.rows[end])) end++
  const below = { ...plain, rows: plain.rows.slice(end) }
  let from = ours.rows.length
  while (from > 0 && words({ rows: ours.rows.slice(from) }).length < words(below).length) from--
  shown.steps++
  return [below, { ...ours, rows: ours.rows.slice(from) }]
}
const shown = { steps: 0 }

// The newest step of Codex has to be on our screen too, with its command, its file or the name of its tool.
function lostStep(plain, ours) {
  const row = plain?.rows.findLast(row => STEP.test(row))
  if (!process.env.STEPS || !ours || !row) return ''
  const letters = text => text.replace(/[^\p{L}\p{N}]/gu, '').toLowerCase()
  const step = row.replace(/^[^\p{L}\p{N}]+/u, '').replace(/^\d+ tool calls? · /, '')
  const name = /^(?:Ran|Running|Called|Calling|Viewed image|Exited \(status \d+\)|Edited|Added|Deleted) (?!\d+ files)([^({]+)/.exec(step)?.[1] ?? ''
  const wanted = letters(name).slice(0, 12)
  return wanted && !letters(ours.rows.join(' ')).includes(wanted) ? row.trim() : ''
}

async function check(group) {
  let [same, sent] = [0, 0]
  const wrong = []
  const fail = text => wrong.push(text)
  const sides = Object.keys(SIDES).map(side => prepare(group, side))
  const [codex, ours] = await Promise.all(sides.map((side, i) => drive(side, Object.values(SIDES)[i], i === 1)))
  if (codex.ended !== ours.ended) fail(`${group}: only one of them ended`)
  for (const name of Object.keys(codex.screens)) {
    // A click on a finished turn opens our steps, and otherwise those of Codex.
    if (process.env.STEPS && name.startsWith('click')) continue
    const [screen, other] = belowSteps(...withoutOwn(...withoutFacts(codex.screens[name], ours.screens[name])))
    const [a, b] = [words(screen), other ? words(other) : []]
    const lost = lostStep(codex.screens[name], ours.screens[name])
    if (lost) fail(`${group}, ${name}: this step is not shown: ${lost}`)
    if (group === 'scripts') {
      // Codex can leave pieces of old letters behind in these. Ours may be cleaner, but nothing may be missing.
      const lost = whole(screen).filter(line => !whole(other).includes(line))
      if (lost.length) fail(`${group}, ${name}: not whole in moonstone ${JSON.stringify(lost)}`)
      else same++
      continue
    }
    if (process.env.SHOW && a.join('\n') !== b.join('\n')) for (const side of [screen, other]) console.log(side?.rows.map((row, y) => `${y}|${row}`).filter(row => /\|\S|\| +\S/.test(row)).join('\n'), '\n----')
    if (a.join('\n') !== b.join('\n')) fail(`${group}, ${name}\n      codex ${JSON.stringify(a.filter(line => !b.includes(line)).slice(0, 2))}\n      moonstone  ${JSON.stringify(b.filter(line => !a.includes(line)).slice(0, 2))}`)
    else if (screen.cursor !== other.cursor) fail(`${group}, ${name}: cursor ${screen.cursor} and ${other.cursor}`)
    else same++
  }
  const [a, b] = sides.map(side => requests(side.log))
  if (a.join('\n') !== b.join('\n')) {
    const i = a.findIndex((line, i) => line !== b[i])
    const at = (a[i] ?? '').split('').findIndex((ch, k) => ch !== b[i]?.[k])
    const near = line => JSON.stringify((line ?? 'nothing').slice(Math.max(0, at - 80), at + 240))
    fail(`${group}: what the model receives differs (${a.length} and ${b.length} requests)\n      codex ${near(a[i])}\n      moonstone  ${near(b[i])}`)
  }
  else sent += a.length
  return { same, sent, wrong }
}

console.log(`${execFileSync('codex', ['--version']).toString().trim()} against ${execFileSync(moonstone, ['--version']).toString().split('\n')[0]}`)
const queue = [...groups]
const total = { same: 0, sent: 0, wrong: 0 }
await Promise.all([0, 1, 2].map(async () => {
  while (queue.length) {
    const group = queue.shift()
    let found = await check(group)
    if (found.wrong.length) {
      // A picture can be taken while one of them still draws. What is really different is different again.
      console.log(`${group}: looks different, once more\n  ${found.wrong.join('\n  ')}`)
      found = await check(group)
    }
    for (const text of found.wrong) console.log(`  ✗ ${text}`)
    total.same += found.same
    total.sent += found.sent
    total.wrong += found.wrong.length
    console.log(`${group}: done`)
  }
}))
if (process.env.STEPS) console.log(`\n${shown.steps} screens had steps in full`)
if (added.size) console.log(`\nadded around the reactor:\n  ${[...added].join('\n  ')}`)
console.log(`\n${total.same} screens and ${total.sent} requests are the same. ${total.wrong ? `${total.wrong} are not.` : 'Nothing differs.'}`)
if (root.includes('/look-') && !process.env.KEEP) fs.rmSync(root, { recursive: true, force: true, maxRetries: 5 })
process.exit(total.wrong ? 1 : 0)
