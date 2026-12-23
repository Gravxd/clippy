---@alias ClippyEventKind 'highlight'|'kill'|'death'|'event'

---@class ClippyEventDef
---@field label string
---@field description? string shown in /clippy, up to 100 characters
---@field kind? ClippyEventKind defaults to 'event'
---@field cooldownMs? number per player, defaults to 5000, minimum 2000
---@field allowClient? boolean lets client scripts trigger a server event (default false)
---@field default? boolean false makes players opt in from /clippy (default true)

---@class ClippyEventData
---@field label? string overrides the definition label, e.g. 'Pacific Standard Heist'
---@field note? string free text, up to 120 characters
---@field tags? string[] up to 3, each up to 24 characters
---@field context? table<string, string|number|boolean> flat, up to 8 keys

---@class ClippyPayload
---@field v 1
---@field event string
---@field kind ClippyEventKind
---@field label string
---@field ago_ms number
---@field note string
---@field tags? string[]
---@field server { name: string, endpoint: string }
---@field context? table<string, string|number|boolean>

local payload = {}

local kinds = { highlight = true, kill = true, death = true, event = true }

-- Clippy drops repeats of one event inside 2 seconds, so a shorter cooldown would only be rejected.
local MIN_COOLDOWN_MS = 2000

---@param name unknown
---@return boolean
function payload.isValidName(name)
    return type(name) == 'string' and #name <= 48 and name:find('^[a-z0-9_.:%-]+$') ~= nil
end

---Strips colour codes and control characters, trims, and caps the length in characters.
---@param value unknown
---@param max number
---@return string?
function payload.cleanText(value, max)
    if type(value) ~= 'string' then return end

    local text = value:gsub('%^%d', ''):gsub('%c', ' '):gsub('%s+', ' '):match('^%s*(.-)%s*$')
    local length = utf8.len(text)

    if not length then
        text = text:gsub('[\128-\255]', '')
        length = #text
    end

    if length > max then
        text = text:sub(1, utf8.offset(text, max + 1) - 1)
    end

    return text ~= '' and text or nil
end

---@param def unknown
---@return ClippyEventDef?
function payload.sanitizeDef(def)
    if type(def) ~= 'table' then return end

    local label = payload.cleanText(def.label, 48)
    if not label then return end

    return {
        label = label,
        description = payload.cleanText(def.description, 100),
        kind = kinds[def.kind] and def.kind or 'event',
        cooldownMs = math.max(tonumber(def.cooldownMs) or 5000, MIN_COOLDOWN_MS),
        allowClient = def.allowClient == true,
        default = def.default ~= false,
    }
end

---@param data unknown
---@return ClippyEventData
function payload.sanitizeData(data)
    if type(data) ~= 'table' then return {} end

    local tags = {}

    if type(data.tags) == 'table' then
        for i = 1, math.min(#data.tags, 3) do
            tags[#tags + 1] = payload.cleanText(data.tags[i], 24)
        end
    end

    local context = {}

    if type(data.context) == 'table' then
        local count = 0

        for key, value in pairs(data.context) do
            if count >= 8 then break end

            if type(value) == 'string' then
                value = payload.cleanText(value, 48)
            elseif type(value) ~= 'number' and type(value) ~= 'boolean' then
                value = nil
            end

            if value ~= nil and type(key) == 'string' and #key <= 24 then
                context[key] = value
                count += 1
            end
        end
    end

    return {
        label = payload.cleanText(data.label, 48),
        note = payload.cleanText(data.note, 120),
        tags = tags,
        context = context,
    }
end

return payload
