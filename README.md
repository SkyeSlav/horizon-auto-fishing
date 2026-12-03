# LetMeFish

<p align="center"><img src="logo.png" alt="LetMeFish logo: a fishing rod inside a white loop on a dark background" width="180"></p>

<p align="center">
  <a href="https://github.com/SkyeSlav/letmefish/releases/latest"><img src="https://img.shields.io/github/v/release/SkyeSlav/letmefish" alt="Latest release"></a>
  <a href="https://github.com/SkyeSlav/letmefish/actions/workflows/release.yml"><img src="https://github.com/SkyeSlav/letmefish/actions/workflows/release.yml/badge.svg" alt="Release build status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/SkyeSlav/letmefish" alt="License: MIT"></a>
  <a href="https://github.com/SkyeSlav/letmefish/commits/main"><img src="https://img.shields.io/github/last-commit/SkyeSlav/letmefish" alt="Last commit"></a>
</p>

<p align="center">
  <a href="https://github.com/SkyeSlav/letmefish/stargazers"><img src="https://img.shields.io/github/stars/SkyeSlav/letmefish" alt="Stars"></a>
  <a href="https://github.com/SkyeSlav/letmefish/releases/latest"><img src="https://img.shields.io/github/downloads/SkyeSlav/letmefish/total" alt="Downloads"></a>
  <a href="https://github.com/SkyeSlav/letmefish"><img src="https://img.shields.io/github/languages/top/SkyeSlav/letmefish" alt="Top language"></a>
  <a href="https://github.com/starling-client/starling"><img src="https://img.shields.io/badge/Starling-Preview%207-1f1e48" alt="Built for Starling Preview 7"></a>
</p>

Auto fishing for Starling: you cast first, and the mod reels in on the bite and casts again. Idea inspired by Simple Auto Fishing, Auto Fishing + and 
Auto Fisher Pro — a clean-room Rust reimplementation, no code copied.

Built for Starling. The `.smod` is a Sunrise native mod, so it also
runs on Sunrise (Starling's upstream). Originally built for Horizon; the current
build is the `.smod` below — the `.hmod` is frozen at 1.0.5, see
[Legacy (.hmod)](#legacy-hmod).

> **Releases:** grab the ready-built file from the [latest release](https://github.com/SkyeSlav/letmefish/releases/latest) — no build needed. 
`letmefish-1.1.1.smod` is the Sunrise native build (SDK `814d486a`,
game 26.3). It loads on Starling Preview 7, and the bite and reel-in
were proven there on a live server.

- **You cast first** — the mod never casts on its own. Cast by hand and it takes over: reel in on the bite, then cast again after the recast delay (default 17 
ticks). Reel in by hand and it stops until you cast again.
- **Random delays** — every delay gets a small random extra (up to 5 ticks by default).
- **Break protection** — a rod is not used once the protect-at threshold (default 5) or fewer durability remain. Set it to 1 to fish a rod down to its last 
durability.
- **Rod swapping** — in the all-rods modes, a worn-out rod is swapped for the freshest rod in your hotbar or inventory.
- **Bobber-killed recast** — if the server kills the bobber, the rod is cast again after the delay.
- **Junk filter** — off by default, with an empty list. It only throws away items you list and turn on — whole stacks, one stack per tick.
- **Two-color chat** — chat lines carry an amber bold `[LetMeFish]` tag and a moon-grey message.

This mod automates fishing input: it sends the reel and cast inputs for you, and swaps rods and throws junk with inventory clicks. Many servers forbid AFK or 
automated fishing, or flag it with an anticheat — using it can get you banned. Check the server's rules first.

## Install

### Sunrise (`.smod`, 1.1.1)

Targets Starling; also compatible with Sunrise (Starling's upstream).

Download `letmefish-1.1.1.smod` from the
[latest release](https://github.com/SkyeSlav/letmefish/releases/latest),
then install it in the Sunrise launcher: Mods > Installed > Add from
source > Local `.smod` file. Or copy it into the instance's
`sunrise-native-mods/` folder and add `mod.auto_fishing:true` to
`sunrise-mods.txt` in the same game folder. You can also install
straight from this repo (Add from source > Repository); the launcher
builds it from `smod/`.

Newly installed mods are off by default — enable it on the Mods page.
First install shows a trust notice: a native `.smod` runs unsandboxed
on your machine, so the launcher asks you to confirm it comes from a
source you trust. The install must allow native code.

The `.smod` reads the bite straight from the game's fishing hook, so
it no longer listens for the splash sound the old `.hmod` needed.

Build it from this repo if you want (needs Rust 1.99+ and the
`cargo sunrise-mod` tool; the tool fetches the pinned SDK itself):

```sh
cd smod && cargo sunrise-mod build   # target/sunrise-mod/letmefish-1.1.1.smod
```

## Commands

`/autofish`, `/letmefish` and `/lmf` do the same thing — use whichever you
prefer. `/autofish` is the one the help lists.

- `/autofish` — status: `[LetMeFish] AutoFish: On - mode 2 ...`.
- `/autofish toggle` — turn auto fishing on/off.
- `/autofish mode <1-4>` — 1 current rod, 2 + break protection, 3 all rods, 4 + break protection.
- `/autofish protect <durability>` — swap/stop using a rod once this much durability remains (1–20, default 5).
- `/autofish delay <ticks>` — wait before recasting after a catch (0–100, default 17).
- `/autofish catch <ticks>` — wait after the bite before reeling in (0–20, default 0).
- `/autofish jitter <ticks>` — random extra delay, up to N ticks (0–20, default 5).
- `/autofish jitter on/off` — random delays on/off.
- `/autofish junk on/off` — throw away listed junk (default off).
- `/autofish junk add <item> / remove <item> / list / clear / preset` — manage the junk list.
- `/autofish help` — lists the commands.

The settings page (Options > Mods > LetMeFish) has the same settings,
grouped into two clusters: Fishing (toggle, mode, break protection, junk
filter) and Timing (the two delays, the random delays).

## How it works

- A fishing session starts only when you cast by hand. From then on the mod reels in on the bite, and casts again after the delay, until you reel in by hand or 
turn the mod off.
- The bite comes from the game's own fishing hook read, checked against the cast that went out (in range, in the cast
direction) — no splash sound involved.
- If the rod you are holding is about to break, the mod swaps in the freshest usable rod it can find in your hotbar or inventory — in the all-rods modes — and 
never casts with a rod at the protect-at threshold or fewer durability in the protected modes.
- The junk filter throws away the whole stack of one listed item per tick, and only while it is on and the list is not empty — including when you are not 
fishing.

## Legacy (.hmod)

- **1.0.5 `.hmod`** (`hmod/`): the native mod for Starling 0.9.0 and the
  Horizon launcher, listed on the Horizon registry. Frozen — no new work
  goes here; new work is the `.smod` above. It hears the bite's splash
  sound instead of reading the hook, since the Horizon launcher mod API
  has no bobber read.
- **`.hnmod` (Starling 0.8.0): discontinued.** No longer published or
  tested.

## Layout

- `smod/`: the 1.1.1 native `.smod` (Rust crate on the Sunrise mod API) — the same engine, with the game-facing code in `src/lib.rs`.
- `hmod/`: the frozen 1.0.5 `.hmod` source.
- `horizon-registry.toml`: name, summary, description, authors and license for the Horizon registry entry.

## License

MIT, see [LICENSE](LICENSE).
