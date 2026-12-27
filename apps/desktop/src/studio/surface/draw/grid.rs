//! A constant-size dot on a variable-pitch grid. Rounding only the texture
//! resolution keeps the tile phase continuous while zooming around the cursor.
use super::*;
use paida_ui::tokens::drama;

const MIN_STEP: usize = 10;
const STEPS: usize = 31;

fn tile(step: usize, dark: bool) -> Pixels {
    let side = step * 2;
    let mut rgba = vec![0; side * side * 4];
    let [_, r, g, b] = drama::DOT.resolve(dark).to_be_bytes();
    for y in step - 1..=step {
        for x in step - 1..=step {
            let at = (y * side + x) * 4;
            rgba[at..at + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    Pixels::from_rgba(side as u32, side as u32, rgba)
}

thread_local! {
    static TILES: [[std::cell::OnceCell<Pixels>; STEPS]; 2] = const {
        [const { [const { std::cell::OnceCell::new() }; STEPS] }; 2]
    };
}

pub(super) fn draw(page: El, rect: [f32; 4]) -> El {
    let dark = paida_ui::appearance::dark();
    let step = (rect[2].round() as usize).clamp(MIN_STEP, MIN_STEP + STEPS - 1);
    TILES.with(|tiles| {
        let dots = tiles[usize::from(dark)][step - MIN_STEP].get_or_init(|| tile(step, dark));
        page.pixels_wrap(dots, rect, PixelsWrap::Repeat)
    })
}
