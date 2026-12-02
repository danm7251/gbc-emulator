use anyhow::{anyhow, bail};

use crate::{cartridge::Cartridge, io_registers::{IORegisters, WBK}};

const VRAM_START: u16 = 0x8000;
const VRAM_SIZE: u16 = 0x2000;
const VRAM_END: u16 = VRAM_START + VRAM_SIZE;

const ERAM_START: u16 = 0xA000;
const ERAM_SIZE: u16 = 0x2000;
const ERAM_END: u16 = ERAM_START + ERAM_SIZE;

const NUM_WRAM_BANKS: usize = 8;
const WRAM_BANK_SIZE: u16 = 0x1000;

const WRAM_ADDR_SPACE_START: u16 = 0xC000;
const WRAM_ADDR_SPACE_SIZE: u16 = 0x2000;
const WRAM_ADDR_SPACE_END: u16 = WRAM_ADDR_SPACE_START + WRAM_ADDR_SPACE_SIZE;

const OAM_START: u16 = 0xFE00;
const OAM_SIZE: u16 = 0x00A0;
const OAM_END: u16 = OAM_START + OAM_SIZE;

const IO_START: u16 = 0xFF00;
const IO_SIZE: u16 = 0x0080;
const IO_END: u16 = IO_START + IO_SIZE;

const HRAM_START: u16 = 0xFF80;
const HRAM_SIZE: u16  = 0x007F;
const HRAM_END: u16 = HRAM_START + HRAM_SIZE;

const IE_ADDR: u16 = 0xFFFF;

#[derive(Debug, PartialEq)]
pub enum AccessOrigin {
    Cpu,
    Ppu,
}

/// Provides the memory interface between the CPU and the system's components.
///
/// The bus routes memory accesses to the appropriate component based on the
/// requested address. It is responsible for address decoding, while individual
/// components handle the behaviour of their respective memory regions.
pub struct Bus {
    cgb_mode: bool,
    pub cartridge: Cartridge,
    vram: [u8; VRAM_SIZE as usize],
    wram: [[u8; WRAM_BANK_SIZE as usize]; NUM_WRAM_BANKS],
    oam: [u8; OAM_SIZE as usize],
    oam_cpu_access_enabled: bool,
    io_registers: IORegisters,
    hram: [u8; HRAM_SIZE as usize],
    interrupt_enable: u8,
}

impl Bus {
    pub fn init(cartridge: Cartridge) -> Self {
        Self {
            cartridge,
            cgb_mode: false, // Shouldn't be hardcoded
            vram: [0; VRAM_SIZE as usize],
            wram: [[0; WRAM_BANK_SIZE as usize]; NUM_WRAM_BANKS],
            oam: [0; OAM_SIZE as usize],
            oam_cpu_access_enabled: true,
            io_registers: IORegisters::dmg_mode(),
            hram: [0; HRAM_SIZE as usize],
            interrupt_enable: 0x00,
        }
    }

    pub fn oam_lock(&mut self, value: bool) {
        self.oam_cpu_access_enabled = value;
    }

    pub fn cpu_read(&self, addr: u16) -> anyhow::Result<u8> {
        self.read(addr, &AccessOrigin::Cpu)
    }

    pub fn cpu_write(&mut self, addr: u16, data: u8) -> anyhow::Result<()> {
        self.write(addr, data, &AccessOrigin::Cpu)
    }

    pub fn ppu_read(&self, addr: u16) -> anyhow::Result<u8> {
        self.read(addr, &AccessOrigin::Ppu)
    }

    pub fn ppu_write(&mut self, addr: u16, data: u8) -> anyhow::Result<()> {
        self.write(addr, data, &AccessOrigin::Ppu)
    }

    /// Reads a byte from the specified memory address.
    fn read(&self, addr: u16, access_origin: &AccessOrigin) -> anyhow::Result<u8> {
        match addr {
            0x0000..=0x7FFF => self.cartridge.read(addr),
            VRAM_START..VRAM_END => self.read_vram(addr),
            ERAM_START..ERAM_END => {
                let e = anyhow!("Read at unimplemented ERAM address {addr:#06X} attempted");
                tracing::error!("{e}");
                Err(e)
            },
            WRAM_ADDR_SPACE_START..WRAM_ADDR_SPACE_END => self.read_wram(addr),
            OAM_START..OAM_END => self.read_oam(addr, access_origin),
            IO_START..IO_END => self.io_registers.read(addr),
            HRAM_START..HRAM_END => self.read_hram(addr),
            IE_ADDR => {
                let value = self.interrupt_enable;
                tracing::info!("[IE Read][{value:#08b}]");
                Ok(value)
            },
            _ => {
                tracing::warn!("Read at unusable address {addr:#06X} attempted -> returning 0xFF");
                Ok(0xFF)
            },
        }
    }

    /// Writes a byte to the specified memory address.
    fn write(&mut self, addr: u16, data: u8, access_origin: &AccessOrigin) -> anyhow::Result<()> {
        match addr {
            0x0000..=0x7FFF => {
                tracing::warn!("Write at ROM address {addr:#06X} attempted -> No-op");
                Ok(())
            },
            VRAM_START..VRAM_END => self.write_vram(addr, data),
            ERAM_START..ERAM_END => {
                let e = anyhow!("Write at unimplemented ERAM address {addr:#06X} attempted");
                tracing::error!("{e}");
                Err(e)
            },
            WRAM_ADDR_SPACE_START..WRAM_ADDR_SPACE_END => self.write_wram(addr, data),
            OAM_START..OAM_END => self.write_oam(addr, data, access_origin),
            IO_START..IO_END => self.io_registers.write(addr, data),
            HRAM_START..HRAM_END => self.write_hram(addr, data),
            IE_ADDR => {
                self.interrupt_enable = data;
                tracing::info!("[IE Write][{data:#08b}]");
                Ok(())
            },
            _ => {
                tracing::warn!("Write at unusable address {addr:#06X} attempted -> no-op");
                Ok(())
            }
        }
    }

    #[tracing::instrument(skip(self, addr))]
    fn read_vram(&self, addr: u16) -> anyhow::Result<u8> {
        if !(VRAM_START..VRAM_END).contains(&addr) {
            let err_msg = format!("Invalid address {addr:#06X} encountered in VRAM read handler");
            tracing::error!("{err_msg}");
            bail!(err_msg)
        }
        
        let data = self.vram[(addr - VRAM_START) as usize];
        tracing::info!("[{data:#04X} @ {addr:#06X}]");
        Ok(data)
    }

    #[tracing::instrument(skip(self, addr, data))]
    fn write_vram(&mut self, addr: u16, data: u8) -> anyhow::Result<()> {
        if !(VRAM_START..VRAM_END).contains(&addr) {
            let err_msg = format!("Invalid address {addr:#06X} encountered in VRAM write handler");
            tracing::error!("{err_msg}");
            bail!(err_msg)
        }

        self.vram[(addr - VRAM_START) as usize] = data;
        tracing::info!("[{data:#04X} @ {addr:#06X}]");
        Ok(())
    }

    #[tracing::instrument(skip(self, addr))]
    fn read_wram(&self, addr: u16) -> anyhow::Result<u8> {
        match addr {
            0xC000..=0xCFFF => {
                tracing::info!("[Bank 0][{addr:#06X}]");
                Ok(self.wram[0][(addr - WRAM_ADDR_SPACE_START) as usize])
            },
            0xD000..=0xDFFF => {
                let wbk: u8;
                if !self.cgb_mode {
                    wbk = 1;
                } else {
                    wbk = self.io_registers.read(WBK)?;
                }

                tracing::info!("[Bank {wbk}][{addr:#06X}]");
                Ok(self.wram[wbk as usize + 1][(addr - (WRAM_ADDR_SPACE_START + WRAM_BANK_SIZE)) as usize])
            },
            _ => {
                let err_msg = format!("Invalid address {addr:#06X} encountered in WRAM read handler");
                tracing::error!("{err_msg}");
                bail!(err_msg)
            }
        }
    }

    #[tracing::instrument(skip(self, addr, data))]
    fn write_wram(&mut self, addr: u16, data: u8) -> anyhow::Result<()> {
        match addr {
            0xC000..=0xCFFF => {
                tracing::info!("[Bank 0][{data:#04X} @ {addr:#06X}]");
                Ok(self.wram[0][(addr - WRAM_ADDR_SPACE_START) as usize] = data)
            },
            0xD000..=0xDFFF => {
                let wbk: u8;
                if !self.cgb_mode {
                    wbk = 1;
                } else {
                    wbk = self.io_registers.read(WBK)?;
                }

                tracing::info!("[Bank {wbk}][{data:#04X} @ {addr:#06X}]");
                Ok(self.wram[wbk as usize + 1][(addr - (WRAM_ADDR_SPACE_START + WRAM_BANK_SIZE)) as usize] = data)
            },
            _ => {
                let err_msg = format!("Invalid address {addr:#06X} encountered in WRAM write handler");
                tracing::error!("{err_msg}");
                bail!(err_msg)
            }
        }
    }

    #[tracing::instrument(skip(self, addr, access_origin))]
    fn read_oam(&self, addr: u16, access_origin: &AccessOrigin) -> anyhow::Result<u8> {
        if !(OAM_START..OAM_END).contains(&addr) {
            let err_msg = format!("Invalid address {addr:#06X} encountered in OAM read handler");
            tracing::error!("{err_msg}");
            bail!(err_msg)
        }

        if !self.oam_cpu_access_enabled && *access_origin == AccessOrigin::Cpu {
            tracing::warn!("Read at [{addr:#06X}] by CPU attempted while OAM locked -> returning 0xFF");
            return Ok(0xFF)
        }

        let data = self.oam[(addr - OAM_START) as usize];
        tracing::info!("[{data:#04X} @ {addr:#06X}]");
        Ok(data)
    }

    #[tracing::instrument(skip(self, addr, data, access_origin))]
    fn write_oam(&mut self, addr: u16, data: u8, access_origin: &AccessOrigin) -> anyhow::Result<()> {
        if !(OAM_START..OAM_END).contains(&addr) {
            let err_msg = format!("Invalid address {addr:#06X} encountered in OAM write handler");
            tracing::error!("{err_msg}");
            bail!(err_msg)
        }

        if !self.oam_cpu_access_enabled && *access_origin == AccessOrigin::Cpu {
            tracing::warn!("Write [{data:#04X} @ {addr:#06X}] by CPU attempted while OAM locked -> No-op");
            return Ok(())
        }

        self.oam[(addr - OAM_START) as usize] = data;
        tracing::info!("[{data:#04X} @ {addr:#06X}]");
        Ok(())
    }  

    #[tracing::instrument(skip(self, addr))]
    fn read_hram(&self, addr: u16) -> anyhow::Result<u8> {
        if !(HRAM_START..HRAM_END).contains(&addr) {
            let err_msg = format!("Invalid address {addr:#06X} encountered in HRAM read handler");
            tracing::error!("{err_msg}");
            bail!(err_msg)
        }

        let data = self.hram[(addr - HRAM_START) as usize];
        tracing::info!("[{data:#04X} @ {addr:#06X}]");
        Ok(data)
    }

    #[tracing::instrument(skip(self, addr, data))]
    fn write_hram(&mut self, addr: u16, data: u8) -> anyhow::Result<()> {
        if !(HRAM_START..HRAM_END).contains(&addr) {
            let err_msg = format!("Invalid address {addr:#06X} encountered in HRAM write handler");
            tracing::error!("{err_msg}");
            bail!(err_msg)
        }

        self.hram[(addr - HRAM_START) as usize] = data;
        tracing::info!("[{data:#04X} @ {addr:#06X}]");
        Ok(())
    }
}