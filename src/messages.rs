use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct Envelope<T> {
    /// Nanoseconds from the shared monotonic clock origin to SSE receipt.
    pub received_at_ns: u64,
    pub payload: T,
}
