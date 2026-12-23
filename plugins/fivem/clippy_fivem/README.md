# clippy_fivem

> **For FiveM Server Owners & Developers Only**
> This is a **server-side FiveM resource** meant to be installed in a FiveM server's `resources/` folder.
> **Regular players cannot install or run this** — if you just want to clip gameplay, download the [Clippy desktop app](https://github.com/Gravxd/clippy/releases/latest/download/Clippy-Setup.exe) and enable **Game Events** in **Settings → Games → Game Events** (or during setup).

Sends kills, deaths, and custom server moments from a FiveM server to [Clippy](https://github.com/Gravxd/clippy) running on the player's PC. Players with Clippy get automatic clips (or timeline bookmarks when Full Session Recording is on); players without Clippy notice nothing.

- **Frameworks:** Qbox, QBCore, ox_core, ESX, or standalone (auto-detected).
- **In-game menu:** `/clippy` lets players toggle events, pick clip length (`15s` / `30s` / `60s` / `Full`), configure per-lobby overrides, choose privacy details, and test their connection.
- **100% local & private:** Events go directly from the player's FiveM client to Clippy on `127.0.0.1`. Nothing is uploaded, and other players are only ever identified by server ID (never names).
- **Lightweight:** Event-driven (0.00 ms idle resmon). No polling loops unless the optional `crash` event is enabled while driving.

## Server Installation

Requires [ox_lib](https://github.com/overextended/ox_lib). No build step required.

1. Extract the `clippy_fivem` folder into your server's `resources/` directory.
2. Start it in `server.cfg` **after** `ox_lib`, your framework, and `ox_inventory` (if used):

   ```cfg
   ensure ox_lib
   ensure qbx_core
   ensure ox_inventory
   ensure clippy_fivem
   ```

3. *(Optional)* Customize `data/config.lua` (lobbies/buckets, privacy rules, server name, or custom events).

## Player Setup

1. Install [Clippy](https://github.com/Gravxd/clippy/releases/latest/download/Clippy-Setup.exe) on Windows 11.
2. Enable **Game Events** in Clippy during setup or under **Settings → Games → Game Events**.
3. Join the server and type `/clippy` (or bind a key under **Settings → Key Bindings → FiveM → Open Clippy settings**).

When **Full Session Recording** is off in Clippy (default), enabled events save a clip automatically. When **Full Session Recording** is on, enabled events drop timeline bookmarks in your session recording instead.

## Configuration (`data/config.lua`)

| Option | Default | Description |
|---|---|---|
| `enabled` | `true` | Server-wide switch |
| `framework` | `'auto'` | `'qbx'`, `'qb'`, `'ox'`, `'esx'`, or `'standalone'` |
| `serverName` | `nil` | Name shown in Clippy (falls back to `sv_projectName`, then `sv_hostname`) |
| `command` | `'clippy'` | Menu command (`false` disables command and keybind) |
| `buckets` | `{}` | Routing buckets players can configure independently in `/clippy` |
| `builtin` | `kill`, `death` | Built-in triggers (`kill`, `death`, `downed`, `shootout`, `crash`) |
| `privacy` | see file | Server-side ceiling for `weapon`, `location`, `vehicle`, `job`, `gang`, `players` (`'on'`, `'off'`, or `'never'`) |
| `events` | `{}` | Custom server events |

## Custom Events (Server Developers)

Define events in `data/config.lua` or register them dynamically from any resource:

```lua
-- Server-side registration
exports.clippy_fivem:registerEvent('heist:complete', {
    label = 'Heist Complete',
    description = 'You finish a heist',
    cooldownMs = 60000,
})

-- Trigger for specific player IDs (-1 is rejected)
exports.clippy_fivem:triggerEvent({ playerSrc }, 'heist:complete', {
    label = 'Pacific Standard',
    note = 'Vault cleared',
})
```

### Client Exports

```lua
exports.clippy_fivem:isEnabled()         -- server + player allow events
exports.clippy_fivem:isEnabled('kill')   -- and this event is enabled in current lobby
exports.clippy_fivem:openMenu()          -- open the /clippy UI from another menu
```

## License

Part of [Clippy](https://github.com/Gravxd/clippy). Not affiliated with Cfx.re or Rockstar Games.
