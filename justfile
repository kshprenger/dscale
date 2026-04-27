run := if env("RELEASE", "off") == "on" { "cargo run --release --bin" } else { "cargo run --bin" }

[parallel]
test: bandwidth broadcast multidc_pingpong partial_steps partial_subbudget steps_count timers fault_break_link fault_isolate

[parallel]
examples: bandwidth broadcast heavy_broadcast multidc_pingpong partial_steps partial_subbudget ring steps_count timers fault_break_link fault_isolate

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

steps_count:
    {{ run }} steps_count

timers:
    {{ run }} timers

fault_break_link:
    FAULT=on {{ run }} fault_break_link

fault_isolate:
    FAULT=on {{ run }} fault_isolate
