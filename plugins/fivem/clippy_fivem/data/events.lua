---@type table<string, ClippyEventDef>
return {
    kill = { label = 'Kill', description = 'You kill another player', kind = 'kill', cooldownMs = 2000 },
    death = { label = 'Killed', description = 'You die or are killed', kind = 'death', cooldownMs = 5000 },
    downed = { label = 'Downed', description = 'You are put in last stand', kind = 'death', cooldownMs = 10000 },
    shootout = { label = 'Shootout', description = 'You trade shots with other players', kind = 'highlight', cooldownMs = 120000 },
    crash = { label = 'Vehicle Crash', description = 'Your vehicle hits something at high speed', kind = 'highlight', cooldownMs = 60000 },
}
