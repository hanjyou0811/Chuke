use std::cell::RefCell;
use std::rc::Rc;

use Chuke::{
    audio::AudioSink, bootrom::Bootrom, cartridge::Cartridge, gameboy::GameBoy, joypad::Button,
};
use js_sys::{Function, Uint8Array};
use wasm_bindgen::prelude::*;

struct CallbackAudio {
    callback: Rc<RefCell<Option<Function>>>,
}

impl AudioSink for CallbackAudio {
    fn queue(&mut self, buffer: &[f32]) {
        let binding = self.callback.borrow();
        let Some(callback) = binding.as_ref() else {
            return;
        };
        let array = js_sys::Float32Array::new_with_length(buffer.len() as u32);
        array.copy_from(buffer);
        let _ = callback.call1(&JsValue::NULL, &array.into());
    }
}

#[wasm_bindgen]
pub enum WebButton {
    Down,
    Up,
    Left,
    Right,
    Start,
    Select,
    B,
    A,
}

impl From<WebButton> for Button {
    fn from(value: WebButton) -> Self {
        match value {
            WebButton::Down => Button::Down,
            WebButton::Up => Button::Up,
            WebButton::Left => Button::Left,
            WebButton::Right => Button::Right,
            WebButton::Start => Button::Start,
            WebButton::Select => Button::Select,
            WebButton::B => Button::B,
            WebButton::A => Button::A,
        }
    }
}

#[wasm_bindgen]
pub struct WasmGameBoy {
    gameboy: GameBoy,
    audio_callback: Rc<RefCell<Option<Function>>>,
}

#[wasm_bindgen]
impl WasmGameBoy {
    #[wasm_bindgen(constructor)]
    pub fn new(rom: Uint8Array, save_data: Option<Uint8Array>) -> Result<WasmGameBoy, JsValue> {
        let rom = rom.to_vec().into_boxed_slice();
        let save = save_data.map(|data| data.to_vec()).unwrap_or_default();
        let cartridge = Cartridge::with_save_data(rom, save);
        let audio_callback = Rc::new(RefCell::new(None));
        let audio = Box::new(CallbackAudio {
            callback: audio_callback.clone(),
        });
        Ok(Self {
            gameboy: GameBoy::new(Bootrom::new(), cartridge, audio),
            audio_callback,
        })
    }

    pub fn run_frame(&mut self) {
        self.gameboy.run_frame();
    }

    // canvasに渡せるRGBA形式
    pub fn frame_buffer(&self) -> Uint8Array {
        let rgb = self.gameboy.bus.ppu.pixel_buffer();
        let rgba: Vec<u8> = rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 0xFF]).collect();
        Uint8Array::from(rgba.as_slice())
    }

    pub fn button_down(&mut self, button: WebButton) {
        self.gameboy.button_down(button.into());
    }

    pub fn button_up(&mut self, button: WebButton) {
        self.gameboy.button_up(button.into());
    }

    pub fn set_audio_callback(&mut self, callback: Function) {
        *self.audio_callback.borrow_mut() = Some(callback);
    }

    // 変更がなければ空の配列を返す
    pub fn take_save_data(&mut self) -> Uint8Array {
        let data = self.gameboy.bus.cartridge.take_save_data().unwrap_or_default();
        Uint8Array::from(data.as_slice())
    }

    pub fn title(&self) -> String {
        self.gameboy.bus.cartridge.title()
    }
}
