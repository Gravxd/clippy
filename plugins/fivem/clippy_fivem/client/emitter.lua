local config = require 'data.config'
local registry = require 'modules.registry'
local context = require 'client.context'
local settings = require 'client.settings'

local emitter = {}

local TEST_COOLDOWN_MS = 3000

---@type table<string, number>
local lastSent = {}

---@param name string
---@param cooldown number
---@return boolean
local function claimCooldown(name, cooldown)
    local now = GetGameTimer()
    if lastSent[name] and now - lastSent[name] < cooldown then return false end

    lastSent[name] = now
    return true
end

---Builds the payload and hands it to the NUI page, which forwards it to Clippy.
---@param name string
---@param def ClippyEventDef
---@param data ClippyEventData
---@param action ClippyAction
---@param startedAt number
---@param hit? ClippyHit
---@param isTest? boolean
local function send(name, def, data, action, startedAt, hit, isTest)
    local clipSecs = settings.clipSecs()
    local ctx, note = context.build(data, hit)

    ---@type ClippyPayload
    local event = {
        v = 1,
        event = name,
        kind = def.kind or 'event',
        label = data.label or def.label,
        ago_ms = GetGameTimer() - startedAt,
        note = note,
        action = action,
        clip_secs = action == 'clip' and clipSecs > 0 and clipSecs or nil,
        tags = data.tags and #data.tags > 0 and data.tags or nil,
        server = context.server(),
        context = next(ctx) and ctx or nil,
    }

    SendNUIMessage({
        action = 'event',
        payload = event,
        notify = settings.shouldNotify(),
        test = isTest,
    })
end

---@param name string
---@param data? ClippyEventData must already be sanitized
---@param hit? ClippyHit
---@return boolean sent
function emitter.emit(name, data, hit)
    local def = registry.get(name)
    if not def or not config.enabled or not settings.isEnabled() then return false end

    local startedAt = GetGameTimer()
    local action = settings.getAction(name, settings.currentBucket())
    if action == 'off' or not claimCooldown(name, def.cooldownMs) then return false end

    send(name, def, data or {}, action, startedAt, hit)

    return true
end

---Asks for a clip so players can check their whole setup, even while events are switched off.
---@return boolean sent
function emitter.test()
    if not config.enabled or not claimCooldown('clippy:test', TEST_COOLDOWN_MS) then return false end

    send('clippy:test', { label = 'Test Event' }, {}, 'clip', GetGameTimer(), nil, true)

    return true
end

return emitter
