---@type ClippyBridge
return {
    getJob = function()
        local name = exports.ox_core:CallPlayer('getGroupByType', 'job')?[1]
        return name and { name = name, label = GlobalState['group.' .. name]?.label }
    end,

    getGang = function()
        local name = exports.ox_core:CallPlayer('getGroupByType', 'gang')?[1]
        return name and { name = name, label = GlobalState['group.' .. name]?.label }
    end,
}
