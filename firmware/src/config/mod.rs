pub mod settings;
pub use settings::Settings;
#[cfg(target_os = "espidf")]
pub mod nvs;
#[cfg(target_os = "espidf")]
pub use nvs::NvsConfig;
