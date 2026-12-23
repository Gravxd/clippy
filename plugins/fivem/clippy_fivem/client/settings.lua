---@alias ClippyPrivacyKey 'weapon'|'location'|'vehicle'|'job'|'gang'|'players'
---@alias ClippyAction 'off'|'clip'|'bookmark'

---Only what the player changed is stored, so new server defaults still reach everyone else.
---@class ClippySettings
---@field enabled boolean
---@field notify boolean
---@field clipSecs number 0 uses the replay length set in Clippy
---@field actions table<string, ClippyAction> by event name
---@field buckets table<string, table<string, ClippyAction>> by bucket, then event name
---@field privacy table<ClippyPrivacyKey, boolean>

local config = require 'data.config'
local bridge = require 'modules.bridge'
local registry = require 'modules.registry'

local settings = {}

local DEFAULT_CLIP_SECS = 15

local actions = { off = true, clip = true, bookmark = true }
local clipLengths = { [0] = true, [15] = true, [30] = true, [60] = true }

---@type table<number, table<string, boolean>>
local offByDefault = {}

for bucket, options in pairs(config.buckets) do
    offByDefault[bucket] = {}

    for _, name in ipairs(options.off or {}) do
        offByDefault[bucket][name] = true
    end
end

---@type ClippySettings?
local current

---@type string
local kvpKey

---@param value unknown
---@param isValid fun(value: unknown): boolean
---@return table<string, any>
local function filter(value, isValid)
    local clean = {}

    if type(value) == 'table' then
        for key, entry in pairs(value) do
            if type(key) == 'string' and isValid(entry) then
                clean[key] = entry
            end
        end
    end

    return clean
end

---@param value unknown
---@return boolean
local function isBoolean(value)
    return type(value) == 'boolean'
end

---@param value unknown
---@return boolean
local function isAction(value)
    return actions[value] == true
end

---Loads on first use. Client KVPs are shared by every server that runs a resource with this name, so the key
---includes the server's own id.
---@return ClippySettings?
local function get()
    if current then return current end

    local serverId = GlobalState.clippyServer?.id
    if not serverId then return end

    kvpKey = ('settings:%s'):format(serverId)

    local ok, saved = pcall(json.decode, GetResourceKvpString(kvpKey) or '{}')
    saved = ok and type(saved) == 'table' and saved or {}

    current = {
        enabled = saved.enabled ~= false,
        notify = saved.notify == true,
        clipSecs = clipLengths[saved.clipSecs] and saved.clipSecs or DEFAULT_CLIP_SECS,
        actions = filter(saved.actions, isAction),
        buckets = {},
        privacy = filter(saved.privacy, isBoolean),
    }

    -- Keys are text because JSON turns a table with number keys into a list.
    for bucket in pairs(config.buckets) do
        local key = tostring(bucket)
        current.buckets[key] = filter(type(saved.buckets) == 'table' and saved.buckets[key], isAction)
    end

    return current
end

---@return boolean
function settings.isEnabled()
    return get()?.enabled == true
end

---@return boolean
function settings.shouldNotify()
    return get()?.notify == true
end

---@return number
function settings.clipSecs()
    return get()?.clipSecs or DEFAULT_CLIP_SECS
end

---The listed bucket the player is in. Waits for the server unless the bridge knows it.
---@return number?
function settings.currentBucket()
    if not next(config.buckets) then return end

    local bucket = bridge.getBucket and bridge.getBucket() or lib.callback.await('clippy_fivem:getBucket', false)

    return config.buckets[bucket] and bucket or nil
end

---@param name string
---@param bucket? number general settings when omitted
---@return ClippyAction
function settings.getAction(name, bucket)
    local def = registry.get(name)
    local saved = get()

    if not def or not saved then return 'off' end

    if bucket then
        local own = saved.buckets[tostring(bucket)][name]
        if own then return own end
        if offByDefault[bucket][name] then return 'off' end
    end

    return saved.actions[name] or (def.default == false and 'off' or 'clip')
end

---@param name string
---@param bucket number
---@return boolean
function settings.hasOwnAction(name, bucket)
    return get()?.buckets[tostring(bucket)][name] ~= nil
end

---@param key ClippyPrivacyKey
---@return boolean
function settings.canShare(key)
    local rule = config.privacy[key]
    local saved = get()

    if not saved or (rule ~= 'on' and rule ~= 'off') then return false end
    if saved.privacy[key] ~= nil then return saved.privacy[key] end

    return rule == 'on'
end

---Applies one change from the menu.
---@param change { section?: string, key?: string, bucket?: number, value?: any }
---@return boolean
function settings.update(change)
    local saved = get()
    if not saved then return false end

    local section, key, value = change.section, change.key, change.value

    if (section == 'enabled' or section == 'notify') and isBoolean(value) then
        saved[section] = value
    elseif section == 'clipSecs' and clipLengths[value] then
        saved.clipSecs = value
    elseif section == 'actions' and registry.get(key) and change.bucket then
        local bucket = saved.buckets[tostring(change.bucket)]

        -- No value goes back to the general setting.
        if not bucket or (value ~= nil and not isAction(value)) then return false end

        bucket[key] = value
    elseif section == 'actions' and registry.get(key) and isAction(value) then
        saved.actions[key] = value
    elseif section == 'privacy' and config.privacy[key] and config.privacy[key] ~= 'never' and isBoolean(value) then
        saved.privacy[key] = value
    else
        return false
    end

    SetResourceKvp(kvpKey, json.encode(saved))

    return true
end

return settings
