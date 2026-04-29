use crate::Threads;

#[derive(Default)]
pub(crate) enum SimulationFlavor {
    #[default]
    Seq,
    Parallel(Threads),
}
