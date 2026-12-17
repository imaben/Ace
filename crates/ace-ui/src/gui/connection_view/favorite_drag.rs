//! Drag payloads never contain connection parameters.
use crate::gui::{root::AceApp, theme::Palette};
use ace_core::FavoriteNode;
use gpui_kit::*;
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(super) struct DragConnection(pub Uuid);
#[derive(Clone, Copy)]
pub(super) struct DragGroup(pub Uuid);
pub(super) struct DragLabel(pub String);

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_app(cx);
        div()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(4.))
            .bg(p.selected_bg)
            .text_color(p.text)
            .text_xs()
            .child(self.0.clone())
    }
}

impl AceApp {
    /// Dropping onto a later sibling places the source after it, so the last
    /// position is reachable without a separate end-of-list drop zone.
    pub(super) fn drop_on_sibling(&mut self, source: Uuid, target: Uuid, cx: &mut Context<Self>) {
        if source == target {
            return;
        }
        let parent = self.favorites.parent_of(target);
        let siblings = match parent.and_then(|p| self.favorites.node(p)) {
            Some(FavoriteNode::Group { children, .. }) => children,
            _ => &self.favorites.roots,
        };
        let Some(index) = siblings.iter().position(|n| n.id() == target) else {
            return;
        };
        let down = siblings[..index].iter().any(|n| n.id() == source);
        let before = if down {
            siblings.get(index + 1).map(FavoriteNode::id)
        } else {
            Some(target)
        };
        self.move_saved(source, parent, before, cx);
    }
}
