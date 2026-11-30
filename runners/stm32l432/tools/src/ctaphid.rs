//! Minimal CTAPHID transport for the STM32L432 bootloader.

use std::time::{Duration, Instant};

const PACKET_SIZE: usize = 64;
const INIT_DATA_SIZE: usize = PACKET_SIZE - 7;
const CONT_DATA_SIZE: usize = PACKET_SIZE - 5;
const BROADCAST_CID: [u8; 4] = [0xff; 4];

const CMD_INIT: u8 = 0x06 | 0x80;
const CMD_VENDOR: u8 = 0x40 | 0x80;
const CMD_KEEPALIVE: u8 = 0x3b | 0x80;
const CMD_ERROR: u8 = 0x3f | 0x80;

pub struct Client {
    device: hidapi::HidDevice,
    cid: [u8; 4],
}

impl Client {
    pub fn open(vid: u16, pid: u16) -> Result<Self, String> {
        let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
        let info = api
            .device_list()
            .find(|d| d.vendor_id() == vid && d.product_id() == pid)
            .ok_or_else(|| format!("no HID device {vid:04x}:{pid:04x}"))?;
        let device = info.open_device(&api).map_err(|e| e.to_string())?;
        device.set_blocking_mode(true).map_err(|e| e.to_string())?;
        let mut client = Self {
            device,
            cid: BROADCAST_CID,
        };
        client.init()?;
        Ok(client)
    }

    fn init(&mut self) -> Result<(), String> {
        let nonce = [1u8, 2, 3, 4, 5, 6, 7, 8];
        let response = self.transact(CMD_INIT, &nonce, Duration::from_secs(5))?;
        if response.len() < 12 {
            return Err("short CTAPHID_INIT response".into());
        }
        self.cid.copy_from_slice(&response[8..12]);
        Ok(())
    }

    pub fn vendor(&mut self, payload: &[u8]) -> Result<Vec<u8>, String> {
        self.transact(CMD_VENDOR, payload, Duration::from_secs(30))
    }

    /// Send a vendor request without waiting for a response. Used when the
    /// command intentionally reboots the device.
    pub fn send_vendor(&mut self, payload: &[u8]) -> Result<(), String> {
        self.send(CMD_VENDOR, payload)
    }

    fn transact(&mut self, cmd: u8, data: &[u8], timeout: Duration) -> Result<Vec<u8>, String> {
        self.send(cmd, data)?;
        self.recv(timeout)
    }

    fn send(&mut self, cmd: u8, data: &[u8]) -> Result<(), String> {
        let mut packet = [0u8; PACKET_SIZE];
        packet[0..4].copy_from_slice(&self.cid);
        packet[4] = cmd;
        packet[5] = (data.len() >> 8) as u8;
        packet[6] = data.len() as u8;
        let first = data.len().min(INIT_DATA_SIZE);
        packet[7..7 + first].copy_from_slice(&data[..first]);
        self.write(&packet)?;

        let mut offset = first;
        let mut seq = 0u8;
        while offset < data.len() {
            let mut packet = [0u8; PACKET_SIZE];
            packet[0..4].copy_from_slice(&self.cid);
            packet[4] = seq;
            let chunk = (data.len() - offset).min(CONT_DATA_SIZE);
            packet[5..5 + chunk].copy_from_slice(&data[offset..offset + chunk]);
            self.write(&packet)?;
            offset += chunk;
            seq += 1;
        }
        Ok(())
    }

    fn recv(&mut self, timeout: Duration) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("timeout waiting for CTAPHID response".into());
            }
            let mut packet = [0u8; PACKET_SIZE];
            let len = self.read(&mut packet, remaining)?;
            if len == 0 || packet[0..4] != self.cid {
                continue;
            }
            if packet[4] == CMD_KEEPALIVE {
                continue;
            }
            if packet[4] == CMD_ERROR {
                let code = if len > 7 { packet[7] } else { 0xff };
                return Err(format!("CTAPHID error 0x{code:02x}"));
            }

            let total = ((packet[5] as usize) << 8) | packet[6] as usize;
            let mut data = Vec::with_capacity(total);
            let first = total.min(INIT_DATA_SIZE);
            data.extend_from_slice(&packet[7..7 + first]);

            let mut seq = 0u8;
            while data.len() < total {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err("timeout during continuation".into());
                }
                let mut packet = [0u8; PACKET_SIZE];
                let len = self.read(&mut packet, remaining)?;
                if len == 0 || packet[0..4] != self.cid {
                    continue;
                }
                if packet[4] != seq {
                    return Err("unexpected CTAPHID sequence".into());
                }
                let chunk = (total - data.len()).min(CONT_DATA_SIZE);
                data.extend_from_slice(&packet[5..5 + chunk]);
                seq = seq.wrapping_add(1);
            }
            return Ok(data);
        }
    }

    fn write(&mut self, packet: &[u8; PACKET_SIZE]) -> Result<(), String> {
        self.device.write(packet).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn read(&mut self, packet: &mut [u8; PACKET_SIZE], timeout: Duration) -> Result<usize, String> {
        self.device
            .set_blocking_mode(false)
            .map_err(|e| e.to_string())?;
        let start = Instant::now();
        loop {
            match self.device.read_timeout(packet, 50) {
                Ok(0) => {}
                Ok(n) => {
                    self.device
                        .set_blocking_mode(true)
                        .map_err(|e| e.to_string())?;
                    return Ok(n);
                }
                Err(e) => return Err(e.to_string()),
            }
            if start.elapsed() > timeout {
                self.device
                    .set_blocking_mode(true)
                    .map_err(|e| e.to_string())?;
                return Ok(0);
            }
        }
    }
}
