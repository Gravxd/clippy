local QBCore = exports['qb-core']:GetCoreObject()

---@type ClippyBridge
return {
    getJob = function()
        return QBCore.Functions.GetPlayerData().job
    end,

    getGang = function()
        return QBCore.Functions.GetPlayerData().gang
    end,

    -- qb-ambulancejob only syncs last stand through player metadata.
    onDowned = function(cb)
        local previous = QBCore.Functions.GetPlayerData()
        local citizenId = previous.citizenid
        local wasDowned = previous.metadata?.inlaststand == true

        RegisterNetEvent('QBCore:Player:SetPlayerData', function(data)
            local isDowned = data.metadata?.inlaststand == true

            -- A new citizenid means a character was loaded, possibly already downed.
            if isDowned and not wasDowned and data.citizenid == citizenId then
                cb()
            end

            citizenId = data.citizenid
            wasDowned = isDowned
        end)
    end,
}
