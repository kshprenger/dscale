use crate::Pid;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Destination {
    Pool(&'static str),
    Target(Pid),
}
