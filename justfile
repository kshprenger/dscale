[parallel]
examples: bandwidth broadcast heavy_broadcast multidc_pingpong partial_steps partial_subbudget ring timers

release := "cargo run --release --bin"

bandwidth:
    {{ release }}  bandwidth

broadcast:
    {{ release }}  broadcast

heavy_broadcast:
    {{ release }} heavy_broadcast

multidc_pingpong:
    {{ release }} multidc_pingpong

partial_steps:
    {{ release }} partial_steps

partial_subbudget:
    {{ release }} partial_subbudget

ring:
    {{ release }} ring

timers:
    {{ release }} timers
