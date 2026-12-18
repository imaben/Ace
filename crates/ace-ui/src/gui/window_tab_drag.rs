//! Connection tab dragging for the Windows desktop.

use crate::gui::query_stash::registered_instances;
use crate::gui::root::{AceApp, bind_draft_inputs};
use crate::gui::theme::Palette;
use crate::gui::window_tabs::active_index_after_close;
use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::ScreenToClient,
    UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetCursorPos, WindowFromPoint},
};

pub(crate) struct TabDropTarget {
    window: AnyWindowHandle,
    hwnd: HWND,
    area: Rc<Cell<(Bounds<Pixels>, f32)>>,
    tabs: Rc<RefCell<Vec<(Uuid, Bounds<Pixels>)>>>,
}

impl TabDropTarget {
    pub(crate) fn new(window: &Window) -> Self {
        let hwnd = match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get() as HWND,
            _ => std::ptr::null_mut(),
        };
        Self {
            window: window.window_handle(),
            hwnd,
            area: Rc::new(Cell::new((Bounds::default(), 1.))),
            tabs: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub(crate) fn tab_hit_area(&self, tab: Uuid) -> impl IntoElement + use<> {
        let tabs = self.tabs.clone();
        canvas(
            move |bounds, _, _| tabs.borrow_mut().push((tab, bounds)),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    pub(crate) fn hit_area(&self) -> impl IntoElement + use<> {
        let area = self.area.clone();
        let tabs = self.tabs.clone();
        canvas(
            move |bounds, window, _| {
                area.set((bounds, window.scale_factor()));
                tabs.borrow_mut().clear();
            },
            |_, _, window, _| {
                // Win32 captures the mouse in the source window until button-up.
                window.on_mouse_event(|_: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() && current_drag(window, cx).is_some() {
                        let target = match drop_at_cursor(window, cx) {
                            TabDrop::Place(target, placement) => Some((target, placement)),
                            _ => None,
                        };
                        set_hovered_target(target, cx);
                    }
                });
                window.on_mouse_event(|event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        if let Some(drag) = current_drag(window, cx) {
                            let drop = if cx.has_active_drag() {
                                drop_at_cursor(window, cx)
                            } else {
                                TabDrop::Cancel
                            };
                            clear_drag(cx);
                            match drop {
                                TabDrop::Place(target, placement) => {
                                    cx.defer(move |cx| match placement {
                                        TabPlacement::Merge => {
                                            if let Some(target) = target.upgrade() {
                                                move_tab(drag, target, false, cx);
                                            }
                                        }
                                        TabPlacement::Before(before) => {
                                            reorder_tab(drag, Some(before), cx)
                                        }
                                        TabPlacement::End => reorder_tab(drag, None, cx),
                                    })
                                }
                                TabDrop::Detach => cx.defer(move |cx| detach_tab(drag, cx)),
                                TabDrop::Cancel => {}
                            }
                        }
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }
}

#[derive(Clone)]
struct TabDrag {
    tab_id: Uuid,
    source_window: AnyWindowHandle,
    source: WeakEntity<AceApp>,
}

enum TabDrop {
    Place(WeakEntity<AceApp>, TabPlacement),
    Detach,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TabPlacement {
    Merge,
    Before(Uuid),
    End,
}

#[derive(Default)]
struct TabDragState {
    drag: Option<TabDrag>,
    hovered: Option<(WeakEntity<AceApp>, TabPlacement)>,
}

impl Global for TabDragState {}

fn current_drag(window: &Window, cx: &App) -> Option<TabDrag> {
    let drag = cx.try_global::<TabDragState>()?.drag.as_ref()?;
    (drag.source_window == window.window_handle()).then(|| drag.clone())
}

pub(crate) fn start_drag(
    tab_id: Uuid,
    title: SharedString,
    source: WeakEntity<AceApp>,
    window: &Window,
    cx: &mut App,
) -> Entity<impl Render> {
    clear_drag(cx);
    cx.set_global(TabDragState {
        drag: Some(TabDrag {
            tab_id,
            source_window: window.window_handle(),
            source,
        }),
        hovered: None,
    });
    cx.new(|_| DragPreview(title))
}

pub(crate) fn cancel_drag(window: &mut Window, cx: &mut App) -> bool {
    if current_drag(window, cx).is_none() || !cx.stop_active_drag(window) {
        return false;
    }
    clear_drag(cx);
    true
}

fn clear_drag(cx: &mut App) {
    if cx.try_global::<TabDragState>().is_some() {
        set_hovered_target(None, cx);
        cx.global_mut::<TabDragState>().drag = None;
    }
}

pub(crate) fn hovered_placement(app: &Entity<AceApp>, cx: &App) -> Option<TabPlacement> {
    if !cx.has_active_drag() {
        return None;
    }
    let (target, placement) = cx.try_global::<TabDragState>()?.hovered.as_ref()?;
    (target.entity_id() == app.entity_id()).then_some(*placement)
}

fn set_hovered_target(target: Option<(WeakEntity<AceApp>, TabPlacement)>, cx: &mut App) {
    let state = cx.global_mut::<TabDragState>();
    if state.hovered == target {
        return;
    }
    let previous = std::mem::replace(&mut state.hovered, target.clone());
    for (view, _) in previous.into_iter().chain(target) {
        let _ = view.update(cx, |_, cx| cx.notify());
    }
}

fn drop_at_cursor(source: &Window, cx: &App) -> TabDrop {
    let mut cursor = POINT { x: 0, y: 0 };
    // Win32 uses physical screen coordinates here, so hit-test the topmost window
    // before converting into its client coordinates at that window's DPI.
    let hwnd = unsafe {
        if GetCursorPos(&mut cursor) == 0 {
            return TabDrop::Cancel;
        }
        GetAncestor(WindowFromPoint(cursor), GA_ROOT)
    };
    for view in registered_instances() {
        let Some(entity) = view.upgrade() else {
            continue;
        };
        let app = entity.read(cx);
        let target = &app.tab_drop_target;
        if hwnd.is_null() || target.hwnd != hwnd {
            continue;
        }
        if app.modal.is_some() {
            return TabDrop::Cancel;
        }
        if unsafe { ScreenToClient(hwnd, &mut cursor) } == 0 {
            return TabDrop::Cancel;
        }
        let (bounds, scale) = target.area.get();
        let position = point(px(cursor.x as f32 / scale), px(cursor.y as f32 / scale));
        if !bounds.contains(&position) {
            return TabDrop::Cancel;
        }
        if target.window != source.window_handle() {
            return TabDrop::Place(view, TabPlacement::Merge);
        }
        if app.tabs.len() <= 1 {
            return TabDrop::Cancel;
        }
        let placement = target
            .tabs
            .borrow()
            .iter()
            .find(|(_, tab)| position.x < tab.origin.x + tab.size.width / 2.)
            .map_or(TabPlacement::End, |(tab, _)| TabPlacement::Before(*tab));
        return TabDrop::Place(view, placement);
    }
    TabDrop::Detach
}

fn reorder_tab(drag: TabDrag, before: Option<Uuid>, cx: &mut App) {
    let _ = drag.source.update(cx, |source, cx| {
        let Some(from) = movable_tab_index(source, drag.tab_id, false) else {
            return;
        };
        let mut to = source.tabs.len();
        if let Some(before) = before {
            let Some(index) = source.tabs.iter().position(|tab| tab.id == before) else {
                return;
            };
            to = index;
        }
        if to > from {
            to -= 1;
        }
        if from == to {
            return;
        }
        let active_id = source.active_tab().id;
        let tab = source.tabs.remove(from);
        source.tabs.insert(to, tab);
        if let Some(index) = source.tabs.iter().position(|tab| tab.id == active_id) {
            source.active_tab = index;
        }
        cx.notify();
    });
}

fn movable_tab_index(source: &AceApp, tab_id: Uuid, detach: bool) -> Option<usize> {
    if source.modal.is_some() || (detach && source.tabs.len() <= 1) {
        return None;
    }
    source
        .tabs
        .iter()
        .position(|tab| tab.id == tab_id && tab.can_move_between_windows())
}

fn detach_tab(drag: TabDrag, cx: &mut App) {
    let Some(source) = drag.source.upgrade() else {
        return;
    };
    if movable_tab_index(source.read(cx), drag.tab_id, true).is_none() {
        return;
    }
    let task = crate::gui::root::open_empty_workspace_window(cx);
    cx.spawn(async move |cx| {
        let target = match task.await {
            Ok((_, target)) => target,
            Err(err) => {
                tracing::error!("Failed to open Ace window: {err:?}");
                return;
            }
        };
        cx.update(|cx| {
            let target_window = target.read(cx).tab_drop_target.window;
            if !move_tab(drag, target, true, cx) {
                let _ = target_window.update(cx, |_, window, _| window.remove_window());
            }
        });
    })
    .detach();
}

fn move_tab(drag: TabDrag, target: Entity<AceApp>, detach: bool, cx: &mut App) -> bool {
    let target_window = target.read(cx).tab_drop_target.window;
    target_window
        .update(cx, |_, window, cx| {
            target.update(cx, |target, cx| {
                if target.modal.is_some() {
                    return false;
                }
                let Ok(Some(mut tab)) = drag.source_window.update(cx, |_, window, cx| {
                    drag.source
                        .update(cx, |source, cx| {
                            let idx = movable_tab_index(source, drag.tab_id, detach)?;
                            let next =
                                active_index_after_close(source.tabs.len(), source.active_tab, idx);
                            let tab = source.tabs.remove(idx);
                            if let Some(next) = next {
                                source.active_tab = next;
                                window.focus(&source.focus_handle, cx);
                                cx.notify();
                            } else {
                                window.remove_window();
                            }
                            Some(tab)
                        })
                        .ok()
                        .flatten()
                }) else {
                    return false;
                };

                bind_draft_inputs(&mut tab.draft, window, cx);
                if let Some(session) = &mut tab.session {
                    AceApp::move_workspace_session(tab.id, session, window, cx);
                    target.save_session_query_draft(session, cx);
                }
                if detach {
                    target.tabs[0] = tab;
                } else {
                    target.tabs.push(tab);
                }
                target.active_tab = target.tabs.len() - 1;
                window.activate_window();
                window.focus(&target.focus_handle, cx);
                cx.notify();
                true
            })
        })
        .unwrap_or(false)
}

struct DragPreview(SharedString);

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_app(cx);
        div()
            .bg(p.toolbar_bg)
            .border_1()
            .border_color(p.accent)
            .rounded(px(6.))
            .px(px(9.))
            .py(px(4.))
            .text_size(px(11.))
            .text_color(p.text)
            .child(self.0.clone())
    }
}
