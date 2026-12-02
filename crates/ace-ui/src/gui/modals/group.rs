//! New favorites group sheet.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::modals::{modal_row, modal_shell};
use crate::gui::root::AceApp;
use crate::gui::state::ModalState;
use crate::gui::theme::Palette;
use crate::i18n::{t, Msg};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, Sizable as _};
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_group_modals(
        &self,
        modal: &ModalState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        Some(match modal {
            ModalState::NewGroup { name } => modal_shell(
                t(Msg::NewFavoritesGroup),
                px(380.),
                p,
                cx,
                modal_row(
                    t(Msg::GroupName),
                    Input::new(name).with_size(CONTROL_SIZE),
                    p,
                ),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("ng-cancel")
                            .outline()
                            .small()
                            .label(t(Msg::Cancel))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("ng-ok")
                            .primary()
                            .small()
                            .label(t(Msg::CreateGroup))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.commit_new_group(cx);
                            })),
                    )
                    .into_any_element(),
            ),
            _ => return None,
        })
    }
}
