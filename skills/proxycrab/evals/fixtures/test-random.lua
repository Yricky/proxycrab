-- Repeatable per-capture pseudorandom output, not suitable for security tokens.
math.randomseed(entry.id, 0)
return math.random(1, 1000)
