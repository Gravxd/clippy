local config = require 'data.config'
local bridge = require 'modules.bridge'
local registry = require 'modules.registry'
local emitter = require 'client.emitter'

local builtin = config.builtin

local BULLET_DAMAGE = 3

-- One fatal hit raises several damage events, so each victim is only counted once per window.
local DEDUP_MS = 3000

---@type table<number, number>
local recentVictims = {}

---@param victim number
---@return boolean
local function isFirstFatalHit(victim)
    local now = GetGameTimer()

    for ped, at in pairs(recentVictims) do
        if now - at >= DEDUP_MS then
            recentVictims[ped] = nil
        end
    end

    if recentVictims[victim] then return false end

    recentVictims[victim] = now
    return true
end

---Server id of the player behind a ped, or driving a vehicle.
---@param entity number
---@return number?
local function getOtherPlayer(entity)
    if not DoesEntityExist(entity) then return end

    local ped = IsEntityAVehicle(entity) and GetPedInVehicleSeat(entity, -1) or entity
    if ped == cache.ped or not IsPedAPlayer(ped) then return end

    return GetPlayerServerId(NetworkGetPlayerIndexFromPed(ped))
end

local fight = { dealt = 0, taken = 0, lastHitAt = 0 }

---A shootout needs shots landing in both directions, so an ambush or a stray hit doesn't count.
---@param side 'dealt'|'taken'
---@param hit ClippyHit
local function trackShootout(side, hit)
    local now = GetGameTimer()

    if now - fight.lastHitAt > builtin.shootout.windowMs then
        fight.dealt, fight.taken = 0, 0
    end

    fight[side] += 1
    fight.lastHitAt = now

    if fight.dealt == 0 or fight.taken == 0 or fight.dealt + fight.taken < builtin.shootout.minHits then return end

    fight.dealt, fight.taken = 0, 0
    emitter.emit('shootout', nil, hit)
end

if not bridge.reportsKills or registry.get('shootout') then
    AddEventHandler('gameEventTriggered', function(name, args)
        if name ~= 'CEventNetworkEntityDamage' then return end

        local victim, attacker, isFatal, weapon = args[1], args[2], args[6] == 1, args[7]
        local isVictim = victim == cache.ped
        local isAttacker = attacker == cache.ped or (cache.seat == -1 and attacker == cache.vehicle)

        if isVictim == isAttacker and not (isVictim and isFatal) then return end
        if not DoesEntityExist(victim) or not IsEntityAPed(victim) then return end

        ---@type ClippyHit
        local hit = { weapon = weapon, other = getOtherPlayer(isVictim and attacker or victim) }

        if hit.other and registry.get('shootout') and GetWeaponDamageType(weapon) == BULLET_DAMAGE then
            trackShootout(isVictim and 'taken' or 'dealt', hit)
        end

        if bridge.reportsKills or not isFatal or not isFirstFatalHit(victim) then return end

        if isVictim then
            emitter.emit('death', { label = not hit.other and 'Died' or nil }, hit)
            return
        end

        if hit.other or not builtin.kill.playersOnly then
            emitter.emit('kill', nil, hit)
        end
    end)
end

if bridge.onDowned then
    bridge.onDowned(function()
        emitter.emit('downed')
    end)
end

if registry.get('crash') then
    local SAMPLE_MS = 100
    local minSpeedDrop = builtin.crash.minSpeedDropKmh / 3.6

    -- Bicycles, boats, helicopters, planes and trains.
    local ignoredClasses = { [13] = true, [14] = true, [15] = true, [16] = true, [21] = true }

    ---@type number?
    local sampler

    ---Samples speed only while the player is in a vehicle. Losing this much speed and body health between two
    ---samples can't be braking.
    ---@param vehicle number|false
    local function watchVehicle(vehicle)
        if sampler then
            ClearInterval(sampler)
            sampler = nil
        end

        if not vehicle or ignoredClasses[GetVehicleClass(vehicle)] then return end

        local speed, health = GetEntitySpeed(vehicle), GetVehicleBodyHealth(vehicle)

        sampler = SetInterval(function()
            local newSpeed, newHealth = GetEntitySpeed(vehicle), GetVehicleBodyHealth(vehicle)

            if speed - newSpeed >= minSpeedDrop and newHealth < health and DoesEntityExist(vehicle) then
                emitter.emit('crash')
            end

            speed, health = newSpeed, newHealth
        end, SAMPLE_MS)
    end

    lib.onCache('vehicle', watchVehicle)
    watchVehicle(cache.vehicle)
end
