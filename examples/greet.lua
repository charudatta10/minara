-- Minara example: a simple greet contract demonstrating string handling.
-- Compile with: minara contract compile-lua examples/greet.lua
-- Deploy with:  minara contract deploy examples/greet.bin

function greet(name)
    return "Hello, " .. name .. "!"
end

function whoami()
    return "You are " .. chain.sender()
end
