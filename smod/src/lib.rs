//! LetMeFish for Sunrise (native .smod): the hooks that feed the
//! pure-logic engine in `engine.rs`.
//!
//! The engine keeps all state behind one mutex; the hooks do the game's I/O:
//! - `client_tick_pre` polls the local player's fishing hook through
//!   `client_session().client_fishing_hook()` and notes a bite to the
//!   engine — the read carries the bobber's position and whether a fish
//!   is biting, so no sound hook is needed (the old Preview build had
//!   no bobber read at all and heard the splash instead, which the
//!   sound-hook version mismatch blocked). The engine still checks the
//!   bite against the cast that went out (in range, in the cast
//!   direction, at least 100 ticks after it), so the read cannot reel
//!   a line that is not this session's. Then it reads the local
//!   player's inventory from the open menu, runs the engine, and acts
//!   on its answer: hotbar selection, rod swaps and junk throws
//!   through menu clicks, reel-in/recast through a raw `UseItem`
//!   packet;
//! - `right_click_item` notes the player's own casts and reels, so a
//!   session starts only on a cast by hand and ends on a reel by hand;
//! - `register_client_commands` declares `/autofish` (plus its `/letmefish` alias and the `/lmf` short alias) and their usages to
//!   the chat tree, each with an executor, so typing it colours and
//!   completes like the game's own commands instead of showing red as
//!   unknown;
//! - `register` declares the nine settings on the mod's page, in Fishing and Timing clusters;
//! - `client_player_logging_in` resets the session per connection.
//!
//! The nine registered settings hold the values the settings page
//! edits. The junk list lives in the mod's own file under the game's
//! `config/` folder (`autofish-junk` holds the comma-joined list), so
//! the commands can still change it. This is the first Sunrise build,
//! so there is no previous .smod saved state to migrate: state starts
//! fresh (the .hmod 1.0.5's state lives in the Horizon game, which
//! this build cannot reach).
//!
//! Chat lines the mod prints are branded in two colours — the tag amber
//! (#dc8d2c) and bold, the message body moon grey (#c3c6cf) — in the glue
//! `say()` helper only; the engine keeps returning plain lines.

use mod_api::{
    self, ClientHost, ClientPlayerLoggingInEvent, ClientTickPreEvent, Command,
    CommandArgument, CommandArgumentValue, CommandInvocation, Flow, Hooks, Host, HostSide, Identifier, ItemKey,
    MenuClick, RegisterClientCommandsEvent, Registrar, RegistrationContext, RightClickItemEvent,
    ServerboundPlayPacket, SettingChangedEvent, SettingKey, SettingSpec, SettingValue, SwapWith,
    Text,
};
use mod_api::text::TextStyle;
use std::sync::{LazyLock, Mutex};

mod engine;

/// The settings the mod's page edits; the junk list lives in the
/// `autofish-junk` file, so the commands can still change it.
const REGISTERED_SETTINGS: [&str; 9] = [
    "enabled",
    "mode",
    "mode_v2",
    "protect_at",
    "recast_delay",
    "catch_delay",
    "jitter_enabled",
    "jitter_max",
    "junk_enabled",
];

const JUNK_FILE: &str = "autofish-junk";

/// The player's own inventory menu, as the client shows it: 46 slots
/// (crafting result, grid and armour, then the main inventory and the
/// hotbar).
const INVENTORY_MENU_SLOTS: usize = 46;

/// The `UseItem` packet's hand: the main hand.
const MAIN_HAND: u32 = 0;

/// The owner-bound keys `register` returned for the nine settings.
#[derive(Clone, Copy)]
struct SettingKeys {
    enabled: SettingKey,
    mode: SettingKey,
    mode_v2: SettingKey,
    protect_at: SettingKey,
    recast_delay: SettingKey,
    catch_delay: SettingKey,
    jitter_enabled: SettingKey,
    jitter_max: SettingKey,
    junk_enabled: SettingKey,
}

static SETTING_KEYS: LazyLock<Mutex<Option<SettingKeys>>> =
    LazyLock::new(|| Mutex::new(None));

#[derive(Default)]
struct Mod {
    /// Whether a failed packet send has been told to the player this
    /// session, so a refused send does not spam chat every tick.
    send_failed: Mutex<bool>,
}

/// The registered setting key for a setting name, if `register` ran.
fn setting_key(name: &str) -> Option<SettingKey> {
    let keys = SETTING_KEYS.lock().unwrap_or_else(|e| e.into_inner());
    let keys = (*keys)?;
    Some(match name {
        "enabled" => keys.enabled,
        "mode" => keys.mode,
        "mode_v2" => keys.mode_v2,
        "protect_at" => keys.protect_at,
        "recast_delay" => keys.recast_delay,
        "catch_delay" => keys.catch_delay,
        "jitter_enabled" => keys.jitter_enabled,
        "jitter_max" => keys.jitter_max,
        "junk_enabled" => keys.junk_enabled,
        _ => return None,
    })
}

/// One file under the game's `config/` folder as text, if it exists
/// and is UTF-8.
fn read_file(host: &dyn ClientHost, name: &str) -> Option<String> {
    std::fs::read_to_string(host.config_dir().join(name)).ok()
}

/// Replace one file under the game's `config/` folder with `text`.
fn write_file(host: &dyn ClientHost, name: &str, text: &str) {
    let _ = std::fs::create_dir_all(host.config_dir());
    let _ = std::fs::write(host.config_dir().join(name), text);
}

/// Read the settings and data files into the engine. The registered settings
/// come from the host's typed reads; the junk list comes from its file.
fn load(host: &dyn ClientHost) {
    let junk = read_file(host, JUNK_FILE);
    engine::load(&|key| match key {
        "enabled" => setting_key(key)
            .and_then(|k| host.setting_bool(k).ok())
            .map(|b| b.to_string()),
        "jitter_enabled" => setting_key(key)
            .and_then(|k| host.setting_bool(k).ok())
            .map(|b| b.to_string()),
        "junk_enabled" => setting_key(key)
            .and_then(|k| host.setting_bool(k).ok())
            .map(|b| b.to_string()),
        // The mode the 1.0.3 slider saved (1..4), read as a range:
        // the only way to see a 1.0.3 value — the host answers None
        // for a key no range is registered under. The engine migrates
        // it to the choice below on load.
        "mode" => setting_key(key)
            .and_then(|k| host.setting_f64(k).ok())
            .map(|f| format!("{f}")),
        // The mode is a choice on the settings page: the host keeps
        // the option index, and the engine's modes are index + 1.
        "mode_v2" => setting_key(key)
            .and_then(|k| host.setting_choice(k).ok())
            .map(|i| format!("{i}")),
        "protect_at" => setting_key(key)
            .and_then(|k| host.setting_f64(k).ok())
            .map(|f| format!("{}", f as u64)),
        "recast_delay" => setting_key(key)
            .and_then(|k| host.setting_f64(k).ok())
            .map(|f| format!("{}", f as u64)),
        "catch_delay" => setting_key(key)
            .and_then(|k| host.setting_f64(k).ok())
            .map(|f| format!("{}", f as u64)),
        "jitter_max" => setting_key(key)
            .and_then(|k| host.setting_f64(k).ok())
            .map(|f| format!("{}", f as u64)),
        "junk" => junk.clone(),
        _ => None,
    });
}

/// Write the engine's queued store writes: registered settings through the
/// host, the junk list through its file.
fn persist(host: &mut dyn ClientHost) {
    let store = engine::take_store();
    if store.is_empty() {
        return;
    }
    for (key, value) in store {
        if key == "junk" {
            write_file(host, JUNK_FILE, &value);
        } else if REGISTERED_SETTINGS.contains(&key.as_str()) {
            if let Some(k) = setting_key(&key) {
                let setting = match key.as_str() {
                    "mode" => value
                        .parse::<f64>()
                        .map(SettingValue::Range)
                        .unwrap_or(SettingValue::Range(2.0)),
                    "mode_v2" => value
                        .parse::<usize>()
                        .map(SettingValue::Choice)
                        .unwrap_or(SettingValue::Choice(1)),
                    "protect_at" | "recast_delay" | "catch_delay" | "jitter_max" => value
                        .parse::<f64>()
                        .map(SettingValue::Range)
                        .unwrap_or(SettingValue::Range(0.0)),
                    _ => SettingValue::Toggle(value == "true"),
                };
                let _ = host.set_setting(k, setting);
            }
        }
    }
}

/// A `minecraft:` id, or None when it does not parse.
fn ident(text: &str) -> Option<Identifier> {
    Identifier::parse(text).ok()
}

/// The fishing rod's item key, if the registry knows it.
fn rod_key(host: &dyn ClientHost) -> Option<ItemKey> {
    host.item_key(&ident("minecraft:fishing_rod")?)
}

/// An item's id (`minecraft:rotten_flesh`), for the junk list.
fn item_id(host: &dyn ClientHost, key: ItemKey) -> Option<String> {
    key.id(host).map(str::to_string)
}

/// An engine inventory slot (0..9 hotbar, 9..36 the rest) as a slot of
/// the player's inventory menu: the hotbar sits at 36..45, the main
/// inventory at 9..36.
fn menu_slot(slot: usize) -> usize {
    if slot < 9 {
        36 + slot
    } else {
        slot
    }
}

/// What the adapter saw this tick: the rods and junk of the local
/// player's inventory, read from the open menu. Empty when no player
/// is in a world, or when another menu is open (a chest, a furnace):
/// that menu's slots are not the player's inventory, so nothing is
/// read from it.
fn snapshot(host: &dyn ClientHost) -> engine::Snapshot {
    let mut snap = engine::Snapshot::default();
    let Some(player) = host.local_player() else {
        return snap;
    };
    let Some(selected) = player.selected_slot(&*host) else {
        return snap;
    };
    snap.selected = selected;
    let Some(menu) = player.container_menu(&*host) else {
        return snap;
    };
    if menu.slot_count(&*host) != Some(INVENTORY_MENU_SLOTS) {
        return snap;
    }
    let Some(rod) = rod_key(host) else {
        return snap;
    };
    for slot in 0..36usize {
        let Some(Some(stack)) = menu.slot(&*host, menu_slot(slot)) else {
            continue;
        };
        if let Some(item) = item_id(host, stack.item()) {
            snap.junk.push(engine::JunkSlot { slot, item });
        }
        if stack.item() == rod {
            let rod = engine::Rod {
                damage: stack.damage() as i32,
                max_damage: host.max_damage(stack.item()).unwrap_or(0) as i32,
            };
            if slot < 9 {
                snap.hotbar.push(engine::RodSlot { slot, rod });
            } else {
                snap.inventory_rods.push(engine::RodSlot { slot, rod });
            }
            if slot == selected {
                snap.held = Some(rod);
            }
        }
    }
    snap
}

/// Whether the player holds a fishing rod in the selected slot.
fn held_is_rod(host: &dyn ClientHost) -> bool {
    let Some(player) = host.local_player() else {
        return false;
    };
    let Some(selected) = player.selected_slot(&*host) else {
        return false;
    };
    let Some(menu) = player.container_menu(&*host) else {
        return false;
    };
    if menu.slot_count(&*host) != Some(INVENTORY_MENU_SLOTS) {
        return false;
    }
    let Some(rod) = rod_key(host) else {
        return false;
    };
    matches!(menu.slot(&*host, menu_slot(selected)), Some(Some(stack)) if stack.item() == rod)
}

/// The player's look (yaw, pitch) from the camera, for the `UseItem`
/// packet's aim; (0, 0) when the camera cannot be read.
fn look(host: &dyn ClientHost) -> (f32, f32) {
    let Some(camera) = host.camera_entity() else {
        return (0.0, 0.0);
    };
    let Some(rotation) = camera.rotation(&*host) else {
        return (0.0, 0.0);
    };
    (rotation[0], rotation[1])
}

/// The camera's position; (0, 0, 0) when it cannot be read.
fn camera_pos(host: &dyn ClientHost) -> [f64; 3] {
    host.camera_entity()
        .and_then(|camera| camera.position(&*host))
        .unwrap_or([0.0; 3])
}

/// The look direction as a unit vector, from the camera's yaw and
/// pitch (yaw 0 faces +Z, pitch positive looks down). Used for the
/// bite check: the bobber lands in the cast direction.
fn look_dir(host: &dyn ClientHost) -> [f64; 3] {
    let (yaw, pitch) = look(host);
    let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
    [
        (-yaw.sin() * pitch.cos()) as f64,
        (-pitch.sin()) as f64,
        (yaw.cos() * pitch.cos()) as f64,
    ]
}

/// A Minecraft protocol VarInt (LEB128, seven bits a byte).
fn write_varint(out: &mut Vec<u8>, mut value: u32) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

/// Send one branded chat line: the tag in amber (#dc8d2c), bold, and the
/// message body in moon grey (#c3c6cf), two spans in one line. Built in
/// the glue `say()` helper only; the engine keeps returning plain lines.
/// `TextStyle` is `#[non_exhaustive]`, so it is built from its default
/// and the fields set, not from a struct literal.
fn say(host: &mut dyn ClientHost, line: &str) {
    let mut tag_style = TextStyle::default();
    tag_style.color = Some("#dc8d2c".to_string());
    tag_style.bold = Some(true);
    let mut body_style = TextStyle::default();
    body_style.color = Some("#c3c6cf".to_string());
    let text = Text::literal("[LetMeFish] ")
        .with_style(tag_style)
        .append(Text::literal(line).with_style(body_style));
    let _ = host.chat_line(text);
}

/// Send the engine's answer: its chat lines, branded.
fn answer(host: &mut dyn ClientHost, lines: Vec<String>) {
    for line in lines {
        say(host, &line);
    }
}

/// Send the reel-in / recast as a raw `UseItem` packet: main hand,
/// the engine's sequence, and the player's look. False when the
/// packet was refused; the first refusal of a session is told to the
/// player once, the rest stay silent.
fn send_use_item(host: &mut dyn ClientHost, sequence: i32, reported: &Mutex<bool>) -> bool {
    let Some(id) = ident("minecraft:use_item") else {
        return false;
    };
    let (yaw, pitch) = look(host);
    // Vanilla `ServerboundUseItemPacket`: VarInt hand, VarInt sequence,
    // big-endian float yaw, big-endian float pitch.
    let mut body = Vec::with_capacity(16);
    write_varint(&mut body, MAIN_HAND);
    write_varint(&mut body, sequence as u32);
    body.extend_from_slice(&yaw.to_be_bytes());
    body.extend_from_slice(&pitch.to_be_bytes());
    match host.send_packet(ServerboundPlayPacket::new(id, body)) {
        Ok(()) => true,
        Err(error) => {
            let mut reported = reported.lock().unwrap_or_else(|e| e.into_inner());
            if !*reported {
                *reported = true;
                say(
                    host,
                    &format!("AutoFish: Could not send the fishing packet: {error:?}"),
                );
            }
            false
        }
    }
}

/// Swap the rod in inventory slot `from` into hotbar slot `to`, after
/// checking both slots still hold what the snapshot said they hold.
/// False when anything does not match, or the click was refused.
fn do_swap(host: &mut dyn ClientHost, snap: &engine::Snapshot, from: usize, to: usize) -> bool {
    let Some(player) = host.local_player() else {
        return false;
    };
    let Some(menu) = player.container_menu(&*host) else {
        return false;
    };
    if menu.slot_count(&*host) != Some(INVENTORY_MENU_SLOTS) {
        return false;
    }
    let Some(expected) = snap.inventory_rods.iter().find(|r| r.slot == from) else {
        return false;
    };
    let Some(rod) = rod_key(host) else {
        return false;
    };
    let source_ok = matches!(menu.slot(&*host, menu_slot(from)), Some(Some(stack)) if stack.item() == rod && stack.damage() as i32 == expected.rod.damage);
    if !source_ok {
        return false;
    }
    // The hotbar slot it lands in must hold what the snapshot says the
    // hand holds: the held rod, a listed stack, or nothing.
    let dest_ok = match menu.slot(&*host, menu_slot(to)) {
        Some(Some(stack)) => {
            if stack.item() == rod {
                snap.held.is_some_and(|held| held.damage == stack.damage() as i32)
            } else {
                snap.junk.iter().any(|j| {
                    j.slot == snap.selected
                        && item_id(host, stack.item()).as_ref() == Some(&j.item)
                })
            }
        }
        Some(None) => {
            snap.held.is_none() && !snap.junk.iter().any(|j| j.slot == snap.selected)
        }
        None => false,
    };
    if !dest_ok {
        return false;
    }
    menu.click(
        &mut *host,
        &[MenuClick::Swap {
            slot: menu_slot(from),
            with: SwapWith::Hotbar(to as u8),
        }],
    )
}

/// Throw away the junk in inventory slot `slot`, after checking it
/// still holds the listed item. False when anything does not match,
/// or the click was refused.
fn do_drop(host: &mut dyn ClientHost, snap: &engine::Snapshot, slot: usize) -> bool {
    let Some(player) = host.local_player() else {
        return false;
    };
    let Some(menu) = player.container_menu(&*host) else {
        return false;
    };
    if menu.slot_count(&*host) != Some(INVENTORY_MENU_SLOTS) {
        return false;
    }
    let Some(expected) = snap.junk.iter().find(|j| j.slot == slot) else {
        return false;
    };
    let matches = match menu.slot(&*host, menu_slot(slot)) {
        Some(Some(stack)) => item_id(host, stack.item()).as_ref() == Some(&expected.item),
        _ => false,
    };
    if !matches {
        return false;
    }
    menu.click(
        &mut *host,
        &[MenuClick::Throw {
            slot: menu_slot(slot),
            whole_stack: true,
        }],
    )
}

/// Poll the local player's fishing hook: when a fish is biting, note
/// the bobber's position to the engine, which checks it against the
/// cast that went out before it counts as a bite. Called at the start
/// of every tick, before `engine::tick` consumes the bite.
fn poll_bite(host: &dyn ClientHost) {
    let Some(hook) = host.client_session().client_fishing_hook() else {
        return;
    };
    if hook.biting {
        engine::note_bite([hook.position.x, hook.position.y, hook.position.z]);
    }
}

/// Render one parsed argument back to the text the player typed: a
/// `String` (word/string/greedy text) arrives as typed, numbers as
/// decimal.
fn render_argument(value: &CommandArgumentValue) -> String {
    match value {
        CommandArgumentValue::String(text) => text.clone(),
        CommandArgumentValue::Integer(n) => n.to_string(),
        CommandArgumentValue::Long(n) => n.to_string(),
        CommandArgumentValue::Number(n) => {
            if n.fract() == 0.0 && n.is_finite() {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        CommandArgumentValue::Boolean(b) => b.to_string(),
        _ => String::new(),
    }
}

/// Rebuild the typed command line from a v3 invocation, WITH a leading
/// slash: the engine's `command()` strips an optional `/` and answers the
/// bare root, so the rebuilt line keeps the slash exactly as typed.
fn rebuild_command_line(literals: &[String], arguments: &[CommandArgument]) -> String {
    let mut line = format!("/{}", literals.join(" "));
    for argument in arguments {
        line.push(' ');
        line.push_str(&render_argument(&argument.value));
    }
    line
}

/// One registered usage's executor: rebuild the command line the engine
/// answers (`"/" + literals + rendered arguments`, exactly as the player
/// typed it) and run it like the old `command` hook did. Returns `Some(0)`
/// on success; `None` when the mod is off or the line is not one of the
/// mod's commands.
fn execute_command(host: &mut dyn ClientHost, invocation: &CommandInvocation) -> Option<i32> {
    if !host.on(engine::ID) {
        return None;
    }
    load(host);
    let line = rebuild_command_line(&invocation.literals, &invocation.arguments);
    let out = engine::command(&line)?;
    answer(host, out.lines);
    persist(host);
    Some(0)
}

/// The settings-page cluster a setting belongs to. Every key in
/// REGISTERED_SETTINGS must map here; an unmapped key is a bug, not a
/// silent misfiling under another cluster.
fn setting_category(key: &str) -> &'static str {
    match key {
        // Fishing behaviour.
        "enabled" | "mode" | "mode_v2" | "protect_at" | "junk_enabled" => "Fishing",
        // Timing.
        "recast_delay" | "catch_delay" | "jitter_enabled" | "jitter_max" => "Timing",
        _ => panic!("LetMeFish setting without a cluster: {key}"),
    }
}

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        let enabled = r.register_setting(SettingSpec::toggle("enabled", "LetMeFish", true));
        // The mode is a choice, not a slider: the page's button cycles
        // the named modes, so the player can see what each one does.
        // Default index 1 = mode 2, the previous default. The old
        // 1–4 slider stays registered beside it, as the only way to
        // read a mode saved by 1.0.3 — the host answers None for a key
        // no setting is registered under — and the engine migrates
        // that value to this choice on load, keeping the two in sync.
        let mode = r.register_setting(SettingSpec::range("mode", "Mode (1–4)", 1.0, 4.0, 1.0, 2.0));
        let mode_v2 = r.register_setting(SettingSpec::choice(
            "mode_v2",
            "Mode",
            [
                "Current rod",
                "Current rod + break protection",
                "All rods",
                "All rods + break protection",
            ],
            1,
        ));
        let protect_at =
            r.register_setting(SettingSpec::range("protect_at", "Protect at", 1.0, 20.0, 1.0, 5.0));
        let recast_delay = r.register_setting(SettingSpec::range(
            "recast_delay",
            "Recast delay",
            0.0,
            100.0,
            1.0,
            17.0,
        ));
        let catch_delay = r.register_setting(SettingSpec::range(
            "catch_delay",
            "Catch delay",
            0.0,
            20.0,
            1.0,
            0.0,
        ));
        let jitter_enabled =
            r.register_setting(SettingSpec::toggle("jitter_enabled", "Random delays", true));
        let jitter_max = r.register_setting(SettingSpec::range(
            "jitter_max",
            "Jitter range",
            0.0,
            20.0,
            1.0,
            5.0,
        ));
        let junk_enabled =
            r.register_setting(SettingSpec::toggle("junk_enabled", "Junk filter", false));
        if let (
            Ok(enabled),
            Ok(mode),
            Ok(mode_v2),
            Ok(protect_at),
            Ok(recast_delay),
            Ok(catch_delay),
            Ok(jitter_enabled),
            Ok(jitter_max),
            Ok(junk_enabled),
        ) = (
            enabled, mode, mode_v2, protect_at, recast_delay, catch_delay, jitter_enabled,
            jitter_max, junk_enabled,
        ) {
            let mut keys = SETTING_KEYS.lock().unwrap_or_else(|e| e.into_inner());
            *keys = Some(SettingKeys {
                enabled,
                mode,
                mode_v2,
                protect_at,
                recast_delay,
                catch_delay,
                jitter_enabled,
                jitter_max,
                junk_enabled,
            });
        }
        // Settings are grouped on the mod's page: fishing behaviour in
        // one cluster, timing in another. The junk filter sits with
        // Fishing rather than in a one-setting Filter cluster.
        for key in REGISTERED_SETTINGS {
            let _ = r.categorize_setting(key, setting_category(key));
        }
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPreEvent) {
        if !host.on(engine::ID) {
            // Off: forget the session, so turning it back on does not
            // mistake the next cast by hand for a reel.
            engine::reset();
            return;
        }
        load(host);
        poll_bite(host);
        let snap = snapshot(host);
        let out = engine::tick(snap.clone());
        let mut failed = false;
        if let Some(slot) = out.select_slot {
            if host.select_hotbar_slot(slot as u8).is_err() {
                failed = true;
            }
        }
        if !failed {
            if let Some((from, to)) = out.swap {
                if !do_swap(host, &snap, from, to) {
                    failed = true;
                }
            }
        }
        if !failed && out.use_rod {
            if send_use_item(host, out.sequence, &self.send_failed) {
                if out.cast_out {
                    // The recast went out: record where from and in
                    // which direction, so a later bite can be
                    // checked against the cast.
                    engine::note_cast(camera_pos(host), look_dir(host));
                }
            } else {
                failed = true;
            }
        }
        if failed && out.use_rod {
            // The cast never went out: try again after the recast delay
            // instead of waiting for a bite that cannot come.
            engine::cast_failed();
        }
        if let Some(slot) = out.drop_slot {
            do_drop(host, &snap, slot);
        }
        answer(host, out.lines);
        persist(host);
    }

    fn right_click_item(
        &self,
        host: HostSide<'_>,
        _event: &mut RightClickItemEvent<'_>,
    ) -> Flow {
        // A both-sides hook: this mod only runs on the client.
        let HostSide::Client(host) = host else {
            return Flow::Continue;
        };
        if !host.on(engine::ID) {
            return Flow::Continue;
        }
        load(host);
        if !held_is_rod(host) {
            return Flow::Continue;
        }
        // The player's own use: a reel when the line is out, a cast
        // otherwise. The mod's own uses go out as packets, never
        // through here, so they are never mistaken for the player's.
        // The cast's origin and look direction go with it, for the
        // bite check.
        engine::note_player_use(engine::line_out(), camera_pos(host), look_dir(host));
        Flow::Continue
    }

    fn register_client_commands(
        &self,
        _host: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        // Declare every usage to the chat tree, each with its executor
        // attached, so the client colours, completes and lists them as
        // the game's own instead of showing red. The usages come from
        // the engine, so the tree cannot drift from what the mod
        // actually runs. Asked at connect, never per frame; level 0
        // throughout, the only level a client command may have.
        for usage in engine::COMMAND_USAGES {
            event
                .commands
                .push(Command::new(usage).executes_client(execute_command));
        }
    }

    fn setting_changed(&self, _host: &dyn Host, _event: &mut SettingChangedEvent<'_>) {
        // No refresh here: load() re-reads the settings on every tick
        // and command, so the new value is picked up at once.
    }

    fn client_player_logging_in(
        &self,
        host: &mut dyn ClientHost,
        _event: &mut ClientPlayerLoggingInEvent,
    ) {
        if let Ok(mut reported) = self.send_failed.lock() {
            *reported = false;
        }
        if !host.on(engine::ID) {
            return;
        }
        load(host);
        engine::reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuild_command_line_has_leading_slash() {
        assert_eq!(
            rebuild_command_line(&["autofish".to_string(), "status".to_string()], &[]),
            "/autofish status"
        );
        assert_eq!(rebuild_command_line(&["lmf".to_string()], &[]), "/lmf");
    }

    #[test]
    fn setting_categories_cover_every_setting() {
        for key in REGISTERED_SETTINGS {
            assert!(!setting_category(key).is_empty(), "empty cluster for {key}");
        }
        assert_eq!(setting_category("enabled"), "Fishing");
        assert_eq!(setting_category("mode"), "Fishing");
        assert_eq!(setting_category("mode_v2"), "Fishing");
        assert_eq!(setting_category("protect_at"), "Fishing");
        assert_eq!(setting_category("junk_enabled"), "Fishing");
        assert_eq!(setting_category("recast_delay"), "Timing");
        assert_eq!(setting_category("catch_delay"), "Timing");
        assert_eq!(setting_category("jitter_enabled"), "Timing");
        assert_eq!(setting_category("jitter_max"), "Timing");
    }
}
