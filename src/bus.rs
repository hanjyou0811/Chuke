use crate::bootrom::Bootrom;
use crate::hram::HRam;
use crate::wram::WRam;
use crate::ppu::Ppu;
use crate::cartridge::{Cartridge};
use crate::cpu::{
    interrupts::Interrupts,
};
use crate::timer::Timer;
use crate::joypad::{Joypad};
use crate::apu::Apu;
use crate::audio::AudioSink;
use crate::serial::Serial;
use std::io;

pub struct Bus {
    bootrom: Bootrom,
    wram: WRam,
    hram: HRam,
    pub cartridge: Cartridge,
    pub apu: Apu,
    pub timer: Timer,
    pub joypad: Joypad,
    pub ppu: Ppu,
    pub serial: Serial,
    pub double_speed: bool,
    pub speed_switch: bool,
    pub dma_stall: u16,
}
impl Bus {
    pub fn new(bootrom: Bootrom, cartridge: Cartridge, audio: Box<dyn AudioSink>) -> Self {
        Self {
            bootrom,
            wram: WRam::new(),
            hram: HRam::new(),
            cartridge,
            // ブートROMはCGBモードを常に要求するので、終了時(FF50書き込み時)にflagを読んで切り替える
            ppu: Ppu::new(true),
            timer: Timer::default(),
            joypad: Joypad::new(),
            apu: Apu::new(audio),
            serial: Serial::default(),
            double_speed: false,
            speed_switch: false,
            dma_stall: 0,
        }
    }
    pub fn read(&self, interrupts: &Interrupts, addr: u16) -> u8 {
        match addr {
            0x0000..=0x00FF | 0x0200..=0x08FF=> if self.bootrom.is_active() {
                self.bootrom.read(addr)
            } else {
                self.cartridge.read(addr)
            },
            0x0100..=0x7FFF => self.cartridge.read(addr),
            0x8000..=0x9FFF => self.ppu.read(addr),
            0xA000..=0xBFFF => self.cartridge.read(addr),
            0xFE00..=0xFE9F => self.ppu.read(addr),
            0xFF00          => self.joypad.read(),
            0xFF01..=0xFF02 => self.serial.read(addr),
            0xFF04..=0xFF07 => self.timer.read(addr),
            0xFF10..=0xFF26 | 0xFF30..=0xFF3F => self.apu.read(addr),
            0xFF40..=0xFF4B | 0xFF4F | 0xFF68..=0xFF6B => self.ppu.read(addr),
            0xFF4D => (self.double_speed as u8) << 7 | 0x7E | self.speed_switch as u8,
            0xFF55 => self.ppu.read(addr),
            0xFF0F          => interrupts.read(addr),
            0xFFFF          => interrupts.read(addr),
            0xC000..=0xFDFF | 0xFF70 => self.wram.read(addr),
            0xFF80..=0xFFFE => self.hram.read(addr),
            _               => 0xFF,
        }
    }
    pub fn write(&mut self, interrupts: &mut Interrupts, addr: u16, val: u8) {
        match addr {
            0x0000..=0x00FF => if !self.bootrom.is_active() {
                self.cartridge.write(addr, val);
            }
            0x0100..=0x7FFF => self.cartridge.write(addr, val),
            0x8000..=0x9FFF => self.ppu.write(addr, val),
            0xA000..=0xBFFF => self.cartridge.write(addr, val),
            0xFE00..=0xFE9F => self.ppu.write(addr, val),
            0xFF00          => self.joypad.write(addr, val),
            0xFF01..=0xFF02 => self.serial.write(addr, val),
            0xFF04..=0xFF07 => self.timer.write(addr, val),
            0xFF10..=0xFF26 | 0xFF30..=0xFF3F => self.apu.write(addr, val),
            0xFF40..=0xFF4B | 0xFF4F | 0xFF68..=0xFF6B  => self.ppu.write(addr, val),
            0xFF4D => {
                self.speed_switch = val & 1 != 0;
            },
            0xFF51..=0xFF55 => self.ppu.write(addr, val),
            0xFF0F          => interrupts.write(addr, val),
            0xFFFF           => interrupts.write(addr, val),
            0xC000..=0xFDFF | 0xFF70 => self.wram.write(addr, val),
            0xFF50          => {
                self.bootrom.write(addr, val);
                self.ppu.set_mode(matches!(self.cartridge.header.cgb_flag[0], 0x80 | 0xC0));
            },
            0xFF80..=0xFFFE => self.hram.write(addr, val),
            _               => (),
        }
    }

    pub fn run_general_dma(&mut self, interrupts: &Interrupts) {
        let Some(blocks) = self.ppu.general_dma.take() else {return};
        self.dma_stall = blocks * 8;
        for _ in 0..blocks {
            self.transfer_hdma_block(interrupts);
        }
        self.ppu.hdma_status = 0xFF;
    }
    pub fn run_hblank_dma(&mut self, interrupts: &Interrupts) {
        if !self.ppu.hblank_started { return; }
        self.ppu.hblank_started = false;

        let Some(blocks) = self.ppu.hblank_dma else { return };
        self.transfer_hdma_block(interrupts);
        self.dma_stall += 8;

        if blocks > 1 {
            self.ppu.hblank_dma = Some(blocks - 1);
        } else {
            self.ppu.hblank_dma = None;
            self.ppu.hdma_status = 0xFF;
        }
    }

    fn transfer_hdma_block(&mut self, interrupts: &Interrupts) {
        for _ in 0..16 {
            let val = self.read(interrupts, self.ppu.hdma_src);
            self.ppu.hdma_write(val);
        }
    }

    pub fn save_cartridge_if_ready(&mut self, current_frame: u64) -> io::Result<()> {
        self.cartridge.save_if_ready(current_frame)
    }

    pub fn flush_cartridge_save(&mut self, current_frame: u64) -> io::Result<()> {
        self.cartridge.flush_save(current_frame)
    }
}
