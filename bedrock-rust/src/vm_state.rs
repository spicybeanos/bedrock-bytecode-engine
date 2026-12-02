use crate::error::RuntimeError;

pub enum VMState
{
    Running,
    Halted,
    Panicked(u64,String),
    Faulted(RuntimeError),
}