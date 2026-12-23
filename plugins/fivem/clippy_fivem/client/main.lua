local config = require 'data.config'
local payload = require 'modules.payload'
local registry = require 'modules.registry'
local emitter = require 'client.emitter'
local menu = require 'client.menu'
local settings = require 'client.settings'

require 'client.detect'

RegisterNetEvent('clippy_fivem:event', function(name, data)
    if payload.isValidName(name) then
        emitter.emit(name, payload.sanitizeData(data))
    end
end)

---@param name string
---@param def ClippyEventDef
---@return boolean
exports('registerEvent', function(name, def)
    return registry.register(name, def, GetInvokingResource())
end)

---@param name string
---@param data? ClippyEventData
---@return boolean sent
exports('triggerEvent', function(name, data)
    local def = payload.isValidName(name) and registry.get(name)
    if not def or not def.allowClient then return false end

    return emitter.emit(name, payload.sanitizeData(data))
end)

---@param name? string also checks this event, in the bucket the player is in
---@return boolean
exports('isEnabled', function(name)
    return config.enabled and settings.isEnabled()
        and (not name or settings.getAction(name, settings.currentBucket()) ~= 'off')
end)

exports('openMenu', menu.open)

AddEventHandler('onResourceStop', function(resource)
    if resource == cache.resource then
        menu.close()
    else
        registry.release(resource)
    end
end)

TriggerEvent('clippy_fivem:ready')
