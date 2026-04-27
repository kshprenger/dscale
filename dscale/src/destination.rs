use crate::Pid;

#[derive(Clone, Copy)]
pub(crate) enum Destination {
    BroadcastWithinPool(&'static str),
    Target(Pid),
}
