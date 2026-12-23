---@class ClippyGroup
---@field name string
---@field label? string

---Every field is optional. Leave out what the framework doesn't have.
---@class ClippyBridge
---@field getJob? fun(): ClippyGroup?
---@field getGang? fun(): ClippyGroup?
---@field getPostal? fun(coords: vector3): string?
---@field getBucket? fun(): number? saves asking the server, for frameworks that replicate the routing bucket
---@field onDowned? fun(cb: fun()) calls back when the player enters last stand
---@field jobLabel? string what a job is called in /clippy
---@field reportsKills? boolean 'kill' and 'death' are triggered by the server instead of detected here

local config = require 'data.config'

---qbx_core also provides qb-core, so it has to be checked first.
local frameworks = {
    { name = 'qbx', resource = 'qbx_core' },
    { name = 'qb', resource = 'qb-core' },
    { name = 'ox', resource = 'ox_core' },
    { name = 'esx', resource = 'es_extended' },
}

local function detectFramework()
    for i = 1, #frameworks do
        if GetResourceState(frameworks[i].resource) == 'started' then
            return frameworks[i].name
        end
    end

    return 'standalone'
end

return require(('bridge.%s'):format(config.framework == 'auto' and detectFramework() or config.framework)) --[[@as ClippyBridge]]
