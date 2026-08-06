-- Minara example: a minimal token contract with balances keyed by address.
-- Compile with: minara contract compile-lua examples/token.lua
-- Deploy with:  minara contract deploy examples/token.bin

function mint(to, amount)
    local amt = tonumber(amount)
    if amt < 0 then
        error("cannot mint negative")
    end
    local bal = tonumber(storage.get(to))
    storage.set(to, bal + amt)
    emit("mint", to, amount)
end

function transfer(to, amount)
    local from = chain.sender()
    local amt = tonumber(amount)
    local from_bal = tonumber(storage.get(from))
    if from_bal < amt then
        error("insufficient balance")
    end
    storage.set(from, from_bal - amt)
    local to_bal = tonumber(storage.get(to))
    storage.set(to, to_bal + amt)
    emit("transfer", from, to, amount)
end

function balanceOf(addr)
    return tonumber(storage.get(addr))
end
