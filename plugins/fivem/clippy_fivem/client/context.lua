local bridge = require 'modules.bridge'
local payload = require 'modules.payload'
local settings = require 'client.settings'

---@class ClippyHit
---@field weapon? number weapon hash
---@field other? number server id of the killer or victim

local context = {}

---Weapon hashes arrive signed or unsigned depending on where they come from.
---@param hash number
---@return number
local function unsigned(hash)
    return hash & 0xFFFFFFFF
end

---@type table<number, string>
local weaponLabels = {}

for hash, label in pairs(lib.load('data.weapons')) do
    weaponLabels[unsigned(hash)] = label
end

-- Read once at startup, as copying the whole item list during a fight could cause a hitch.
if GetResourceState('ox_inventory') == 'started' then
    for name, item in pairs(exports.ox_inventory:Items()) do
        if item.weapon then
            weaponLabels[unsigned(joaat(name))] = item.label
        end
    end
end

---@param hash number
---@return string?
local function weaponLabel(hash)
    return payload.cleanText(weaponLabels[unsigned(hash)], 32)
end

---@return string?
local function locationLabel()
    local coords = GetEntityCoords(cache.ped)
    local street = GetStreetNameFromHashKey((GetStreetNameAtCoord(coords.x, coords.y, coords.z)))
    local postal = bridge.getPostal and bridge.getPostal(coords)

    if postal and postal ~= '' then
        if street ~= '' then
            return payload.cleanText(('[%s] %s'):format(postal, street), 48)
        end
        return payload.cleanText(('[%s]'):format(postal), 48)
    end

    local zone = GetLabelText(GetNameOfZone(coords.x, coords.y, coords.z))

    if zone == 'NULL' then zone = '' end

    if street ~= '' and zone ~= '' then
        zone = ('%s, %s'):format(street, zone)
    elseif zone == '' then
        zone = street
    end

    return payload.cleanText(zone, 48)
end

---@return string?
local function vehicleLabel()
    if not cache.vehicle then return end

    local name = GetDisplayNameFromVehicleModel(GetEntityModel(cache.vehicle))
    if name == 'CARNOTFOUND' then return end

    local label = GetLabelText(name)

    return payload.cleanText(label ~= 'NULL' and label or name, 32)
end

---@param group ClippyGroup?
---@return string?
local function groupLabel(group)
    return group and payload.cleanText(group.label or group.name, 32)
end

---@return { name: string, endpoint: string }
function context.server()
    return {
        name = GlobalState.clippyServer?.name or '',
        endpoint = GetCurrentServerEndpoint() or '',
    }
end

---Clippy only shows `weapon`, `zone` and `other_id` from the context, so vehicle, job and gang go into the note.
---@param data ClippyEventData
---@param hit? ClippyHit
---@return table<string, string|number|boolean> context
---@return string note
function context.build(data, hit)
    local ctx = data.context or {}
    local details = {}

    if type(data.note) == 'string' and data.note ~= '' then
        details[#details + 1] = data.note
    end

    if settings.canShare('vehicle') then
        details[#details + 1] = vehicleLabel()
    end

    if bridge.getJob and settings.canShare('job') then
        details[#details + 1] = groupLabel(bridge.getJob())
    end

    if bridge.getGang and settings.canShare('gang') then
        details[#details + 1] = groupLabel(bridge.getGang())
    end

    if settings.canShare('location') then
        ctx.zone = ctx.zone or locationLabel()
    else
        ctx.zone = nil
    end

    if settings.canShare('weapon') then
        ctx.weapon = ctx.weapon or hit?.weapon and weaponLabel(hit.weapon)
    else
        ctx.weapon = nil
    end

    if settings.canShare('players') then
        ctx.other_id = ctx.other_id or hit?.other
    else
        ctx.other_id = nil
    end

    -- Other players are only ever identified by server id.
    ctx.other_name = nil

    return ctx, payload.cleanText(table.concat(details, ' · '), 120) or ''
end

return context
