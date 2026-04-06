[parallel]
examples: bandwidth broadcast heavy_broadcast multidc_pingpong partial_steps partial_subbudget ring timers

[private]
bandwidth:
    cargo run --release --bin bandwidth

[private]
broadcast:
    cargo run --release --bin broadcast

[private]
heavy_broadcast:
    cargo run --release --bin heavy_broadcast

[private]
multidc_pingpong:
    cargo run --release --bin multidc_pingpong

[private]
partial_steps:
    cargo run --release --bin partial_steps

[private]
partial_subbudget:
    cargo run --release --bin partial_subbudget

[private]
ring:
    cargo run --release --bin ring

[private]
timers:
    cargo run --release --bin timers
