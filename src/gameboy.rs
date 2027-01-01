use crate::bootrom::Bootrom;
use crate::bus::Bus;
use crate::cartridge::Cartridge;
use crate::cpu::Cpu;
use crate::joypad::Button;
use crate::audio::AudioSink;

pub const CPU_CLOCK_HZ: u128 = 4_194_304;
pub const M_CYCLE_CLOCK: u128 = 4;
// 1フレームのMサイクル数（通常速度）
pub const FRAME_M_CYCLES: usize = 17_556;

pub struct GameBoy {
    pub cpu: Cpu,
    pub bus: Bus,
}

impl GameBoy {
    pub fn new(bootrom: Bootrom, cartridge: Cartridge, audio: Box<dyn AudioSink>) -> Self {
        Self {
            cpu: Cpu::new(),
            bus: Bus::new(bootrom, cartridge, audio),
        }
    }

    // 通常速度の1Mサイクル分を進める。1フレーム描き終えたらtrueを返す
    pub fn step(&mut self) -> bool {
        let steps = if self.bus.double_speed { 2 } else { 1 };
        self.bus.run_hblank_dma(&self.cpu.interrupts);
        let stalled = self.bus.dma_stall > 0;
        if stalled { self.bus.dma_stall -= 1;}
        for _ in 0..steps {
            if !stalled && self.bus.dma_stall == 0 {
                self.cpu.emulate_cycle(&mut self.bus);
                self.bus.run_general_dma(&self.cpu.interrupts);
            }
            self.bus.timer.emulate_cycle(&mut self.cpu.interrupts);
            self.bus.serial.emulate_cycle(&mut self.cpu.interrupts);
            if let Some(addr) = self.bus.ppu.oam_dma {
                self.bus.ppu.oam_dma_emulate_cycle(self.bus.read(&self.cpu.interrupts, addr));
            }
        }
        self.bus.apu.emulate_cycle();
        self.bus.ppu.emulate_cycle(&mut self.cpu.interrupts)
    }

    pub fn run_frame(&mut self) {
        for _ in 0..FRAME_M_CYCLES {
            self.step();
        }
    }

    pub fn button_down(&mut self, button: Button) {
        self.bus.joypad.button_down(&mut self.cpu.interrupts, button);
    }

    pub fn button_up(&mut self, button: Button) {
        self.bus.joypad.button_up(button);
    }
}
