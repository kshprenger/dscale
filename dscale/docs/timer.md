
Public timers are received as `ProcessEvent::Timer { id }` from
`ctx.next_event().await` in the single async process body. They do not interrupt
an ordinary sleep and are not consumed by `ctx.recv().await`. The free helper
requires the explicit process context as its first argument.

[`crate::Process::on_timer`]: crate::ProcessEvent::Timer
