//! Export, import, and favorites plist sheets.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::loading::loading_inline;
use crate::gui::modals::{modal_row, modal_shell};
use crate::gui::root::AceApp;
use crate::gui::state::ModalState;
use crate::gui::theme::Palette;
use crate::i18n::{t, tf, Msg};
use ace_io::ExportFormat;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_io_modals(
        &self,
        modal: &ModalState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        Some(match modal {
            ModalState::Export {
                source_label,
                result,
                path,
                format,
                gzip,
                status,
                ..
            } => {
                let fmt_val = *format;
                let gz = *gzip;
                let row_count = result.rows.len();
                modal_shell(
                    tf(
                        Msg::ExportTitle,
                        &[("source", source_label), ("count", &row_count.to_string())],
                    ),
                    px(490.),
                    p,
                    cx,
                    v_flex()
                        .gap(px(10.))
                        .child(modal_row(
                            t(Msg::Format),
                            h_flex().gap(px(4.)).children(
                                [
                                    (ExportFormat::Sql, "SQL"),
                                    (ExportFormat::Csv, "CSV"),
                                    (ExportFormat::Json, "JSON"),
                                    (ExportFormat::Xml, "XML"),
                                    (ExportFormat::Html, "HTML"),
                                ]
                                .into_iter()
                                .map(|(f, lbl)| {
                                    Button::new(SharedString::from(format!("exp-fmt-{lbl}")))
                                        .outline()
                                        .xsmall()
                                        .toggled(fmt_val == f)
                                        .label(lbl)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.set_export_format(f, window, cx);
                                        }))
                                }),
                            ),
                            p,
                        ))
                        .child(modal_row(
                            t(Msg::OutputPath),
                            Input::new(path).with_size(CONTROL_SIZE),
                            p,
                        ))
                        .child(
                            div().pl(px(108.)).child(
                                Checkbox::new("exp-gz")
                                    .with_size(CONTROL_SIZE)
                                    .label(t(Msg::CompressWithGzip))
                                    .checked(gz)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        if let Some(ModalState::Export { gzip, .. }) =
                                            this.modal.as_mut()
                                        {
                                            *gzip = *checked;
                                        }
                                        cx.notify();
                                    })),
                            ),
                        )
                        .when_some(status.clone(), |el, msg| {
                            el.child(
                                div()
                                    .pl(px(108.))
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .child(msg),
                            )
                        })
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("exp-close")
                                .outline()
                                .small()
                                .label(t(Msg::Close))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .child(
                            Button::new("exp-run")
                                .primary()
                                .small()
                                .label(t(Msg::Export))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit_export(window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }

            ModalState::ImportSql {
                path,
                running,
                status,
            } => modal_shell(
                t(Msg::ImportSqlFile),
                px(470.),
                p,
                cx,
                v_flex()
                    .gap(px(8.))
                    .child(modal_row(
                        t(Msg::SqlFilePath),
                        Input::new(path).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .when(*running, |el| {
                        el.child(
                            div()
                                .pl(px(108.))
                                .child(loading_inline(t(Msg::ImportingSqlFile), p)),
                        )
                    })
                    .when_some(status.clone(), |el, msg| {
                        el.child(
                            div()
                                .pl(px(108.))
                                .text_xs()
                                .text_color(p.text_secondary)
                                .child(msg),
                        )
                    })
                    .into_any_element(),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("imp-close")
                            .outline()
                            .small()
                            .label(t(Msg::Close))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("imp-run")
                            .primary()
                            .small()
                            .loading(*running)
                            .label(t(Msg::Import))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.commit_import_sql(window, cx);
                            })),
                    )
                    .into_any_element(),
            ),

            ModalState::FavoritesPlist { path, status } => modal_shell(
                t(Msg::SequelAceFavoritesPlist),
                px(480.),
                p,
                cx,
                v_flex()
                    .gap(px(8.))
                    .child(modal_row(
                        t(Msg::PlistPath),
                        Input::new(path).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .when_some(status.clone(), |el, msg| {
                        el.child(
                            div()
                                .pl(px(108.))
                                .text_xs()
                                .text_color(p.text_secondary)
                                .child(msg),
                        )
                    })
                    .into_any_element(),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("pl-close")
                            .outline()
                            .small()
                            .label(t(Msg::Close))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("pl-export")
                            .outline()
                            .small()
                            .label(t(Msg::ExportPlist))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.commit_export_plist(cx);
                            })),
                    )
                    .child(
                        Button::new("pl-import")
                            .primary()
                            .small()
                            .label(t(Msg::ImportPlist))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.commit_import_plist(cx);
                            })),
                    )
                    .into_any_element(),
            ),
            _ => return None,
        })
    }
}
