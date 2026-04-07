[parallel]
examples: bandwidth broadcast heavy_broadcast multidc_pingpong partial_steps partial_subbudget ring timers

run := if env("DEBUG", "off") == "on" { "cargo run --bin" } else { "cargo run --release --bin" }

bandwidth:
    {{ run }}  bandwidth

broadcast:
    {{ run }}  broadcast

heavy_broadcast:
    {{ run }} heavy_broadcast

multidc_pingpong:
    {{ run }} multidc_pingpong

partial_steps:
    {{ run }} partial_steps

partial_subbudget:
    {{ run }} partial_subbudget

ring:
    {{ run }} ring

timers:
    {{ run }} timers
