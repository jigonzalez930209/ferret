//! The solids that plugins give, read, measured, cut and drawn.
#![no_main]
use ferret_core::scene::{Camera, Cut, Look, MAGIC, Scene, View};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((how, body)) = data.split_first_chunk::<4>() else { return };
    // Half of them have the start they need, so that the rest is looked at too.
    let mut file = Vec::new();
    if how[0] & 1 == 0 {
        file.extend_from_slice(MAGIC);
    }
    file.extend_from_slice(body);
    let Some(scene) = Scene::read(&file) else { return };
    let view = View {
        hidden: (0..scene.parts().len()).map(|i| i % 3 == usize::from(how[1] % 4)).collect(),
        cut: (how[0] & 2 != 0).then_some(Cut {
            axis: usize::from(how[1] % 3),
            at: f32::from(how[2]) / 255.0,
            flip: how[0] & 4 != 0,
        }),
        wires: how[0] & 8 != 0,
    };
    let _ = scene.measure(&view);
    let _ = scene.within(usize::from(how[3]));
    let mut camera = Camera::default();
    camera.drag(f32::from(how[2]) / 64.0, f32::from(how[3]) / 64.0);
    let look = Look {
        width: 40,
        height: 24,
        smooth: 1 + usize::from(how[0] >> 7),
        floor: (how[0] & 16 != 0).then_some([90; 3]),
    };
    assert_eq!(scene.draw(&camera, &look, &view).len(), 40 * 24 * 4);
});
