//! Helpers shared by the `ctl_*` control tests.

use ccl::prelude::*;

pub(crate) fn mouse(app: &mut App, id: ComponentId, msg: fn(MouseArgs) -> Message, x: i32, y: i32) {
    app.dispatch(
        id,
        msg(MouseArgs {
            button: MouseButton::Left,
            shift: ShiftState::empty(),
            x,
            y,
        }),
    );
}
