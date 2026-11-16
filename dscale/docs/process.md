## Async process body

The event descriptions above are handled inside one consuming async body;
there are no separate startup, message, or timer callbacks. The runtime enters
`run(self, ctx)` in the process's first poll, then resumes the same future when
its supported waits become ready. Use `ctx.recv().await` for
messages and `ctx.next_event().await` for messages and public timer events.
Effects flush after every poll, including the final poll returning `()`.

The process type is `Send + 'static`; its future need not be `Send`. Construction,
polling, and destruction take place on the owning execution thread. All process
constructors complete before any startup poll. Local variables and process state
survive awaits. Returning from the body terminates the process permanently.

Global interaction helpers require an explicit `&ProcessContext`; context
methods are the usual interface. Ambient PID/time access remains scoped to
construction, polling, and destruction for logging and constructor helpers.

See the crate's async runtime guide for cancellation, partial execution,
activation counts, and cooperative-execution limits.
