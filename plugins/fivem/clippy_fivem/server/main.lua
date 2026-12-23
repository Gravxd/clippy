local config = require 'data.config'
local payload = require 'modules.payload'
local registry = require 'modules.registry'

local function getServerName()
    local name = config.serverName or GetConvar('sv_projectName', '')

    if name == '' then
        name = GetConvar('sv_hostname', '')
    end

    return payload.cleanText(name, 64) or ''
end

---Identifies this server in each player's saved settings, so it has to survive restarts and address changes.
local function getServerId()
    local id = GetResourceKvpString('serverId')

    if not id then
        id = ('%08x%08x'):format(math.random(0, 0xFFFFFFFF), os.time())
        SetResourceKvp('serverId', id)
    end

    return id
end

GlobalState.clippyServer = { id = getServerId(), name = getServerName() }
GlobalState.clippyEvents = {}

---@type table<number, table<string, number>>
local cooldowns = {}

---@param target unknown
---@param name string
---@param def ClippyEventDef
---@param data ClippyEventData
---@return boolean
local function sendTo(target, name, def, data)
    local src = math.tointeger(target)
    if not src or src <= 0 or not DoesPlayerExist(src) then return false end

    local now = GetGameTimer()
    local sent = cooldowns[src] or {}
    cooldowns[src] = sent

    if sent[name] and now - sent[name] < def.cooldownMs then return false end

    sent[name] = now
    TriggerClientEvent('clippy_fivem:event', src, name, data)

    return true
end

---@param name string
---@param def ClippyEventDef
---@return boolean
exports('registerEvent', function(name, def)
    return registry.register(name, def, GetInvokingResource())
end)

---Sends an event to specific players. -1 is rejected so one call can't clip every player at once.
---@param target number|number[]
---@param name string
---@param data? ClippyEventData
---@return boolean sent true when at least one player was sent the event
exports('triggerEvent', function(target, name, data)
    if not config.enabled then return false end

    local def = payload.isValidName(name) and registry.get(name)

    if not def then
        lib.print.warn(("%s triggered unknown event '%s'"):format(GetInvokingResource(), name))
        return false
    end

    local clean = payload.sanitizeData(data)

    if type(target) ~= 'table' then
        return sendTo(target, name, def, clean)
    end

    local sent = false

    for i = 1, #target do
        sent = sendTo(target[i], name, def, clean) or sent
    end

    return sent
end)

lib.callback.register('clippy_fivem:getBucket', function(source)
    return GetPlayerRoutingBucket(source)
end)

AddEventHandler('playerDropped', function()
    cooldowns[source] = nil
end)

AddEventHandler('onResourceStop', function(resource)
    if resource ~= cache.resource then
        registry.release(resource)
    end
end)

TriggerEvent('clippy_fivem:ready')
