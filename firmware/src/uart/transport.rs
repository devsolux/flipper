use super::framing::LineDecoder;
use anyhow::{Context, Result};
use esp_idf_svc::hal::{
    delay::TickType,
    gpio,
    peripheral::Peripheral,
    uart::{self, UartDriver},
    units::Hertz,
};
use std::time::{Duration, Instant};

pub struct UartTransport {
    driver: UartDriver<'static>,
    decoder: LineDecoder,
}
impl UartTransport {
    pub fn new(
        uart: impl Peripheral<P = impl uart::Uart> + 'static,
        tx: impl Peripheral<P = impl gpio::OutputPin> + 'static,
        rx: impl Peripheral<P = impl gpio::InputPin> + 'static,
        baud_rate: u32,
    ) -> Result<Self> {
        let config = uart::config::Config::default().baudrate(Hertz(baud_rate));
        let driver = UartDriver::new(
            uart,
            tx,
            rx,
            Option::<gpio::AnyIOPin>::None,
            Option::<gpio::AnyIOPin>::None,
            &config,
        )
        .context("UART initialization failed")?;
        Ok(Self {
            driver,
            decoder: LineDecoder::default(),
        })
    }
    pub fn write_raw(&self, mut data: &[u8]) -> Result<()> {
        while !data.is_empty() {
            let written = self.driver.write(data).context("UART write failed")?;
            anyhow::ensure!(written > 0, "UART write made no progress");
            data = &data[written..];
        }
        self.driver
            .wait_tx_done(TickType::new_millis(500).ticks())
            .context("UART TX timeout")?;
        Ok(())
    }
    /// Timeout applies to the entire call, not repeatedly to each byte.
    pub fn read_line(&mut self, timeout_ms: u32) -> Result<Option<String>> {
        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        let mut byte = [0u8; 1];
        while Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let ticks = TickType::new_millis(remaining.as_millis().max(1) as u64).ticks();
            match self.driver.read(&mut byte, ticks) {
                Ok(0) => return Ok(None),
                Ok(_) => {
                    if let Some(line) = self.decoder.push(byte[0]) {
                        return line.map(Some);
                    }
                }
                Err(error) if error.code() == esp_idf_svc::sys::ESP_ERR_TIMEOUT => return Ok(None),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(None)
    }
}
impl crate::marauder::LineIo for UartTransport {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.write_raw(bytes)
    }
    fn read_line(&mut self, timeout_ms: u32) -> Result<Option<String>> {
        UartTransport::read_line(self, timeout_ms)
    }
}
