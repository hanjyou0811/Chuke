const DAY: u64 = 24 * 60 * 60;

pub struct Rtc {
    seconds: u64,       // 時計の値（秒）
    updated_at: u64,    // 最後に更新した時刻（秒）
    halted: bool,
    carry: bool,        // 512日を超えた
    latched: [u8; 5],   // 写し取った値
    latch_ready: bool,  // 直前に0が書かれたか
}
impl Rtc {
    pub fn new(now: u64) -> Self {
        Self { seconds: 0, updated_at: now, halted: false,
               carry: false, latched: [0; 5], latch_ready: false }
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn now() -> u64 {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
    }
    // ブラウザではSystemTimeが使えないので、JavaScriptの時刻を使う
    #[cfg(target_arch = "wasm32")]
    pub fn now() -> u64 {
        (js_sys::Date::now() / 1000.0) as u64
    }
    fn update(&mut self, now: u64) {
        let elapsed = now.saturating_sub(self.updated_at);
        self.updated_at = now;
        if self.halted { return; }
        self.seconds += elapsed;
        if self.seconds >= 512 * DAY {
            self.seconds %= 512 * DAY;
            self.carry = true;
        }
    }
    fn registers(&self) -> [u8; 5] {
        let days = self.seconds / DAY;
        [
            (self.seconds % 60) as u8,
            (self.seconds / 60 % 60) as u8,
            (self.seconds / (60 * 60) % 24) as u8 ,
            days as u8,
            (days >> 8) as u8 | (self.halted as u8) << 6 | (self.carry as u8) << 7,
        ]
    }
    pub fn latch(&mut self, val: u8, now: u64) {
        if self.latch_ready && val == 1 {
            self.update(now);
            self.latched = self.registers();
        }
        self.latch_ready = val == 0;
    }
    pub fn read(&self, reg: u8) -> u8 {
        self.latched[(reg - 0x08) as usize]
    }
    pub fn write(&mut self, reg: u8, val: u8, now: u64) {
        self.update(now);
        let [s, m, h, ..] = self.registers().map(u64::from);
        let days = self.seconds / DAY;
        let v = val as u64;

        let (s, m, h, days) = match reg {
            0x08 => (v % 60, m, h, days),
            0x09 => (s, v % 60, h, days),
            0x0A => (s, m, v % 24, days),
            0x0B => (s, m, h, days & 0x100 | v), 
            0x0C => {
                self.halted = val & 0x40 != 0;
                self.carry = val & 0x80 != 0;
                (s, m, h, days & 0xFF | (v & 1) << 8)
            },
            _ => return,
        };
        self.seconds = days * DAY + h * 60 * 60 + m * 60 + s;
    }
    pub fn to_bytes(&self) -> [u8; 48] {
        let mut data = [0; 48];
        let regs = self.registers();
        for i in 0..5 {
            data[i * 4] = regs[i];
            data[20 + i * 4] = self.latched[i];
        }
        data[40..48].copy_from_slice(&self.updated_at.to_le_bytes());
        data
    }
    pub fn load(&mut self, data: &[u8]) {
        let saved_at = u64::from_le_bytes(data[40..48].try_into().unwrap());
        if saved_at == 0 { return; }
        for i in 0..5 {
            self.write(0x08 + i as u8, data[i * 4], self.updated_at);
            self.latched[i] = data[20 + i * 4];
        }
        self.updated_at = saved_at;
    }
}