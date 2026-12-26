<div align="center">

# Moonstone

**Meet Rock (Jarvis style), your assistant for the OpenAI Codex CLI.**

Step inside your terminal. Fly through your project in 3D. Talk, draw and take notes next to your chat.<br>
Underneath it is the real Codex, unchanged.

[![Moonstone in 100 seconds](docs/moonstone.gif)](docs/moonstone.mp4)

[Watch the video with sound](docs/moonstone.mp4)

</div>

```sh
curl -fsSL https://raw.githubusercontent.com/praneya0028/codex-moonstone/main/get.sh | sh
moonstone
```

That is all. You need [Codex](https://github.com/openai/codex) (`npm install -g @openai/codex`) and macOS or Linux.

## What is it?

| Question | Answer |
| --- | --- |
| **Is it a CLI?** | Yes. One small command, `moonstone`. You type it instead of `codex` and work as always |
| **Is it a copy of Codex?** | No. It starts the `codex` you have installed. Same login, models, tools, MCP servers, chats and commands |
| **Does it survive updates of Codex?** | Yes. There is no Codex code in it. Update Codex whenever you like, Moonstone uses the new one the next time you start it. If a new version draws something it does not know, you see Codex's own look for that part |
| **Does it change what the model gets?** | No. [The tests](#tests) compare every request with plain Codex |
| **Does it send anything?** | No. No account, no tracking, no server |
| **What does it cost?** | Nothing. It never makes a request to a model of its own |
| **How do I get rid of it?** | Type `codex`. Or [remove it](#remove-it) in one line |

## What it can do

### The suit: step inside

![The workshop, on a new chat](docs/suit.png)

Type `/suit` and press enter. The whole window becomes a room with depth, seen through a visor, and your chat floats in front of it.

- **It moves with you.** Move the mouse and the room shifts, what is near more than what is far. A ring follows your hand, and a click sends a wave into the room
- **It shows what is going on.** While Codex works you fly. When Codex needs you the visor turns amber. When it is done, light runs through the whole room
- **It tells the truth.** The scale on the left is how full the context is, the one on the right the first other number of your status bar
- **It stays out of the way.** The room is cut out around every word. It holds still while you type, comes to rest when nothing happens and stops when you are in another window

![A conversation in the castle](docs/castle.png)

Four rooms, in the menu under **Suit up**, each shown live while you go through the list: `workshop`, `orbit`, `hyperspace` and `castle`, a hall of candles where your mouse is a wand.

**`/suit` again takes it off** and everything looks as before. It is off until you ask for it, and the next tab starts the way you left it. In a terminal without pictures the same rooms are drawn with dots.

### The map: your project in 3D

![A project on the map](docs/map.png)

Type `/map`. Every folder is a cluster of stars, every file is a star, and light runs from whoever needs something to what it needs. In a small project every file has its own place and name.

- **Turn it** by dragging or with the arrows, come closer with the wheel, click a cluster to go inside, or type the name of a file
- **On the left** stand the languages, the files everybody needs, and for a folder what it needs and who needs it
- **The database is there too:** tables from SQL, Drizzle, Prisma, Django, SQLAlchemy and Rails
- **What Codex changes right now glows**
- **Enter writes a question for Codex** about exactly the part you look at, with its main files. You read it and send it yourself

The map asks no model and costs nothing. It reads the imports of TypeScript, JavaScript, Python, Rust, Go, Java, Kotlin, C, C++, Ruby, PHP, Dart, Vue, Svelte and CSS. A project of 270,000 lines takes a quarter of a second. It follows what is written in the files, so what a framework connects by itself is not on it. It needs 70 columns and 20 rows.

### Notes: write and draw

![Notes next to a chat](docs/notes.png)

Type `/notes` and a sheet opens next to your chat. Type on it, or **draw with the mouse**. The right button erases, `Ctrl+Z` takes back.

- `Ctrl+A` adds the answer that is on the screen
- `Ctrl+C` copies the sheet, `Ctrl+E` saves it as a file on your desktop
- `Ctrl+T` puts it into the box of Codex. You send it yourself
- `Tab` changes between the sheet of this project and one that is there everywhere

A drawing is made of letters, so it comes along wherever you paste it. The sheets save themselves in `~/.config/moonstone/notes`, readable only for you. When two tabs write on the same sheet, nothing gets lost. It needs 80 columns and 14 rows.

### Everything at a glance

![The right side](docs/panel.png)

In a wide window the right side belongs to Rock. You always see what is going on, also when the chat has scrolled on:

- **The state** at the top: ready, at work and for how long, needs you, listening, speaking
- **Every step** of this turn, also those that have left the screen, with the ones that failed
- **The files that changed**
- **Systems:** your limits, how full the context is, the free memory and the branch, as lines of light that warn you

**Type `/panel` and press enter to hide it or show it again.** A click on its `×` or on the mark at the input line does the same, and so does `Ctrl+\`, also while you write. Codex gets the whole width at once, and the next tab starts the way you left it. It needs 150 columns and 28 rows. In a smaller window Codex has all of it.

### Your earlier chats, one click away

![Both sides open](docs/chats.png)

Type `/chats` and your earlier chats stand on the left, grouped by project: the one you are in first, pinned chats on top, worktrees of a repository together. Click one and it opens right there, without a separate screen.

- **The Codex app is included.** Both use the same list on your computer, so a chat from the app is here a moment later, and the other way round. Those without a project stand together under CODEX APP
- **With the keyboard:** type to find, `↑` `↓`, enter. Esc brings you back to your text
- A chat that is still at work goes on in the background when you switch. Then the Enter is yours
- `/chats` again or the `×` closes it, and the next tab starts the way you left it

It needs 136 columns, and 176 for both sides. In a narrower window the side you ask for wins.

### One key for everything

![The menu](docs/deck.png)

Press `Ctrl+K` in an empty box, or `Cmd+K`, or click on Rock. A menu opens over your chat with everything you can do, in plain words. Type two letters and press enter.

- The suit, the map and your notes
- **A side chat** next to your chat, and back again with the same two keys. Rock goes where you are
- Talk, play a video, hide the right side, model, go back, new chat, earlier chats, make room, rename, what changed, review, agents
- Less common commands appear when you type them, like `/plan`, `/mcp` or `/status`
- **Themes, companions and all switches**, live. You see each one while you go through the list, and Esc takes it back

It uses Codex's own commands, so everything behaves as you know it. The command stands on the right, for next time. When Codex has a question for you, the menu closes at once.

![A side chat next to the first one](docs/side.png)

### An assistant that is alive

![The reactor on an empty chat](docs/start.png)

It wakes up in a reactor with four real facts around it: the model, the branch or folder, the free memory and whether you can talk to it. With your first message it moves to the right side, or next to the title in a smaller window, and stays with you.

Its small face is in the chat too. It thinks on the busy line, then it moves to the answer and speaks along while the words arrive. It opens its eyes wide when Codex needs a decision and smiles when the work is done. Its name is Rock. Yours can have another one:

```sh
moonstone set name Luna
```

### You see that something is happening

![Codex at work](docs/working.png)

A fine line of light ties your message, every step and the answer together. While Codex works, energy runs down along it. A live wave rises when text really arrives, and moves with your voice when you speak.

Words flow in behind a point of light and settle. When the work is done, nothing jumps: the busy line becomes the finished line in the same place, and every step stays where it was. Codex sometimes draws half a frame without the last paragraph, for a hundredth of a second. You do not see that flicker here.

### A live conversation

Type `/talk` and press enter. That is all.

1. It answers "At your service" and listens. The dot is red while the microphone is open
2. You speak. When you pause, your words are sent
3. Codex works as always, with all its tools
4. It reads the answer to you, without code and tables, and listens again

Space interrupts it. **Esc ends the conversation**, and so does typing, saying "goodbye" or "Stop talking" in the menu. To have no voice at all, switch off Voice in the menu. Permission questions are read to you, but only a key can answer them.

It needs macOS 26 and costs nothing extra: your voice becomes text on your Mac, and Codex gets it like a typed message. Codex has a voice of its own as well, `/voice`. That one is a service of OpenAI and works as before.

### It talks when you are away

```sh
moonstone set speak on
```

It greets you, reads the question when Codex needs you and says the first sentence of the answer when a longer task is done. Any key makes it quiet at once. It uses the voices of your computer, so nothing is sent anywhere.

The voices that come with macOS are plain. For a much better one open System Settings, Accessibility, Spoken Content, System Voice, Manage Voices and download a premium voice. Then: `moonstone set speaker "Jamie (Premium)"`.

### You talk

Hold space and speak (macOS 26). The words appear in gray while you talk and land in the box when you let go. Speech becomes text on your Mac. Nothing is sent or saved.

### Pictures you can use

![A picture, opened large](docs/picture.png)

- **Paste or drop** a picture and it is attached, also when its name has spaces, like every screenshot on a Mac. Codex types the path in that case
- **Click a thumbnail** to see it large, `←` `→` for the next one, enter opens the file
- **Click the cross** to take it out
- **Phone photos** (HEIC) work and arrive the right way up
- **Pictures you have already sent** open the same way

### Video

![A video in the terminal](docs/video.png)

Paste or drop a video and it plays right there, with its sound. The path stays in the box, so Codex can work with the file. `/play` shows the last ones and those in your folder, and `/play` with a path behind it plays that one. Space stops it, `←` `→` jump five seconds, a click on the line goes to that place, Esc closes it. Good for a screen recording of a bug or of what Codex has just built.

It needs [ffmpeg](https://ffmpeg.org) (`brew install ffmpeg`) and a terminal with pictures.

### Clear decisions

![A question from Codex](docs/question.png)

When Codex asks for permission, the command stands on its own between two lines, exactly as Codex wrote it.

### Your own look

![Six companions](docs/companions.png)

Six companions and five themes, in the menu or as a command. When your system changes between light and dark, everything follows live.

```sh
moonstone avatars            # see them
moonstone avatar jelly       # pick one
moonstone themes
moonstone theme ember
```

### And the small things

- **`Cmd+K` does no harm.** In most terminals it wipes the window, and on a Windows keyboard that is the Windows key with K. Here everything comes back at once and the menu opens
- **Esc twice clears the box.** Up brings the draft back, with its pictures
- **The list for `/` lies on its own sheet**, so it never runs into the text above it
- **Drafts never get lost.** Press up to reuse an old prompt with something half typed. Come back down and your draft is there
- **A useful last line:** model, limits and when they reset, free memory and how full the context is
- **Questions wait for you**, a soft sound when you are in another window, a second Esc before anything stops: all of it if you [switch it on](#settings)

## Install

**In one line** (macOS and Linux, Intel and ARM):

```sh
curl -fsSL https://raw.githubusercontent.com/praneya0028/codex-moonstone/main/get.sh | sh
```

[The script](get.sh) is short, so read it if you like. It gets the program for your computer from the [releases](https://github.com/praneya0028/codex-moonstone/releases), compares its checksum and puts it in `~/.local/bin`. It needs no administrator rights and changes nothing else. `MOONSTONE_BIN=/some/folder` picks another place.

**To update** run the same line again. A session that is open keeps running.

### Build it yourself

With [Rust](https://rustup.rs) it takes less than a minute:

```sh
git clone https://github.com/praneya0028/codex-moonstone
cd codex-moonstone
./install.sh
```

For talking to it you also need the Xcode command line tools on macOS 26 (`xcode-select --install`).

## First steps

```sh
moonstone setup          # the status bar: model, limits, memory, context
moonstone set speak on   # if you want to hear it
moonstone                # go
```

`moonstone setup` adds a few marked lines to `~/.codex/config.toml`: the status bar, and that Codex does not fold a finished turn, which makes the chat jump. It keeps a backup, reads the result again to prove that nothing else changed and takes exactly those lines out again with `moonstone setup --undo`.

Everything you know from Codex works the same: `moonstone resume`, `moonstone "fix the tests"`, `moonstone --model ...`, `/model`, `/review` and so on. Whatever Moonstone does not know goes straight to Codex.

## Terminals

Everything works in every terminal with full color. Only the pictures need more:

| Terminal | What you see |
| --- | --- |
| Orca, kitty, Ghostty, WezTerm | everything, with the suit in full light, the reactor, the faces, thumbnails and video |
| iTerm2, VS Code, Warp and others with full color | the same look, both sides, menu, map, notes and voice. The suit and the map are drawn with dots and Rock with blocks. The reactor, large pictures and video are left out |
| tmux, Zellij, screen and SSH | the same, so nothing heavy has to travel |
| without full color | plain Codex |

It is used every day in Orca. kitty, Ghostty and WezTerm get their pictures in the same way, but have not been tried as long. If something looks wrong there, `MOONSTONE_PICTURES=0 moonstone` turns the pictures off. Please [tell me](https://github.com/praneya0028/codex-moonstone/issues) about it.

## Commands

| Command | What it does |
| --- | --- |
| `moonstone` | Codex with this look. All of Codex's own arguments work |
| `/talk`, typed in the box | starts a live conversation |
| `/suit`, typed in the box | puts the suit on or takes it off |
| `/map`, typed in the box | shows your project in 3D |
| `/notes`, typed in the box | opens your notes |
| `/chats`, typed in the box | shows or hides your earlier chats on the left |
| `/panel`, typed in the box | hides or shows the right side |
| `/deck`, typed in the box | opens the menu, like `Ctrl+K` |
| `/play`, with or without a path | plays a video |
| `moonstone setup` | adds the status bar and stops the jump at the end of a turn, `--undo` removes both |
| `moonstone settings` | shows every setting |
| `moonstone set <name> <value>` | changes one |
| `moonstone themes`, `moonstone theme ember` | shows and picks a theme |
| `moonstone avatars`, `moonstone avatar fox` | shows and picks a companion |
| `moonstone --version` | the version of Moonstone and of Codex |
| `MOONSTONE=0 moonstone` | plain Codex, once |
| `moonstone -- setup` | sends the word `setup` to Codex as a prompt |

## Settings

Change them in the menu and they work at once. They live in `~/.config/moonstone/config.toml`. What you change with a command is used by the next tab.

| Setting | At first | What it does |
| --- | --- | --- |
| `name` | `Rock` | what your assistant is called |
| `you` | your first name | what it calls you |
| `speaker` | `Daniel` | the system voice it speaks with |
| `suit` | off | a room behind your chat, `/suit` |
| `world` | `workshop` | which one: `workshop`, `orbit`, `hyperspace` or `castle` |
| `chats` | off | your earlier chats on the left of a wide window, `/chats` |
| `panel` | on | the right side of a wide window, `/panel` |
| `hud` | on | the reactor, the track and the live wave |
| `motion` | on | animations. Off keeps the colors and stops everything that moves |
| `voice` | on | hold space to talk, and `/talk` |
| `speak` | off | your assistant talks to you |
| `sound` | off | a soft sound when Codex is done or needs you while you are in another window |
| `wait_for_me` | off | questions wait for you. In its normal mode Codex can go on without you after two minutes |
| `ask_twice` | off | Esc and Ctrl+C ask once more before they stop or quit Codex |
| `zen` | off | no status bar, no key hints, no reactor |

What changes how things behave is off until you ask for it.

## Keys

All keys of Codex stay as they are. These are new:

| Key | What it does |
| --- | --- |
| Ctrl+K, in an empty box | the menu. With text in the box it does what it does in Codex |
| Ctrl+\ | hides or shows the right side, like `/panel` |
| hold space | talk. Esc while you hold it throws the words away |
| Esc twice | clears the box. Up brings the draft back. In Vim mode Esc is only Vim's |
| space, while it reads an answer in a conversation | it stops and listens |
| up, with a draft in the box | an old prompt. Down brings the draft back |
| Ctrl+Y | the draft, after you have changed an old prompt |
| Cmd+V or Ctrl+V | attaches a picture you have copied |
| click on a thumbnail | shows it large. `←` `→` next one, enter opens the file, Esc closes |
| click on `×` | takes the picture out |

## How it works

```
   your terminal
        ▲  │
        │  │ keys, unchanged
 Codex's │  ▼
 bytes, ┌──────────────┐
 plus a │  moonstone   │  follows the screen, paints a few cells
 little │              │  after each finished frame
 paint  └──────────────┘
        ▲  │
        │  ▼
   the real codex, in a terminal of its own
        │
        ▼
   models, tools, MCP servers
```

Moonstone starts the `codex` you have installed in a terminal of its own and passes its bytes through, in both directions. Right after Codex finishes drawing a frame, Moonstone paints a few cells on top: the lines around the input, colors, a label here and there. Codex never knows.

With a side open, Codex is told that the window is narrower. Then two things end at its edge: where Codex clears a line it only clears its own columns, and a click next to it does not reach it. With the chats on the left, Codex's first column stands further right, so its places on the screen, your clicks and the place of the cursor are moved by that many columns. If a new Codex ever uses a command that Moonstone does not know how to move, the left side closes by itself and Codex has its place back. An editor that Codex opens has the whole window.

That is also why updates are safe. Moonstone contains no Codex code. If a new Codex draws something Moonstone does not recognise, you simply see Codex's own look for that part.

Three rules keep it honest:

1. **Words are never changed.** What the model writes, what tools print and what a permission question says stays exactly as it is. A label is only restyled when Codex's own styling proves that it is a label. The reactor, the track and the wave use empty space only and go away when text comes. The small face takes the place of the dot in front of an answer. The room of the suit is only where nothing else is. New text needs up to half a second to settle, then it stands there exactly as Codex wrote it.
2. **Every key goes to Codex as it is.** The exceptions are the ones in the table above, what you do in a panel or on one of the sides and what you have switched on yourself.
3. **If anything goes wrong inside Moonstone, its look switches off** and Codex carries on.

## Is it safe?

- **It sends nothing.** There is no network code in it: no account, no tracking, no update check. Codex talks to its models as before.
- **It does not read your Codex login.** `moonstone setup` is the only command that changes a file of Codex. It keeps a copy next to it, `config.toml.before-moonstone`.
- **Your chats are only read.** With `/chats` open, Moonstone reads the list Codex keeps in `~/.codex` (name, folder, repository, time) with the `sqlite3` of your system, which cannot write there. Nothing of it leaves your computer.
- **Your project is only read.** With `/map` open, Moonstone reads the code files of the folder, without those that git ignores, and keeps nothing. It reads no file larger than 400 KB and follows no links.
- **Your notes are yours.** They stay in one folder that only you can open. They go to Codex or to the clipboard when you press the key for it.
- **What the model gets is what Codex sends.** The tests compare the requests. What you ask Moonstone to do differently is different, of course: a picture is attached where Codex would type its path, a phone photo arrives as an upright JPEG, `wait_for_me` keeps a question open.
- **Text on the screen cannot press keys.** Nothing that a model, a web page or a file prints makes Moonstone type, approve or open something. Only your keys, your clicks and your voice do.
- **Your name** comes from the account on your computer and stays there.
- **Speech** is turned into text by the engines of macOS on your Mac. Moonstone saves nothing of it.
- **A key meant for the menu, the map or your notes never answers a question.** When Codex asks something, they close, and for the next 0.7 seconds no key reaches it. When you were writing a note, keys are held back until you pause that long. While Codex works, the menu only types a command. The Enter is yours.
- **Videos** are read by your own ffmpeg. It gets one local file, no network, and no playlist that could name others.
- **The microphone** is only open while you hold space, or in a conversation while the red dot shows. It closes while Codex works, while the voice speaks, when a question opens, after 45 seconds without a word and when you go to another window, if your terminal tells (tmux only does with `focus-events on`). In a conversation what it hears is sent when you pause, so others in the room can be heard too. What Codex may do without asking is still what you have allowed it.
- **Photos** that Codex cannot read are converted into `~/.cache/moonstone/pictures`, a folder only you can open. The ones older than a week are deleted the next time one is converted.
- **No shell is involved** when it starts a tool of the system. [Every release](.github/workflows/release.yml) is built on GitHub from this source and comes with a checksum.

Found something? Please report it as a [security advisory](https://github.com/praneya0028/codex-moonstone/security/advisories/new) and not as an issue.

## Speed

Measured on a Mac with Codex 0.180.0 in a window of 211 by 63:

| | Codex | Moonstone |
| --- | --- | --- |
| from the start until you can type | about 100 ms | about 110 ms |
| from a key to its letter | 4 to 7 ms | 4 to 7 ms |
| the same while Codex works | 5 ms | 7 to 8 ms |
| the same in the suit | | about 11 ms |

It is one program of 1.6 megabytes and uses about 30 MB of memory, a little more in the suit. While Codex works the suit takes about a third of one processor core, the normal look a fifteenth. While nothing moves it only asks the terminal a few times a second whether the screen is still there. As long as you type the large pictures hold still, so a letter never waits behind one.

## Tests

Nothing here costs money. The tests talk to a fake model on your own computer and never to a real one.

**Unit tests**, a few seconds:

```sh
cargo test --release
```

Three of them play random sessions, 2000 at a time: cut sequences, resizes, pictures, wide letters, in an order Codex would never use. A second terminal checks that nothing breaks and that nothing of Moonstone stays behind. For many more:

```sh
SEEDS=1500..50000 cargo test --release survives_anything
```

Case 43615 is known to fail: a Hindi letter group on the last column of the window.

**Side by side with your Codex**, about two minutes. You need Node 20.11 or newer. The first run downloads three packages:

```sh
tests/check.sh                 # everything
tests/check.sh tools input     # some groups, see tests/steps
PICTURES=1 tests/check.sh      # with the pictures on
PANEL=1 CHATS=1 tests/check.sh # with both sides open
SUIT=castle tests/check.sh     # in the suit
```

It runs `codex` and `moonstone` with the same keys and compares every screen, every cursor and every request to the model. A [workflow](.github/workflows/codex.yml) runs it with the newest Codex. You can run it after an update too. The end looks like this:

```
375 screens and 52 requests are the same. Nothing differs.
```

Before you send a change, also run `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`.

## Problems and answers

**The companion is made of blocks.** Your terminal shows no pictures or you are in tmux or on another computer over SSH. See [Terminals](#terminals).

**It looks like plain Codex.** The terminal has no full color. Check that `echo $COLORTERM` says `truecolor`.

**There is no reactor.** It needs a terminal with pictures and at least 28 rows, 40 for the one on the right side. `moonstone set hud on` switches it on.

**There is no right side.** Type `/panel`. It needs a window of at least 150 columns and 28 rows. A smaller font makes room.

**I have updated and nothing is new.** An open session keeps the version it was started with. Open a new tab and start `moonstone` again. Your computer does not have to restart.

**The suit makes my fan run.** It works while Codex works. `/suit` takes it off, and `moonstone set motion off` keeps the room but stops everything that moves.

**The map says that it wants the folder of a project.** Without git it does not read your whole home folder. Start `moonstone` in your project.

**The left side says that the list cannot be read.** It needs `sqlite3`, which every Mac has. On Linux install it with your package manager. `/resume` always works.

**There is no status bar.** Run `moonstone setup` and open a new tab.

**Holding space only types spaces.** Talking needs macOS 26 and the Xcode command line tools. Install them and run `./install.sh` again. The first time macOS asks for the microphone.

**The chat still jumps at the end of a turn.** Run `moonstone setup` and open a new tab. If you have set `collapse_turn_details` yourself, your choice stays.

**Live talk says that it needs activity in `tui.terminal_title`.** You have changed Codex's window title. Add `"activity"` to that list: it is how Moonstone knows for certain that Codex is done before it listens again.

**`command not found: moonstone`.** Add `~/.local/bin` to your `PATH`.

**Something looks wrong after an update of Codex.** Run `tests/check.sh`. `MOONSTONE=0 moonstone` or simply `codex` always gives you the original.

**Can I use it next to Codex?** Yes. They share the same chats, settings and login.

## Remove it

Your notes are in `~/.config/moonstone/notes`. Copy them first if you want to keep them.

```sh
moonstone setup --undo
rm -rf ~/.local/bin/moonstone ~/.local/bin/moonstone-voice ~/.config/moonstone ~/.cache/moonstone ~/.codex/config.toml.before-moonstone
```

## For developers

One small Rust program without a framework. Every file does one thing:

| File | |
| --- | --- |
| `src/main.rs` | the commands |
| `src/launch.rs`, `src/pty.rs` | starting Codex in a terminal of its own |
| `src/app.rs` | the one loop: keys, Codex, microphone, animation |
| `src/screen.rs`, `src/grid.rs`, `src/line.rs` | follows what Codex draws, like a terminal does |
| `src/skin.rs` | decides when to paint and sends only what differs |
| `src/paint.rs` | turns a Codex screen into this one, one painter per part |
| `src/motion.rs` | everything that moves and when it stops |
| `src/sprite.rs`, `src/stage.rs` | draws the pictures and puts them on the terminal |
| `src/hud.rs`, `src/persona.rs` | the facts around the reactor, the greeting and the voice |
| `src/world.rs`, `src/suit.rs` | the rooms in 3D, and how they get behind the words |
| `src/atlas.rs`, `src/map.rs` | reads a project and shows it as a galaxy |
| `src/notes.rs` | writing, drawing, saving, handing over |
| `src/chats.rs`, `src/sidebar.rs`, `src/deck.rs` | the left side, the right side and the menu |
| `src/pictures.rs`, `src/paste.rs`, `src/player.rs` | attached pictures and video |
| `src/voice.rs`, `src/voice/live.rs`, `voice/moonstone-voice.swift` | talking, and the live conversation |
| `src/recall.rs`, `src/keys.rs`, `src/answers.rs` | old prompts, keys, answers of the terminal |
| `src/setup.rs`, `src/statusline.rs`, `src/config.rs` | the status bar and the settings |
| `src/color.rs`, `src/avatar.rs`, `src/sound.rs` | themes, the companion in blocks, sounds |
| `tests/` | the comparison with Codex and its fake model |

For tests of your own there are `MOONSTONE_CODEX` (another program instead of `codex`), `MOONSTONE_AUDIO_FILE` (a recording instead of the microphone), `MOONSTONE_SPEAKER` and `MOONSTONE_PLAYER` (other programs instead of `say` and `afplay`), `MOONSTONE_COPY` (another program instead of the clipboard) and `MOONSTONE_THEME`.

## License

Apache-2.0, see [LICENSE](LICENSE). Moonstone is an independent project. It is not made, sponsored or endorsed by OpenAI or anyone else. Codex is a product of OpenAI. All other names belong to their owners.
