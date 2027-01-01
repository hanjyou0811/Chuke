// 音の出力先。SDL2やブラウザなど、環境ごとに実装する
pub trait AudioSink {
    fn queue(&mut self, buffer: &[f32]);
}
