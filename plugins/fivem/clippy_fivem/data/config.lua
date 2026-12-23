return {
    -- Server-wide switch. When false, nothing is sent and /clippy says so.
    enabled = true,

    ---@type 'auto'|'qbx'|'qb'|'ox'|'esx'|'standalone'
    framework = 'auto',

    -- Server name shown in Clippy. Falls back to sv_projectName, then sv_hostname.
    ---@type string?
    serverName = nil,

    -- Opens the settings menu. Players can also bind it under FiveM's key bindings, where it is unbound by default.
    -- Set to false to remove the command and the binding.
    ---@type string|false
    command = 'clippy',

    -- Routing buckets that players can give their own settings in /clippy. Every event is on in every bucket, unless
    -- it is listed in `off`, which players can still turn back on. Other buckets use the player's general settings.
    ---@type table<number, { label: string, off?: string[] }>
    buckets = {
        -- [0] = { label = 'Roleplay' },
        -- [2] = { label = 'PVP', off = { 'death' } },
    },

    builtin = {
        kill = { enabled = true, playersOnly = true },
        death = { enabled = true },
        downed = { enabled = false },
        shootout = { enabled = false, minHits = 4, windowMs = 15000 },
        crash = { enabled = false, minSpeedDropKmh = 70 },
    },

    -- What can be attached to a clip. Players can only turn things further down in /clippy.
    -- 'on': attached unless the player turns it off
    -- 'off': not attached unless the player turns it on
    -- 'never': blocked for everyone
    ---@type table<ClippyPrivacyKey, 'on'|'off'|'never'>
    privacy = {
        weapon = 'on',
        location = 'on',
        vehicle = 'on',
        job = 'on',
        gang = 'off',
        players = 'on', -- server id of who killed you, or who you killed. Names are never sent
    },

    -- Your own events, ready to trigger from any resource. Same fields as registerEvent.
    ---@type table<string, ClippyEventDef>
    events = {
        -- ['heist:complete'] = { label = 'Heist Complete', description = 'You finish a heist', cooldownMs = 60000 },
    },
}
