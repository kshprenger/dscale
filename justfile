[parallel]
examples: bandwidth broadcast heavy_broadcast multidc_pingpong partial_steps partial_subbudget ring timers

bandwidth:
    cargo run --release --bin bandwidth

broadcast:
    cargo run --release --bin broadcast

heavy_broadcast:
    cargo run --release --bin heavy_broadcast

multidc_pingpong:
    cargo run --release --bin multidc_pingpong

partial_steps:
    cargo run --release --bin partial_steps

partial_subbudget:
    cargo run --release --bin partial_subbudget

ring:
    cargo run --release --bin ring

timers:
    cargo run --release --bin timers
