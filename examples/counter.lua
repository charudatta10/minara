-- Minara example: a simple counter contract.
-- Compile with: minara contract compile-lua examples/counter.lua
-- Deploy with:  minara contract deploy examples/counter.bin

function increment()
    local c = tonumber(storage.get("count"))
    c = c + 1
    storage.set("count", c)
    emit("incremented", c)
end

function get()
    return tonumber(storage.get("count"))
end

function reset()
    storage.set("count", 0)
end
