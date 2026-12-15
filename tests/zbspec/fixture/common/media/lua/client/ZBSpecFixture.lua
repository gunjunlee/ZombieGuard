-- Offline subset of ZBSpec (MIT), see tests/zbspec/LICENSE-ZBSpec.txt.
-- Synchronous assertions and test execution only. No RPC, async jobs or server helpers.

ZBSpec = ZBSpec or {}

-- Internal state (module scope)
local tests = {}
local skipped = {}
local errors = {}
local currentDescribe = ""
local skipCurrentBlock = false
local skipReason = nil
local beforeEachStack = {}
local beforeAllStack = {}
local afterEachStack = {}
local afterAllStack = {}
local describePathStack = {}
local current_described_class = nil  -- set during _describe so it() can store it on test

-- Helpers (DRY)
local function flatten_scopes(stack)
    local out = {}
    for _, scope in ipairs(stack) do
        for _, hook in ipairs(scope) do table.insert(out, hook) end
    end
    return out
end
local function add_hook(stack, fn)
    if #stack > 0 then table.insert(stack[#stack], fn) end
end
local function with_runner(runner)
    return function(fn)
        if runner then return runner(fn) else fn(); return true end
    end
end

function ZBSpec.getContext()
    if isServer and isServer() then return "server"
    elseif isClient and isClient() then return "client"
    else return "sp" end
end


-- it (called from env inside describe)
function ZBSpec.it(name, fn)
    local fullName = currentDescribe ~= "" and (currentDescribe .. " " .. tostring(name)) or tostring(name)
    if skipCurrentBlock then
        table.insert(skipped, { name = fullName, reason = skipReason })
    else
        local beforeEachHooks = flatten_scopes(beforeEachStack)
        local beforeAllHooks = flatten_scopes(beforeAllStack)
        local afterEachHooks = flatten_scopes(afterEachStack)
        local afterAllByPath = {}
        for i, scope in ipairs(afterAllStack) do
            if #scope > 0 and describePathStack[i] then
                afterAllByPath[describePathStack[i]] = scope
            end
        end
        table.insert(tests, {
            name = fullName,
            fn = fn,
            before_each = beforeEachHooks,
            before_all = beforeAllHooks,
            after_each = afterEachHooks,
            after_all_by_path = afterAllByPath,
            describe = currentDescribe,
            described_class = current_described_class
        })
    end
end


-- Assertions
local function fail(msg) error(msg or "assertion failed", 2) end
local function assert_type(val, want)
    if type(val) ~= want then fail(string.format("expected %s, got %s", want, type(val))) end
end
ZBSpec.assert = {}
setmetatable(ZBSpec.assert, {
    __call = function(_, condition, message) if not condition then fail(message) end end
})
function ZBSpec.assert.eq(expected, actual)
    if expected ~= actual then fail(string.format("expected %s, got %s", tostring(expected), tostring(actual))) end
end

function ZBSpec.run_before_hooks(t, ranBeforeAll, runner)
    local run = with_runner(runner)
    if t.before_all and t.describe and not ranBeforeAll[t.describe] then
        ranBeforeAll[t.describe] = true
        for _, hook in ipairs(t.before_all) do
            local ok, err = run(hook); if not ok then return false, err end
        end
    end
    if t.before_each then
        for _, hook in ipairs(t.before_each) do
            local ok, err = run(hook); if not ok then return false, err end
        end
    end
    return true
end

function ZBSpec.run_after_each_hooks(t, runner)
    if not t.after_each or #t.after_each == 0 then return true end
    local run = with_runner(runner)
    for _, hook in ipairs(t.after_each) do
        local ok, err = run(hook)
        if not ok then return false, err end
    end
    return true
end

function ZBSpec.run_after_all_hooks(testList, runner)
    local run = with_runner(runner)
    local seen = {}
    local describes = {}
    for _, t in ipairs(testList) do
        if t.after_all_by_path then
            for path, _ in pairs(t.after_all_by_path) do
                if path and path ~= "" and not seen[path] then seen[path] = true; table.insert(describes, path) end
            end
        end
    end
    table.sort(describes, function(a, b) return #a > #b end)
    for _, path in ipairs(describes) do
        local hooks = nil
        for _, candidate in ipairs(testList) do
            if candidate.after_all_by_path and candidate.after_all_by_path[path] then
                hooks = candidate.after_all_by_path[path]
                break
            end
        end
        if hooks then
            for _, hook in ipairs(hooks) do
                local ok, err = run(hook); if not ok then return false, err end
            end
        end
    end
    return true
end

function ZBSpec.run()
    return ZBSpec.runDetailed()
end

function ZBSpec.runDetailed()
    errors = {}
    local passed, failed = 0, 0
    local ranBeforeAll = {}
    local testList = tests
    for _, t in ipairs(testList) do
        ZBSpec_currentTest = t.name
        -- local ok, err = pcall(function()
        local ok = true
        local err = nil
            ZBSpec.run_before_hooks(t, ranBeforeAll, nil)
            t.fn()
        -- end)
        local afterOk, afterErr = ZBSpec.run_after_each_hooks(t, nil)
        if not afterOk then ok, err = false, afterErr end
        if ok then passed = passed + 1
        else failed = failed + 1; table.insert(errors, { name = t.name, error = tostring(err) }) end
        ZBSpec_currentTest = nil
    end
    local afterOk, afterErr = ZBSpec.run_after_all_hooks(testList, nil)
    if not afterOk then
        failed = failed + 1
        table.insert(errors, { name = "after_all", error = tostring(afterErr or "unknown") })
    end
    local passed_tests = {}
    for _, t in ipairs(testList) do
        local ok = true
        for _, e in ipairs(errors) do
            if e.name == t.name then ok = false; break end
        end
        if ok then table.insert(passed_tests, t.name) end
    end
    local result = { passed = passed, failed = failed, skipped = #skipped, context = ZBSpec.getContext(), errors = errors, passed_tests = passed_tests, skipped_tests = skipped }
    tests = {}
    skipped = {}
    return result
end


ZBSpec.it("single-player Lua context", function()
    ZBSpec.assert.eq("sp", ZBSpec.getContext())
    ZBSpec.assert.eq(false, isServer())
    ZBSpec.assert.eq(false, isClient())
end)

ZBSpec.it("game API", function()
    ZBSpec.assert.eq(42, getCore():getGameVersion():getMajor())
    ZBSpec.assert.eq("table", type(Events))
end)

ZBSpec.it("fork exposes ZombieBuddy to Lua", function()
    ZBSpec.assert.eq("string", type(ZombieBuddy.getVersion()))
    ZBSpec.assert.eq(true, #ZombieBuddy.getVersion() > 0)
end)

local result = ZBSpec.run()
print("ZBSPEC_RESULT " .. tostring(result.passed) .. "/" .. tostring(result.failed)
    .. "/" .. tostring(result.skipped) .. "/" .. result.context)
