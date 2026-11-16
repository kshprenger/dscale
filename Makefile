ifeq ($(RELEASE),on)
run := cargo run --release --bin
else
run := cargo run --bin
endif

TEST_TARGETS := bandwidth broadcast multidc_pingpong partial_steps partial_subbudget steps_count timers fault_break_link fault_isolate cargo_test send_other

.PHONY: test check cargo_test bandwidth broadcast heavy_broadcast multidc_pingpong partial_steps partial_subbudget ring steps_count timers fault_break_link fault_isolate send_other

test:
	$(MAKE) -j$(words $(TEST_TARGETS)) $(TEST_TARGETS)

check:
	cargo check --workspace --all-targets --all-features

cargo_test:
	cargo test --workspace --all-features

bandwidth:
	$(run) bandwidth

broadcast:
	$(run) broadcast

heavy_broadcast:
	$(run) heavy_broadcast

multidc_pingpong:
	$(run) multidc_pingpong

partial_steps:
	$(run) partial_steps

partial_subbudget:
	$(run) partial_subbudget

ring:
	$(run) ring

steps_count:
	$(run) steps_count

timers:
	$(run) timers

fault_break_link:
	$(run) fault_break_link

fault_isolate:
	$(run) fault_isolate

send_other:
	$(run) send_other
