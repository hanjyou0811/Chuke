use crate::cpu::interrupts::{Interrupts, SERIAL};

const TRANSFER_CYCLES: u16 = 1024;

#[derive(Default)]
pub struct Serial {
    data: u8,      // FF01
    control: u8,   // FF02
    cycles: u16,   // 送信が終わるまでの残り
}

impl Serial {
    pub fn emulate_cycle(&mut self, interrupts: &mut Interrupts) {
        if self.cycles == 0 { return; }
        self.cycles -= 1;
        if self.cycles == 0 {
            self.data = 0xFF;          
            self.control &= 0x7F;
            interrupts.irq(SERIAL);
        }
    }
    pub fn read(&self, addr: u16) -> u8 {
        match addr {
            0xFF01 => self.data,
            0xFF02 => self.control | 0x7E,
            _ => unreachable!(),
        }
    }
    pub fn write(&mut self, addr: u16, val: u8) {
        match addr {
            0xFF01 => self.data = val,
            0xFF02 => {
                self.control = val;
                self.cycles = if val & 0x81 == 0x81 {
                    TRANSFER_CYCLES
                } else {
                    0
                };
            }
            _ => unreachable!(),
        }
    }
}