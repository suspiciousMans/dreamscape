#[cfg(target_os = "android")]
pub mod android;
mod window;

pub use window::Platform;
