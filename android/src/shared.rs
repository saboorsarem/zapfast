//! Re-exports of ZapFast's platform-independent core modules (defined at crate
//! root so intra-crate paths like `crate::transport` resolve identically).

pub use crate::{geo, i18n, proxy, qr, safety, transport};
