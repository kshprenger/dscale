use crate::Pid;

#[derive(Clone, Copy)]
pub(crate) enum Destination {
    Pool(&'static str),
    Target(Pid),
}
