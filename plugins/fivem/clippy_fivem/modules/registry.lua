local config = require 'data.config'
local payload = require 'modules.payload'

local registry = {}

local isServer = lib.context == 'server'
local reserved = lib.load('data.events') --[[@as table<string, ClippyEventDef>]]

---Built-in events and the ones listed in data/config.lua.
---@type table<string, ClippyEventDef>
local static = {}

---Events registered on this side through the export.
---@type table<string, ClippyEventDef>
local registered = {}

---@type table<string, string> event name -> registering resource
local owners = {}

---Server registrations, as seen by a client.
---@type table<string, ClippyEventDef>
local synced = not isServer and GlobalState.clippyEvents or {}

---@type fun()?
local onChange

for name, def in pairs(reserved) do
    if config.builtin[name]?.enabled then
        static[name] = payload.sanitizeDef(def)
    end
end

for name, def in pairs(config.events) do
    local clean = payload.isValidName(name) and not reserved[name] and payload.sanitizeDef(def)

    if clean then
        static[name] = clean
    else
        lib.print.warn(("ignored event '%s' in data/config.lua: bad name or missing label"):format(name))
    end
end

local syncQueued = false

---Resources tend to register several events in a row, so they are replicated together.
local function changed()
    if not isServer then
        return onChange and onChange()
    end

    if syncQueued then return end
    syncQueued = true

    SetTimeout(50, function()
        syncQueued = false
        GlobalState.clippyEvents = registered
    end)
end

---@param name string
---@param def ClippyEventDef
---@param owner string
---@return boolean
function registry.register(name, def, owner)
    local clean = payload.isValidName(name) and payload.sanitizeDef(def)

    if not clean then
        lib.print.warn(("%s registered event '%s' with a bad name or no label"):format(owner, name))
        return false
    end

    if reserved[name] or static[name] or synced[name] or (owners[name] and owners[name] ~= owner) then
        lib.print.warn(("%s tried to register event '%s', which already exists"):format(owner, name))
        return false
    end

    if not isServer then
        clean.allowClient = true
    end

    registered[name] = clean
    owners[name] = owner
    changed()

    return true
end

---@param name string
---@return ClippyEventDef?
function registry.get(name)
    return static[name] or synced[name] or registered[name]
end

---@param name string
---@return boolean
function registry.isBuiltin(name)
    return reserved[name] ~= nil
end

---Every known event, built-in ones first and then by label.
---@return { name: string, def: ClippyEventDef }[]
function registry.list()
    local list, seen = {}, {}

    for _, source in ipairs({ static, synced, registered }) do
        for name, def in pairs(source) do
            if not seen[name] then
                seen[name] = true
                list[#list + 1] = { name = name, def = def }
            end
        end
    end

    table.sort(list, function(a, b)
        local aBuiltin, bBuiltin = registry.isBuiltin(a.name), registry.isBuiltin(b.name)
        if aBuiltin ~= bBuiltin then return aBuiltin end
        if a.def.label ~= b.def.label then return a.def.label < b.def.label end

        return a.name < b.name
    end)

    return list
end

---@param cb fun()
function registry.onChange(cb)
    onChange = cb
end

---Drops the events of a resource that stopped.
---@param owner string
function registry.release(owner)
    local dropped = false

    for name, resource in pairs(owners) do
        if resource == owner then
            registered[name] = nil
            owners[name] = nil
            dropped = true
        end
    end

    if dropped then changed() end
end

if not isServer then
    AddStateBagChangeHandler('clippyEvents', 'global', function(_, _, value)
        synced = value or {}
        changed()
    end)
end

return registry
