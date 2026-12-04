use crate::gui::root::AceApp;
use gpui_kit::*;
use std::time::Duration;

pub(crate) fn watch(view: Entity<AceApp>, window: &mut Window, cx: &mut App) {
    view.update(cx, |_, cx| {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let dirty = ace_update::Updater::global().is_some_and(|updater| updater.take_dirty());
                if dirty {
                    this.update(cx, |_, cx| cx.notify()).ok();
                }
            }
        })
        .detach();
    });
}
