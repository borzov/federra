use super::*;

// Four light modules on each side keep the code readable against the surrounding UI.
pub(super) fn qr_view(width: u32, modules: Vec<u8>) -> impl IntoElement {
    let edge = width as usize;
    let unit = (296 / (edge + 8)) as f32;
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            window.paint_quad(fill(bounds, rgb(0xffffff)));
            for (i, dark) in modules.iter().enumerate() {
                if *dark == 0 {
                    continue;
                }
                let x = px((i % edge + 4) as f32 * unit);
                let y = px((i / edge + 4) as f32 * unit);
                let tile = Bounds::new(bounds.origin + point(x, y), size(px(unit), px(unit)));
                window.paint_quad(fill(tile, rgb(0x000000)));
            }
        },
    )
    .size(px((edge + 8) as f32 * unit))
    .flex_shrink_0()
}
