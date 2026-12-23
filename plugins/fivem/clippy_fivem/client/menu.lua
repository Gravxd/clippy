local config = require 'data.config'
local bridge = require 'modules.bridge'
local payload = require 'modules.payload'
local registry = require 'modules.registry'
local emitter = require 'client.emitter'
local settings = require 'client.settings'

local menu = {}

local isReady = false
local isOpen = false

---Looked up when the menu opens.
---@type number?
local currentBucket

local jobLabel = bridge.jobLabel or 'Job'

---@type { key: ClippyPrivacyKey, label: string, description: string }[]
local privacyOptions = {
    { key = 'weapon', label = 'Weapon', description = 'The weapon used in a kill or death' },
    { key = 'location', label = 'Location', description = bridge.getPostal and 'Postal and street' or 'Street and area' },
    { key = 'vehicle', label = 'Vehicle', description = 'The vehicle you are in' },
    { key = 'job', label = jobLabel, description = ('Your current %s'):format(jobLabel:lower()) },
    { key = 'gang', label = 'Gang', description = 'Your current gang' },
    { key = 'players', label = 'Other player\'s ID', description = 'Server ID of who killed you, or who you killed' },
}

---@type { id: number, label: string }[]
local buckets = {}

for id, options in pairs(config.buckets) do
    buckets[#buckets + 1] = { id = id, label = options.label }
end

table.sort(buckets, function(a, b) return a.id < b.id end)

---What each listed bucket does with an event, and whether the player chose that for the bucket itself.
---@param name string
---@return table<string, { action: ClippyAction, own: boolean }>
local function bucketActions(name)
    local list = {}

    for _, bucket in ipairs(buckets) do
        list[tostring(bucket.id)] = {
            action = settings.getAction(name, bucket.id),
            own = settings.hasOwnAction(name, bucket.id),
        }
    end

    return list
end

---@param key ClippyPrivacyKey
---@return boolean
local function isSupported(key)
    return (key ~= 'job' or bridge.getJob ~= nil) and (key ~= 'gang' or bridge.getGang ~= nil)
end

local function buildState()
    local events, privacy = {}, {}

    for _, event in ipairs(registry.list()) do
        if event.name ~= 'downed' or bridge.onDowned then
            events[#events + 1] = {
                name = event.name,
                label = event.def.label,
                description = event.def.description,
                builtin = registry.isBuiltin(event.name),
                action = settings.getAction(event.name),
                buckets = bucketActions(event.name),
            }
        end
    end

    for _, option in ipairs(privacyOptions) do
        if isSupported(option.key) then
            privacy[#privacy + 1] = {
                key = option.key,
                label = option.label,
                description = option.description,
                allowed = config.privacy[option.key] ~= 'never',
                enabled = settings.canShare(option.key),
            }
        end
    end

    return {
        server = GlobalState.clippyServer?.name or '',
        serverEnabled = config.enabled,
        enabled = settings.isEnabled(),
        notify = settings.shouldNotify(),
        clipSecs = settings.clipSecs(),
        buckets = buckets,
        currentBucket = currentBucket,
        events = events,
        privacy = privacy,
    }
end

function menu.open()
    -- Taking focus before the page has loaded would leave the player stuck.
    if isOpen or not isReady then return end

    isOpen = true
    currentBucket = settings.currentBucket()

    -- That can wait for the server, so the menu may have been closed again.
    if not isOpen then return end

    SendNUIMessage({ action = 'open', state = buildState() })
    SetNuiFocus(true, true)
end

function menu.close()
    if not isOpen then return end

    isOpen = false
    SetNuiFocus(false, false)
    SendNUIMessage({ action = 'close' })
end

registry.onChange(function()
    if isOpen then
        SendNUIMessage({ action = 'state', state = buildState() })
    end
end)

RegisterNUICallback('ready', function(_, cb)
    isReady = true
    cb(true)
end)

RegisterNUICallback('close', function(_, cb)
    menu.close()
    cb(true)
end)

RegisterNUICallback('update', function(data, cb)
    local saved = settings.update(data)
    cb(saved and buildState())
end)

RegisterNUICallback('test', function(_, cb)
    cb(emitter.test())
end)

RegisterNUICallback('notify', function(data, cb)
    if type(data) == 'table' then
        local outcome = payload.cleanText(data.outcome, 24) or 'Saved'
        local label = payload.cleanText(data.label, 48) or 'Event'
        lib.notify({
            id = 'clippy_fivem',
            title = 'Clippy',
            description = ('%s: %s'):format(outcome, label),
            type = 'inform',
        })
    end

    cb(true)
end)

if config.command then
    RegisterCommand(config.command, function()
        if isOpen then
            menu.close()
        else
            menu.open()
        end
    end, false)

    RegisterKeyMapping(config.command, 'Open Clippy settings', 'keyboard', '')
    TriggerEvent('chat:addSuggestion', '/' .. config.command, 'Choose what this server sends to Clippy')
end

return menu
