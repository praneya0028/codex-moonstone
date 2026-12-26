<div align="center">

# Moonstone

**Meet Rock, your assistant for the OpenAI Codex CLI.**

See everything Codex does, step by step. Play chess while it works. Talk, draw and take notes next to your chat.<br>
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

### Every step in full

![Codex at work with every step in full](docs/steps.png)

Codex shortens what it does: `Explored files · ran 1 command`, `6 tool calls`, `+ 19 lines`. Here you see all of it, live and right in the chat:

- **Every command** in color, with what it printed, how long it took and how it ended. A failed one shows more
- **Every change** with its line numbers and colors. The part of a line that is really different stands out
- **What runs right now** has a light moving over it and a clock. When it waits for you, it says so
- **Click a step** to open all of it, and click again to fold it. **The wheel** goes back through this turn and the ones before
- When a turn is done, one row sums it up: `13 steps · 3 files +8 −3 · hide`. A click folds or opens all of it

Nothing stands behind the text and nothing covers it. Your messages, the answers while they are written, questions and the input box stay the rows of Codex. They only move down when a step needs the room.

**Type `/steps` to go to the short rows of Codex and back.** The next tab starts the way you left it. It works with Codex 0.160 and newer. With an older one, or when a new one writes something it does not know, you simply see the rows of Codex.

### Chess while you wait

![A game of chess next to the chat](docs/chess.png)

Type `/chess` and a board opens on the right side. Play against Rock while Codex works on the left. What Codex does stays in sight above the board.

- **Everything with the mouse,** so no key is taken from Codex: click a piece and the dots show where it can go
- Five levels, take back, turn the board around. Every rule is in it, also castling, en passant and all kinds of draws
- **It needs no internet and no tokens.** Your opponent is part of the program and thinks on your computer, in a thread that lets everything else go first

It is only there when you ask for it. `/chess` again or the `×` closes it, and your game waits in this tab. It needs 118 columns and 25 rows. From 160 columns and 33 rows on it is larger, and it grows further when you drag its edge.

### The map: your project at a glance

![A project on the map](docs/map.png)

Type `/map`. On the left stand the parts of your project, each with a few plain words about what it is. Whoever uses others stands above, and what the others build on stands below, so you read it from top to bottom.

- **Point at a box** and its lines light up: green is what it uses, orange is who uses it. One sentence at the bottom says the same
- **Click a box** and its files are on the right. "Look inside" gives you the same picture for that folder
- **Click a file** and you read its code right there, or what has changed in it, like `/diff`, line by line. The names above the code lead to the files that use it
- **What Codex does stays in sight.** The top line says what it is doing, and every box shows how many lines have changed
- **Type to find** any file. `Tab` goes from box to box, `↑` `↓` and enter through the list, Esc one step back
- **"Let Codex explain it" writes the question for you.** You read it and send it yourself

The map asks no model and costs nothing. The words come from your project itself: the README of a folder, the first comment of a file or the names inside. Only common folder names such as `components` or `hooks` have words of ours. It reads the imports of TypeScript, JavaScript, Python, Rust, Go, Java, Kotlin, C, C++, Ruby, PHP, Dart, Vue, Svelte and CSS, and the tables of SQL, Drizzle, Prisma, Django, SQLAlchemy and Rails. It follows what is written in the files, so what a framework connects by itself is not on it. Nothing in it moves by itself. It needs 60 columns and 18 rows, and from 112 columns on both halves stand next to each other.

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
- **Every step** of this turn, when the chat shows the short rows of Codex
- **The files that changed**
- **Systems:** your limits, how full the context is, the free memory and the branch, as lines of light that warn you

**Type `/panel` and press enter to hide it or show it again.** A click on its `×` or on the mark at the input line does the same, and so does `Ctrl+\`, also while you write. Codex gets the whole width at once, and the next tab starts the way you left it. It needs 150 columns and 28 rows. In a smaller window Codex has all of it.

**Drag the edge of a side to make it wider or narrower.** Codex follows while you drag and always keeps enough columns, and the next tab starts with the same widths. Two clicks on the edge bring the normal width back. The left side and the chess board work the same way.

### Your earlier chats, one click away

![Both sides open](docs/chats.png)

Type `/chats` and your earlier chats stand on the left, grouped by project: the one you are in first, pinned chats on top, worktrees of a repository together. Click one and it opens right there, without a separate screen.

- **The Codex app is included.** Both use the same list on your computer, so a chat from the app is here a moment later, and the other way round. Those without a project stand together under CODEX APP
- **Put them in your order:** drag a chat up or down inside its project, or the name of a whole project. New chats still come on top, and `reset` at the bottom sorts everything by time again
- **With the keyboard:** type to find, `↑` `↓`, enter. Esc brings you back to your text
- A chat that is still at work goes on in the background when you switch. Then the Enter is yours
- `/chats` again or the `×` closes it, and the next tab starts the way you left it

It needs 136 columns, and 176 for both sides. In a narrower window the side you ask for wins.

### Everything from one place

![The menu](docs/deck.png)

**Type `/`** and the commands of Moonstone stand in the same list as those of Codex. The arrows go through both, and a click works too.

Or press `Ctrl+K` in an empty box, or `Cmd+K`, or click on Rock. A menu opens over your chat with everything you can do, in plain words. Type two letters and press enter.

- The steps, chess, the map and your notes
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
| Orca, kitty, Ghostty, WezTerm | everything, with the chess pieces, the reactor, the faces, thumbnails and video |
| iTerm2, VS Code, Warp and others with full color | the same look, every step in full, both sides, menu, chess, map, notes and voice. The chess pieces are drawn with letters and Rock with blocks. The reactor, large pictures and video are left out |
| tmux, Zellij, screen and SSH | the same, so nothing heavy has to travel |
| without full color | plain Codex |

It is used every day in Orca. kitty, Ghostty and WezTerm get their pictures in the same way, but have not been tried as long. If something looks wrong there, `MOONSTONE_PICTURES=0 moonstone` turns the pictures off. Please [tell me](https://github.com/praneya0028/codex-moonstone/issues) about it.

## Commands

| Command | What it does |
| --- | --- |
| `moonstone` | Codex with this look. All of Codex's own arguments work |
| `/talk`, typed in the box | starts a live conversation |
| `/steps`, typed in the box | every step in full, or the short rows of Codex |
| `/chess`, typed in the box | opens or closes the board |
| `/map`, typed in the box | shows your project at a glance, its code and what has changed |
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
| `steps` | on | every step in full, `/steps` |
| `chess_level` | `3` | how well your opponent plays, from 1 to 5 |
| `chats` | off | your earlier chats on the left of a wide window, `/chats` |
| `panel` | on | the right side of a wide window, `/panel` |
| `chats_width`, `panel_width`, `chess_width` | `0` | columns of the sides. You set them by dragging, and 0 is the normal width |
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
| click on a step | opens or folds it |
| drag the edge of a side | makes it wider or narrower. Two clicks bring the normal width back |
| drag a chat or a project on the left side | puts it in another place |
| wheel, Page Up, Page Down | go through the steps of all turns |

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

Moonstone starts the `codex` you have installed in a terminal of its own and passes its bytes through, in both directions. Right after Codex finishes drawing a frame, Moonstone paints on top: the lines around the input, colors, a label here and there. Codex never knows.

The steps in full come from the session file that Codex writes for every chat. Moonstone finds it by the message you have just sent, reads along and never writes to it. Then a full step stands where Codex has its short row. A row of Codex only goes when a full step stands for it. What the file does not know stays there as it is, and if two chats could be meant, you see the rows of Codex.

With a side open, Codex is told that the window is narrower. Then two things end at its edge: where Codex clears a line it only clears its own columns, and a click next to it does not reach it. With the chats on the left, Codex's first column stands further right, so its places on the screen, your clicks and the place of the cursor are moved by that many columns. If a new Codex ever uses a command that Moonstone does not know how to move, the left side closes by itself and Codex has its place back. An editor that Codex opens has the whole window.

That is also why updates are safe. Moonstone contains no Codex code. If a new Codex draws something Moonstone does not recognise, you simply see Codex's own look for that part.

Three rules keep it honest:

1. **Words are never changed.** What the model writes, what tools print and what a permission question says stays exactly as it is. A label is only restyled when Codex's own styling proves that it is a label. The reactor, the track and the wave use empty space only and go away when text comes. The small face takes the place of the dot in front of an answer. With `/steps` on, the short rows for the tools give way to full ones, with the text Codex has saved for them. Colors and other control characters that a tool printed are left out. New text needs up to half a second to settle, then it stands there exactly as Codex wrote it.
2. **Every key goes to Codex as it is.** The exceptions are the ones in the table above, what you do in a panel or on one of the sides and what you have switched on yourself.
3. **If anything goes wrong inside Moonstone, its look switches off** and Codex carries on.

## Is it safe?

- **It sends nothing.** There is no network code in it: no account, no tracking, no update check. Codex talks to its models as before.
- **It does not read your Codex login.** `moonstone setup` is the only command that changes a file of Codex. It keeps a copy next to it, `config.toml.before-moonstone`.
- **Your chats are only read.** For the steps in full Moonstone reads the session file of the chat you are in. To find it, it looks at the end of the files that Codex wrote to in the last seconds. With `/chats` open, it reads the list Codex keeps in `~/.codex` (name, folder, repository, time) with the `sqlite3` of your system, which cannot write there. Nothing of it leaves your computer.
- **Your project is only read.** With `/map` open, Moonstone reads the code files of the folder, without those that git ignores, and keeps nothing. It asks git what has changed every 2.5 seconds, in a way that takes no lock, so it never gets in the way of Codex. It reads no file larger than 400 KB and follows no links.
- **Your notes are yours.** They stay in one folder that only you can open. They go to Codex or to the clipboard when you press the key for it.
- **What the model gets is what Codex sends.** The tests compare the requests. What you ask Moonstone to do differently is different, of course: a picture is attached where Codex would type its path, a phone photo arrives as an upright JPEG, `wait_for_me` keeps a question open.
- **Text on the screen cannot press keys.** Nothing that a model, a web page or a file prints makes Moonstone type, approve or open something. Only your keys, your clicks and your voice do.
- **Your name** comes from the account on your computer and stays there.
- **Speech** is turned into text by the engines of macOS on your Mac. Moonstone saves nothing of it.
- **Chess is part of the program.** Your opponent asks nobody and saves nothing but the level you choose.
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
| the same while Codex works, with every step in full | 5 ms | 7 to 8 ms |
| the same in a turn with 60 commands and 18,000 lines of output | 5 ms | about 9 ms |

It is one program of 2 megabytes. While Codex works it uses about a fourteenth of one processor core, and about a tenth with a game of chess open. While nothing moves it only asks the terminal a few times a second whether the screen is still there. As long as you type the large pictures hold still, so a letter never waits behind one.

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
STEPS=1 tests/check.sh         # with every step in full
PANEL=1 CHATS=1 tests/check.sh # with both sides open, and with WIDE=1 in other widths
```

It runs `codex` and `moonstone` with the same keys and compares every screen, every cursor and every request to the model. With the steps in full, everything below the last step has to be the same. A [workflow](.github/workflows/codex.yml) runs it with the newest Codex. You can run it after an update too. The end looks like this:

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

**I see the short rows of Codex and not every step.** Type `/steps`. Turns from before you opened this tab follow with your next message. While a side chat is open and with a Codex older than 0.160 you always see its own rows.

**I want to select text in a step with the mouse.** The mouse belongs to Codex here. Hold Option (Shift in some terminals) while you drag, and the terminal selects as everywhere else.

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
| `src/session.rs`, `src/work.rs`, `src/ink.rs` | reads along in the session file, shows every step in full, and its colors |
| `src/slash.rs` | our commands in the list for `/` |
| `src/chess.rs`, `src/board.rs`, `src/pieces.rs` | the rules and the opponent, the board, and the pieces |
| `src/atlas.rs`, `src/about.rs`, `src/areas.rs` | reads a project, finds words for its files and splits it into a few areas |
| `src/chart.rs`, `src/map.rs` | puts the areas into boxes with lines, and shows code and changes |
| `src/notes.rs` | writing, drawing, saving, handing over |
| `src/chats.rs`, `src/sidebar.rs`, `src/sides.rs`, `src/deck.rs` | the left side, the right side, how wide they are, and the menu |
| `src/pictures.rs`, `src/paste.rs`, `src/player.rs` | attached pictures and video |
| `src/voice.rs`, `src/voice/live.rs`, `voice/moonstone-voice.swift` | talking, and the live conversation |
| `src/recall.rs`, `src/keys.rs`, `src/answers.rs` | old prompts, keys, answers of the terminal |
| `src/setup.rs`, `src/statusline.rs`, `src/config.rs` | the status bar and the settings |
| `src/color.rs`, `src/avatar.rs`, `src/sound.rs` | themes, the companion in blocks, sounds |
| `tests/` | the comparison with Codex and its fake model |

For tests of your own there are `MOONSTONE_CODEX` (another program instead of `codex`), `MOONSTONE_AUDIO_FILE` (a recording instead of the microphone), `MOONSTONE_SPEAKER` and `MOONSTONE_PLAYER` (other programs instead of `say` and `afplay`), `MOONSTONE_COPY` (another program instead of the clipboard) and `MOONSTONE_THEME`.

## License

Apache-2.0, see [LICENSE](LICENSE). Moonstone is an independent project. It is not made, sponsored or endorsed by OpenAI or anyone else. Codex is a product of OpenAI. All other names belong to their owners.
