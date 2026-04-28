use crate::Threads;

#[derive(Default)]
pub(crate) enum SimulationFlavor {
    #[default]
    Simple,
    Parallel(Threads),
}
