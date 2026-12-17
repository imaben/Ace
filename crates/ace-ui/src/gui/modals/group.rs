//! Connection management dialogs.
use crate::gui::design::CONTROL_SIZE;
use crate::gui::favorites::NameAction;
use crate::gui::modals::{modal_row, modal_shell};
use crate::gui::root::AceApp;
use crate::gui::state::ModalState;
use crate::gui::theme::Palette;
use crate::i18n::{t, tf, Msg};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_group_modals(
        &self,
        modal: &ModalState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let footer = h_flex().w_full().justify_end().gap(px(8.)).child(
            Button::new("fav-cancel")
                .outline()
                .small()
                .label(t(Msg::Cancel))
                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
        );
        Some(match modal {
            ModalState::FavoriteName {
                name,
                action,
                invalid,
            } => {
                let title = match action {
                    NameAction::Group(..) => Msg::NewFavoritesGroup,
                    NameAction::Rename(_) => Msg::Rename,
                    NameAction::Copy(_) => Msg::DuplicateSelectedFavorite,
                    NameAction::SaveAs => Msg::FavSaveAs,
                };
                modal_shell(
                    t(title),
                    px(410.),
                    p,
                    cx,
                    v_flex()
                        .gap(px(6.))
                        .child(modal_row(
                            t(Msg::Name),
                            Input::new(name).with_size(CONTROL_SIZE),
                            p,
                        ))
                        .when(*invalid, |el| {
                            el.child(
                                div()
                                    .text_xs()
                                    .text_color(p.danger)
                                    .child(t(Msg::FavInvalid)),
                            )
                        })
                        .into_any_element(),
                    footer
                        .child(
                            Button::new("fav-ok")
                                .primary()
                                .small()
                                .label(t(Msg::Save))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.finish_name(window, cx)),
                                ),
                        )
                        .into_any_element(),
                )
            }
            ModalState::FavoriteSwitch(action) => {
                let action = *action;
                modal_shell(
                    t(Msg::FavUnsaved),
                    px(450.),
                    p,
                    cx,
                    div()
                        .text_sm()
                        .child(t(Msg::FavUnsavedBody))
                        .into_any_element(),
                    footer
                        .child(
                            Button::new("fav-discard")
                                .outline()
                                .small()
                                .label(t(Msg::FavDiscard))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.modal = None;
                                    this.run_saved_action(action, w, cx);
                                })),
                        )
                        .child(
                            Button::new("fav-save-next")
                                .primary()
                                .small()
                                .label(t(Msg::Save))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.modal = None;
                                    if this.save_connection(None, w, cx) {
                                        this.run_saved_action(action, w, cx);
                                    }
                                })),
                        )
                        .into_any_element(),
                )
            }
            ModalState::DeleteGroup { id, destroy } => {
                let (id, destroy) = (*id, *destroy);
                let node = self.favorites.node(id)?;
                let count = node.connection_count().to_string();
                modal_shell(
                    tf(Msg::FavDeleteGroup, &[("name", node.name())]),
                    px(470.),
                    p,
                    cx,
                    v_flex()
                        .gap(px(10.))
                        .text_sm()
                        .when(!destroy, |el| {
                            el.child(tf(Msg::FavKeep, &[("count", &count)]))
                        })
                        .child(
                            Checkbox::new("destroy-group")
                                .checked(destroy)
                                .label(tf(Msg::FavDestroy, &[("count", &count)]))
                                .on_click(cx.listener(move |this, checked, _, cx| {
                                    this.modal = Some(ModalState::DeleteGroup {
                                        id,
                                        destroy: *checked,
                                    });
                                    cx.notify();
                                })),
                        )
                        .into_any_element(),
                    footer
                        .child(
                            Button::new("fav-delete")
                                .danger()
                                .small()
                                .label(t(Msg::Delete))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.remove_saved_node(id, destroy, w, cx)
                                })),
                        )
                        .into_any_element(),
                )
            }
            _ => return None,
        })
    }
}
