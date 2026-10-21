pub mod framing;
pub mod protocol;
pub use protocol::FlipperProtocol;
#[cfg(target_os = "espidf")]
pub mod fap;
#[cfg(target_os = "espidf")]
pub mod transport;
#[cfg(target_os = "espidf")]
pub use fap::{FapMessage, FapProtocol};
#[cfg(target_os = "espidf")]
pub use transport::UartTransport;
