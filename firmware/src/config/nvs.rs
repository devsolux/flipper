use super::Settings;
use anyhow::{Context, Result};
use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};

pub struct NvsConfig {
    nvs: EspNvs<NvsDefault>,
}
impl NvsConfig {
    pub fn new(partition: EspDefaultNvsPartition) -> Result<Self> {
        Ok(Self {
            nvs: EspNvs::new(partition, "fmcp_v1", true)?,
        })
    }
    pub fn load_settings(&self, settings: &mut Settings) -> Result<()> {
        let mut buffer = [0u8; 4096];
        if let Some(value) = self.nvs.get_str("settings", &mut buffer)? {
            let candidate: Settings =
                serde_json::from_str(value).context("Invalid saved configuration")?;
            candidate.validate()?;
            *settings = candidate;
        }
        Ok(())
    }
    pub fn save_settings(&mut self, settings: &Settings) -> Result<()> {
        settings.validate()?;
        let value = serde_json::to_string(settings)?;
        anyhow::ensure!(value.len() < 4096, "configuration exceeds NVS record bound");
        self.nvs
            .set_str("settings", &value)
            .context("NVS save failed")?;
        Ok(())
    }
}
