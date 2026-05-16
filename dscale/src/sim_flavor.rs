use crate::ThreadNumber;

#[derive(Default)]
pub(crate) enum SimulationFlavor {
    #[default]
    Seq,
    Par(ThreadNumber),
}
