use crate::{cpu::interrupts::{self, Interrupts}, ppu::Mode::Drawing};

#[cfg(test)]
mod hdma_tests {
    use super::Ppu;

    #[test]
    fn cancellation_preserves_remaining_blocks_without_starting_gdma() {
        let mut ppu = Ppu::new(true);
        assert_eq!(ppu.read(0xFF55), 0xFF);
        ppu.write(0xFF55, 0x82);
        assert_eq!(ppu.read(0xFF55), 2);
        // 1ブロック転送済みの状態。
        ppu.hblank_dma = Some(2);
        ppu.write(0xFF55, 0x00);
        assert_eq!(ppu.hblank_dma, None);
        assert_eq!(ppu.general_dma, None);
        assert_eq!(ppu.read(0xFF55), 0x81);
        ppu.write(0xFF55, 0x80);
        assert_eq!(ppu.read(0xFF55), 0);
    }
}

// lcdcレジスタ
const PPU_ENABLE: u8 = 1 << 7;
const WINDOW_TILE_MAP: u8 = 1 << 6;
const WINDOW_ENABLE: u8 = 1 << 5;
const TILE_DATA_ADDRESSING_MODE: u8 = 1 << 4;
const BG_TILE_MAP: u8 = 1 << 3;
const SPRITE_SIZE: u8 = 1 << 2;
const SPRITE_ENABLE: u8 = 1 << 1;
const BG_WINDOW_ENABLE: u8 = 1 << 0;

// statレジスタ
const LYC_EQ_LY_INT: u8 = 1 << 6;
const OAM_SCAN_INT: u8 = 1 << 5;
const VBLANK_INT: u8 = 1 << 4;
const HBLANK_INT: u8 = 1 << 3;
const LYC_EQ_LY: u8 = 1 << 2;

// sprite flags
const OBJ2BG_PRIORIY: u8 = 1 << 7;
const Y_FLIP: u8 = 1 << 6;
const X_FLIP: u8 = 1 << 5;
const PALETTE: u8 = 1 << 4;

pub const LCD_WIDTH: usize = 160;
pub const LCD_HEIGHT: usize = 144;

#[derive(Copy, Clone, PartialEq, Eq)]
enum Mode {
    HBlank = 0,
    VBlank = 1,
    OamScan = 2,
    Drawing = 3,
}
pub struct Ppu {
    mode: Mode,
    // ff40 lcdcレジスタ
    lcdc: u8,
    // ff41 statレジスタ 割り込みとか
    stat: u8,
    // ff42 scy
    // ff43 scx
    scy: u8,
    scx: u8,
    // ff44 lyレジスタ 今何行目のレンダリングをしているか
    ly: u8,
    // ff45 lycレジスタ ly == lycで割り込み
    lyc: u8,
    // ff47, bg/window
    // ff48, obp0 パレットデータ
    // ff49, obp1 パレットデータ
    bgp: u8,
    obp0: u8,
    obp1: u8,

    // ff4a wyレジスタ
    // ff4b wxレジスタ
    wy: u8,
    wx: u8,

    // 0x8000~0x9FFF VRAM
    // 0xFE00~0xFE9F OAM
    vram: Box<[[u8; 0x2000]; 2]>,
    vram_bank: usize,
    oam: Box<[u8; 0xA0]>,
    buffer: Box<[[u8; 3]; LCD_WIDTH * LCD_HEIGHT]>,

    cycles: usize,

    wly: u8,

    pub oam_dma: Option<u16>,

    // for CGB
    is_cgb: bool, 
    // ff68 bg palette index
    // ff69 bg palette data
    bgpi: u8,
    bgpd: Box<[u8; 0x40]>,

    // ff6a obj palette index
    // ff6b obj palette data
    obpi: u8, 
    obpd: Box<[u8; 0x40]>,

    // hdma src, dst
    pub hdma_src: u16,
    hdma_dst: u16,

    // hdma
    pub hblank_dma: Option<u16>,
    pub hblank_started: bool,
    pub hdma_status: u8,
    pub general_dma: Option<u16>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Sprite {
    y: u8,
    x: u8,
    tile_idx: u8,
    flags: u8,
}

impl Ppu {
    pub fn new(is_cgb: bool) -> Self {
        Self {
            mode: Mode::OamScan,
            lcdc: 0,
            stat: 0,
            scy: 0,
            scx: 0,
            ly: 0,
            lyc: 0,
            bgp: 0,
            obp0: 0,
            obp1: 0,
            wy: 0,
            wx: 0,
            vram: Box::new([[0; 0x2000]; 2]),
            vram_bank: 0,
            oam: Box::new([0; 0xA0]),
            buffer: Box::new([[0; 3]; LCD_WIDTH * LCD_HEIGHT]),
            cycles: 20,
            wly: 0,
            oam_dma: None,

            is_cgb,
            bgpi: 0,
            bgpd: Box::new([0; 0x40]),
            obpi: 0, 
            obpd: Box::new([0; 0x40]),

            hdma_src: 0,
            hdma_dst: 0,

            hblank_dma: None,
            hblank_started: false,
            hdma_status: 0xFF,
            general_dma: None,
        }
    }

    pub fn read(&self, addr: u16) -> u8 {
        match addr {
            // vram
            0x8000..=0x9FFF => if self.mode == Mode::Drawing {
                0xFF
            } else {
                self.vram[self.vram_bank][addr as usize & 0x1FFF]
            },
            // oam
            0xFE00..=0xFE9F => if self.mode == Mode::Drawing || self.mode == Mode::OamScan {
                0xFF
            } else {
                if self.oam_dma.is_some() {
                    0xFF
                }else {
                    self.oam[addr as usize & 0xFF]
                }
            },
            0xFF40 => self.lcdc,
            0xFF41 => 0x80 | self.stat | self.mode as u8,
            0xFF42 => self.scy,
            0xFF43 => self.scx,
            0xFF44 => self.ly,
            0xFF45 => self.lyc,
            0xFF47 => self.bgp,
            0xFF48 => self.obp0,
            0xFF49 => self.obp1,
            0xFF4A => self.wy,
            0xFF4B => self.wx,
            0xFF4F => 0xFE | self.vram_bank as u8,
            0xFF55 => if let Some(blocks) = self.hblank_dma {
                (blocks - 1) as u8
            } else {
                self.hdma_status
            },
            0xFF68 => self.bgpi,
            0xFF69 => if self.mode != Mode::Drawing {
                self.bgpd[(self.bgpi & 0x3F) as usize]
            } else {
                0xFF
            },
            0xFF6A => self.obpi,
            0xFF6B => if self.mode != Mode::Drawing {
                self.obpd[(self.obpi & 0x3F) as usize]
            } else {
                0xFF
            },
            _ => unreachable!(),
        }
    }
    pub fn write(&mut self, addr: u16, val: u8) {
        match addr {
            // vram
            0x8000..=0x9FFF => if self.mode == Mode::Drawing {
                // アクセスできない
            } else {
                self.vram[self.vram_bank][addr as usize & 0x1FFF] = val;
            },
            // oam
            0xFE00..=0xFE9F => if self.mode == Mode::Drawing || self.mode == Mode::OamScan {
                // アクセスできない
            } else {
                if self.oam_dma.is_none() {
                    self.oam[addr as usize & 0xFF] = val;
                }
            },
            0xFF40 => self.lcdc = val,
            0xFF41 => self.stat = (self.stat & LYC_EQ_LY) | (val & 0xF8),
            0xFF42 => self.scy = val,
            0xFF43 => self.scx = val,
            0xFF45 => self.lyc = val,
            0xFF46 => self.oam_dma = Some((val as u16) << 8),
            0xFF47 => self.bgp = val,
            0xFF48 => self.obp0 = val,
            0xFF49 => self.obp1 = val,
            0xFF4A => self.wy = val,
            0xFF4B => self.wx = val,
            0xFF4F => self.vram_bank = (val & 0x01) as usize,
            0xFF51 => self.hdma_src = (self.hdma_src & 0xF0) | ((val as u16) & 0xFF) << 8,
            0xFF52 => self.hdma_src = (self.hdma_src & 0xFF00) | ((val as u16) & 0xF0),
            0xFF53 => self.hdma_dst = (self.hdma_dst & 0xF0) | ((val as u16) & 0x1F) << 8,
            0xFF54 => self.hdma_dst = (self.hdma_dst & 0x1F00) | ((val as u16) & 0xF0),
            0xFF55 => {
                if let Some(blocks) = self.hblank_dma && val & 0x80 == 0 {
                    self.hdma_status = 0x80 | (blocks - 1) as u8;
                    self.hblank_dma = None;
                } else {
                    let blocks = (val & 0x7F) as u16 + 1;

                    if val & 0x80 == 0 {
                        self.general_dma = Some(blocks);
                    } else {
                        self.hblank_dma = Some(blocks);
                    }
                }
            },
            0xFF68 => self.bgpi = val,
            0xFF69 => if self.mode != Drawing {
                self.bgpd[(self.bgpi & 0x3F) as usize] = val;
                if self.bgpi & 0x80 != 0 {
                    self.bgpi = (self.bgpi & 0x80) | ((self.bgpi.wrapping_add(1))) & 0x3F;
                }
            },
            0xFF6A => self.obpi = val,
            0xFF6B => if self.mode != Drawing {
                self.obpd[(self.obpi & 0x3F) as usize] = val;
                if self.obpi & 0x80 != 0 {
                    self.obpi = (self.obpi & 0x80) | ((self.obpi.wrapping_add(1)) & 0x3F);
                }
            },
            _ => unreachable!("{}", addr),
        }
    }

    fn get_pixel_from_tile(&self, bank: usize, tile_idx: usize, row: u8, col: u8) -> u8 {
        let r = (row * 2) as usize;
        let c = (7 - col) as usize;
        let tile_addr = tile_idx << 4;
        let low = self.vram[bank][(tile_addr | r) & 0x1FFF];
        let high = self.vram[bank][(tile_addr | (r + 1)) & 0x1FFF];
        (((high >> c) & 1) << 1) | ((low >> c) & 1)
    }

    fn get_tile_idx_from_tile_map(&self, tile_map: bool, row: u8, col: u8) -> usize {
        let start_addr: usize = 0x1800 | ((tile_map as usize) << 10);
        let ret = self.vram[0][start_addr | (((row as usize) << 5) + col as usize)];
        if self.lcdc & TILE_DATA_ADDRESSING_MODE > 0 {
            ret as usize
        } else {
            ((ret as i8 as i16) + 0x100) as usize
        }
    }

    fn get_tile_attr_from_tile_map(&self, tile_map: bool, row: u8, col: u8) -> u8 {
        let start_addr: usize = 0x1800 | ((tile_map as usize) << 10);
        self.vram[1][start_addr | (((row as usize) << 5) + col as usize)]
    }

    fn render_bg(&mut self, bg_prio: &mut [bool; LCD_WIDTH], bg_attr_prio: &mut [bool; LCD_WIDTH]) {
        if !self.is_cgb && self.lcdc & BG_WINDOW_ENABLE == 0 {
            return ;
        }
        let y = self.ly.wrapping_add(self.scy);
        for i in 0..LCD_WIDTH {
            let x = (i as u8).wrapping_add(self.scx);

            let tile_idx = self.get_tile_idx_from_tile_map(
                self.lcdc & BG_TILE_MAP > 0,
                y >> 3, x >> 3
            );
            let attr = if self.is_cgb {
                self.get_tile_attr_from_tile_map(self.lcdc & BG_TILE_MAP > 0, y >> 3, x >> 3)
            } else {
                0
            };
            let bank = ((attr >> 3) & 1) as usize;
            let row = if attr & Y_FLIP > 0 { 7 - (y & 7) } else { y & 7 };
            let col = if attr & X_FLIP > 0 { 7 - (x & 7) } else { x & 7 };
            let pixel = self.get_pixel_from_tile(bank, tile_idx, row, col);

            self.buffer[(self.ly as usize * LCD_WIDTH) + i] = if self.is_cgb {
                Self::get_cgb_color(&self.bgpd, attr & 0b111, pixel)
            } else {
                Self::get_dmg_color(&self.bgpd, 0, self.bgp, pixel)
            };
            bg_prio[i] = pixel != 0;
            bg_attr_prio[i] = (attr & 0x80) != 0;
        }
    }

    fn render_window(&mut self, bg_prio: &mut [bool; LCD_WIDTH], bg_attr_prio: &mut [bool; LCD_WIDTH]) {
        if (!self.is_cgb && self.lcdc & BG_WINDOW_ENABLE == 0) || self.lcdc & WINDOW_ENABLE == 0 || self.wy > self.ly {
            return ;
        }
        let mut wly_add = 0;
        let y = self.wly;
        for i in 0..LCD_WIDTH {
            let (x, overflow) = (i as u8).overflowing_sub(self.wx.wrapping_sub(7));
            if overflow {
                continue;
            }
            wly_add = 1;

            let tile_idx = self.get_tile_idx_from_tile_map(
                self.lcdc & WINDOW_TILE_MAP > 0,
                y >> 3, x >>3
            );
            let attr = if self.is_cgb {
                self.get_tile_attr_from_tile_map(self.lcdc & WINDOW_TILE_MAP > 0, y >> 3, x >> 3)
            } else {
                0
            };
            let bank = ((attr >> 3) & 1) as usize;
            let row = if attr & Y_FLIP > 0 { 7 - (y & 7)} else { y & 7 };
            let col = if attr & X_FLIP > 0 { 7 - (x & 7)} else { x & 7 };
            let pixel = self.get_pixel_from_tile(bank, tile_idx, row, col);

            self.buffer[(self.ly as usize * LCD_WIDTH) + i] = if self.is_cgb {
                Self::get_cgb_color(&self.bgpd, attr & 0b111, pixel)
            } else {
                Self::get_dmg_color(&self.bgpd, 0, self.bgp, pixel)
            };
            bg_prio[i] = pixel != 0;
            bg_attr_prio[i] = (attr & 0x80) != 0;
        }
        self.wly += wly_add;
    }

    fn render_sprite(&mut self, bg_prio: &[bool; LCD_WIDTH], bg_attr_prio: &[bool; LCD_WIDTH]) {
        if self.lcdc & SPRITE_ENABLE == 0 {
            return ;
        }
        let size = if self.lcdc & SPRITE_SIZE > 0 { 16 } else { 8 };

        let mut sprites: Vec<Sprite> = unsafe {
            std::mem::transmute::<[u8; 0xA0], [Sprite; 40]>(
                self.oam.as_ref().clone()
            )
        }.into_iter().filter_map(|mut sprite| {
            sprite.y = sprite.y.wrapping_sub(16);
            sprite.x = sprite.x.wrapping_sub(8);
            if self.ly.wrapping_sub(sprite.y) < size {
                Some(sprite)
            } else {
                None
            }
        }).take(10).collect();
        sprites.reverse();
        if !self.is_cgb {
            sprites.sort_by(|&a, &b| b.x.cmp(&a.x));
        }
        for sprite in sprites {
            let palette = if sprite.flags & PALETTE > 0 { self.obp1 } else { self.obp0 };
            let mut tile_idx = sprite.tile_idx as usize;
            let mut row = if sprite.flags & Y_FLIP > 0 {
                size - 1 - self.ly.wrapping_sub(sprite.y)
            } else {
                self.ly.wrapping_sub(sprite.y)
            };
            if size == 16 {
                tile_idx &= 0xFE;
            } 
            tile_idx += (row >= 8) as usize;
            row &= 7;

            for col in 0..8 {
                let col_flipped = if sprite.flags & X_FLIP > 0 {
                    7 - col
                } else {
                    col
                };
                let bank = if self.is_cgb { ((sprite.flags >> 3) & 1) as usize} else { 0 };
                let pixel = self.get_pixel_from_tile(bank, tile_idx, row, col_flipped);
                let i = sprite.x.wrapping_add(col) as usize;
                if i < LCD_WIDTH && pixel > 0 {
                    let sprite_front = bg_prio[i] == false 
                        || (self.is_cgb && self.lcdc & BG_WINDOW_ENABLE == 0) 
                        || (sprite.flags & OBJ2BG_PRIORIY == 0 && bg_attr_prio[i] == false);
                    if sprite_front {
                        self.buffer[(self.ly as usize * LCD_WIDTH) + i] = if self.is_cgb {
                            Self::get_cgb_color(&self.obpd, sprite.flags & 0b111, pixel)
                        } else {
                            Self::get_dmg_color(&self.obpd, (sprite.flags >> 4) & 1, palette, pixel)
                        }
                    }
                }
            }
        }
    }

    pub fn oam_dma_emulate_cycle(&mut self, val: u8) {
        if let Some(addr) = self.oam_dma {
            if self.mode == Mode::Drawing || self.mode == Mode::OamScan {

            } else {
                self.oam[addr as usize & 0xFF] = val;
            }
            self.oam_dma = Some(addr.wrapping_add(1)).filter(| &x| (x as u8) < 0xA0);
        }
    }

    fn check_lyc_eq_ly(&mut self, interrupts: &mut Interrupts) {
        if self.ly == self.lyc {
            self.stat |= LYC_EQ_LY;
            if self.stat & LYC_EQ_LY_INT > 0 {
                interrupts.irq(interrupts::STAT);
            }
        } else {
            self.stat &= !LYC_EQ_LY;
        }
    }

    pub fn emulate_cycle(&mut self, interrupts: &mut Interrupts) -> bool {
        if self.lcdc & PPU_ENABLE == 0 {
            return false;
        }

        self.cycles -= 1;
        if self.cycles > 0 {
            return false;
        }
        
        let mut ret = false;
        let mut bg_prio = [false; LCD_WIDTH];
        let mut bg_attr_prio = [false; LCD_WIDTH];
        match self.mode {
            Mode::HBlank => {
                self.ly += 1;
                if self.ly < 144 {
                    self.mode = Mode::OamScan;
                    self.cycles = 20;
                    if self.stat & OAM_SCAN_INT > 0 {
                        interrupts.irq(interrupts::STAT);
                    }
                } else {
                    self.mode = Mode::VBlank;
                    self.cycles = 114;
                    interrupts.irq(interrupts::VBLANK);
                    if self.stat & VBLANK_INT > 0 {
                        interrupts.irq(interrupts::STAT);
                    }
                }
                self.check_lyc_eq_ly(interrupts);
            },
            Mode::VBlank => {
                self.ly += 1;
                if self.ly > 153 {
                    ret = true;
                    self.ly = 0;
                    self.wly = 0;
                    self.mode = Mode::OamScan;
                    self.cycles = 20;
                    if self.stat & OAM_SCAN_INT > 0 {
                        interrupts.irq(interrupts::STAT);
                    }
                } else {
                    self.cycles = 114;
                }
                self.check_lyc_eq_ly(interrupts);
            },
            Mode::OamScan => {
                self.mode = Mode::Drawing;
                self.cycles = 43;
            },
            Mode::Drawing => {
                self.render_bg(&mut bg_prio, &mut bg_attr_prio);
                self.render_window(&mut bg_prio, &mut bg_attr_prio);
                self.render_sprite(&bg_prio, &bg_attr_prio);
                self.mode = Mode::HBlank;
                self.hblank_started = true;
                self.cycles = 51;
                if self.stat & HBLANK_INT > 0{
                    interrupts.irq(interrupts::STAT);
                }
            },
        }
        ret
    }

    fn get_dmg_color(palette_data: &[u8; 0x40], palette: u8, dmg_palette: u8, pixel: u8) -> [u8; 3] {
        let color_idx = (dmg_palette >> (pixel << 1)) & 0b11;
        Self::get_cgb_color(palette_data, palette, color_idx)
    }

    fn get_cgb_color(palette_data : &[u8; 0x40], palette: u8, pixel: u8) -> [u8; 3] {
        let addr = (palette * 8 + pixel * 2) as usize;
        let low = palette_data[addr] as u16;
        let high = palette_data[addr + 1] as u16;
        let color = (high << 8) | low;

        let r = (color & 0x1F) as u8;
        let g = ((color >> 5) & 0x1F) as u8;
        let b = ((color >> 10) & 0x1F) as u8;
        [r, g, b].map(|color| (color << 3) | (color >> 2))
    }
    
    pub fn hdma_write(&mut self, val: u8) {
        self.vram[self.vram_bank][self.hdma_dst as usize & 0x1FFF] = val;
        self.hdma_src = self.hdma_src.wrapping_add(1);
        self.hdma_dst = (self.hdma_dst + 1) & 0x1FFF;
    }

    pub fn pixel_buffer(&self) -> Box<[u8]> {
        self.buffer.iter().flatten().copied().collect()
    }

    pub fn set_mode(&mut self, is_cgb: bool) {
        self.is_cgb = is_cgb;
    }
}
