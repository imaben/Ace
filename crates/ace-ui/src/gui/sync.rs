use super::{
    modals::modal_shell,
    root::AceApp,
    runtime::{default_export_dir, registry, tokio_rt},
    state::{ModalState, WorkspaceSession},
    theme::Palette,
};
use crate::i18n::{current_locale, Locale};
use ace_core::{AceError, AceResult, ConnectionInfo, EngineKind};
use ace_driver::{CancelToken, ObjectKind};
use ace_sync::{Endpoint, Mode, Pair, Plan};
use gpui_kit::base::Selectable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Sizable as _};
use gpui_kit::*;
use uuid::Uuid;

fn tr(zh: &'static str, en: &'static str) -> &'static str {
    if current_locale() == Locale::ChineseSimplified {
        zh
    } else {
        en
    }
}

#[derive(Clone)]
struct Site {
    info: ConnectionInfo,
    schema: String,
    label: String,
    id: Uuid,
}

impl Site {
    fn from(s: &WorkspaceSession) -> Self {
        // Reuse the live tunnel address, but never share the editor's transaction.
        let mut info = s.raw_conn.info().clone();
        if info.engine != EngineKind::Sqlite && !s.current_db.is_empty() {
            info.database = Some(s.current_db.clone());
        }
        let schema = s.object_schema().to_owned();
        let label = if info.engine == EngineKind::Sqlite {
            format!(
                "{} · {}",
                s.info.name,
                info.database.as_deref().unwrap_or("")
            )
        } else {
            format!(
                "{} · {}:{} / {}{}",
                s.info.name,
                s.info.host,
                s.info.port,
                s.current_db,
                if info.engine.is_postgres_family() {
                    format!(" / {schema}")
                } else {
                    String::new()
                }
            )
        };
        Self {
            info,
            schema,
            label,
            id: s.conn.id(),
        }
    }
    async fn open(self) -> AceResult<Endpoint> {
        if self.info.engine == EngineKind::Sqlite {
            let path = self.info.database.as_deref().unwrap_or("");
            if !std::path::Path::new(path).is_file() {
                return Err(AceError::msg("Select an existing SQLite file"));
            }
        }
        Ok(Endpoint {
            conn: registry().open(&self.info).await?,
            schema: self.schema,
        })
    }
}

pub struct SyncState {
    source: Site,
    targets: Vec<Site>,
    target: Option<usize>,
    tables: Vec<(String, bool)>,
    mode: Mode,
    combined: bool,
    plan: Option<Plan>,
    status: String,
    confirm: bool,
    pub(super) running: Option<CancelToken>,
}
impl Drop for SyncState {
    fn drop(&mut self) {
        if let Some(c) = &self.running {
            c.cancel();
        }
    }
}
impl SyncState {
    fn reset(&mut self) {
        self.plan = None;
        self.confirm = false;
        self.status.clear();
    }
}

impl AceApp {
    pub(super) fn open_sync(
        &mut self,
        table: Option<String>,
        mode: Mode,
        combined: bool,
        cx: &mut Context<Self>,
    ) {
        if self.modal.is_some() {
            return;
        }
        let Some(s) = &self.active_tab().session else {
            return;
        };
        let source = Site::from(s);
        let targets = self
            .tabs
            .iter()
            .filter_map(|tab| tab.session.as_ref())
            .filter(|x| x.conn.id() != source.id && x.info.engine == s.info.engine)
            .map(Site::from)
            .collect();
        let tables = s
            .objects
            .iter()
            .filter(|o| o.kind == ObjectKind::Table)
            .map(|o| (o.name.clone(), table.as_ref() == Some(&o.name)))
            .collect();
        self.modal = Some(ModalState::Sync(Box::new(SyncState {
            source,
            targets,
            tables,
            target: None,
            mode,
            combined,
            plan: None,
            status: String::new(),
            confirm: false,
            running: None,
        })));
        cx.notify();
    }

    fn start_sync(&mut self, apply: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ModalState::Sync(s)) = &mut self.modal else {
            return;
        };
        if s.running.is_some() {
            return;
        }
        let Some(target) = s.target.and_then(|i| s.targets.get(i)).cloned() else {
            return;
        };
        let source = s.source.clone();
        let names: Vec<_> = s
            .tables
            .iter()
            .filter(|(_, b)| *b)
            .map(|(n, _)| n.clone())
            .collect();
        if names.is_empty() {
            return;
        }
        if apply && !s.confirm {
            s.confirm = true;
            cx.notify();
            return;
        }
        let plan = s.plan.take();
        if apply && plan.is_none() {
            return;
        }
        let mode = s.mode;
        let combined = s.combined;
        let cancel = CancelToken::new();
        s.running = Some(cancel.clone());
        s.confirm = false;
        s.status = tr("正在连接…", "Connecting…").into();
        let id = target.id;
        cx.notify();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = tokio_rt().spawn(async move {
            let report = |msg| {
                let _ = tx.send(msg);
            };
            let pair = if let Some(plan) = plan {
                let pair = plan.pair();
                if apply {
                    plan.apply(&cancel, report).await?;
                }
                pair
            } else {
                Pair::new(source.open().await?, target.open().await?).await?
            };
            let mut next = pair.compare(&names, mode, &cancel, report).await?;
            if combined
                && mode == Mode::Structure
                && !next.pending()
                && next.tables().iter().all(|t| t.blocked.is_none())
            {
                next = pair.compare(&names, Mode::Insert, &cancel, report).await?;
            }
            let objects = if apply {
                pair.target_objects().await.ok()
            } else {
                None
            };
            Ok::<_, AceError>((next, objects))
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Some(line) = rx.recv().await {
                this.update_in(cx, |app, _, cx| {
                    if let Some(ModalState::Sync(s)) = &mut app.modal {
                        s.status = line;
                        cx.notify();
                    }
                })
                .ok();
            }
            let result = task
                .await
                .unwrap_or_else(|e| Err(AceError::msg(e.to_string())));
            this.update_in(cx, |app, _, cx| {
                let Some(ModalState::Sync(s)) = &mut app.modal else {
                    return;
                };
                s.running = None;
                match result {
                    Ok((plan, objects)) => {
                        s.status = if plan.mode() != mode {
                            tr("结构阶段结束，请核对数据差异", "Review the data comparison")
                        } else if apply {
                            tr(
                                "已重新比较，见剩余差异",
                                "Rechecked · remaining differences below",
                            )
                        } else {
                            tr("比较完成，尚未写入", "Compared · no writes")
                        }
                        .into();
                        s.mode = plan.mode();
                        s.plan = Some(plan);
                        if let Some(objects) = objects {
                            if let Some(dst) = app
                                .tabs
                                .iter_mut()
                                .filter_map(|t| t.session.as_mut())
                                .find(|x| x.conn.id() == id)
                            {
                                dst.schema_catalog.set_objects(
                                    dst.current_db.clone(),
                                    dst.current_schema.clone(),
                                    &objects,
                                );
                                dst.objects = objects;
                            }
                        }
                    }
                    Err(e) => {
                        s.status = format!(
                            "{} · {e}",
                            if apply {
                                tr(
                                    "已停止，可能部分生效，请重新比较",
                                    "Stopped · recheck partial results",
                                )
                            } else {
                                tr("比较停止", "Comparison stopped")
                            }
                        )
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save_ddl(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ModalState::Sync(s)) = &self.modal else {
            return;
        };
        let Some(plan) = &s.plan else { return };
        let sql = plan.sql();
        let pick = cx.prompt_for_new_path(&default_export_dir(), Some("sync.sql"));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = pick.await else {
                return;
            };
            let result = tokio_rt()
                .spawn(async move { tokio::fs::write(path, sql).await })
                .await;
            this.update_in(cx, |app, _, cx| {
                if let Some(ModalState::Sync(s)) = &mut app.modal {
                    s.status = match result {
                        Ok(Ok(())) => tr("SQL 已导出", "SQL exported").into(),
                        Ok(Err(e)) => e.to_string(),
                        Err(e) => e.to_string(),
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn render_sync(
        &self,
        modal: &ModalState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ModalState::Sync(s) = modal else {
            return None;
        };
        let busy = s.running.is_some();
        let count = s.tables.iter().filter(|(_, v)| *v).count();
        let mut destinations = v_flex().gap_1();
        if s.targets.is_empty() {
            destinations = destinations.child(tr(
                "请先在同一窗口的新标签中打开同类型的目标数据库。",
                "Open the target database in another tab of this window first.",
            ));
        }
        for (i, site) in s.targets.iter().enumerate() {
            destinations = destinations.child(
                Button::new(("sync-target", i))
                    .small()
                    .outline()
                    .disabled(busy)
                    .selected(s.target == Some(i))
                    .label(site.label.clone())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(ModalState::Sync(s)) = &mut app.modal {
                            s.target = Some(i);
                            s.reset();
                            cx.notify();
                        }
                    })),
            );
        }
        let mut modes = h_flex().gap_1();
        for (i, (m, combined, label)) in [
            (Mode::Structure, false, tr("表结构", "Structure")),
            (Mode::Structure, true, tr("结构 → 数据", "Structure → Data")),
            (Mode::Insert, false, tr("数据 · 仅补缺", "Insert missing")),
            (
                Mode::Merge,
                false,
                tr("数据 · 补缺并更新", "Insert and update"),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            modes = modes.child(
                Button::new(("sync-mode", i))
                    .small()
                    .outline()
                    .selected(s.mode == m && (m != Mode::Structure || combined == s.combined))
                    .label(label)
                    .disabled(busy)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(ModalState::Sync(s)) = &mut app.modal {
                            s.mode = m;
                            s.combined = combined;
                            s.reset();
                            cx.notify();
                        }
                    })),
            );
        }
        let mut tables = v_flex().gap_1();
        for (i, (name, yes)) in s.tables.iter().enumerate() {
            tables = tables.child(
                Button::new(("sync-table", i))
                    .ghost()
                    .small()
                    .selected(*yes)
                    .disabled(busy)
                    .label(format!("{} {name}", if *yes { "☑" } else { "☐" }))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(ModalState::Sync(s)) = &mut app.modal {
                            s.tables[i].1 = !s.tables[i].1;
                            s.reset();
                            cx.notify();
                        }
                    })),
            );
        }
        let mut preview = v_flex().gap_2().text_sm();
        if !s.status.is_empty() {
            preview = preview.child(div().text_color(p.accent).child(s.status.clone()));
        }
        if let Some(plan) = &s.plan {
            for (table, t) in plan.tables().iter().enumerate() {
                let mut part = v_flex()
                    .rounded_md()
                    .p_2()
                    .bg(p.surface_subtle)
                    .gap_1()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t.name.clone()),
                    );
                if let Some(reason) = &t.blocked {
                    part = part.child(
                        div()
                            .text_color(p.danger)
                            .child(format!("{} · {reason}", tr("跳过", "Skipped"))),
                    );
                } else if let Some(c) = &t.counts {
                    part = part
                        .child(format!(
                            "{} {}  ·  {} {}  ·  {} {}  ·  {} {}",
                            tr("新增", "Insert"),
                            c.insert,
                            if s.mode == Mode::Merge {
                                tr("更新", "Update")
                            } else {
                                tr("不同但保留", "Different, keep")
                            },
                            c.update,
                            tr("目标独有", "Target only"),
                            c.keep,
                            tr("相同", "Equal"),
                            c.equal
                        ))
                        .child(
                            div()
                                .text_color(p.text_secondary)
                                .child(c.examples.join("  ")),
                        );
                    for sql in c
                        .insert_sql
                        .iter()
                        .chain(c.update_sql.iter().filter(|_| s.mode == Mode::Merge))
                    {
                        part = part.child(
                            div()
                                .text_xs()
                                .text_color(p.accent)
                                .child(format!("{} · {sql}", tr("SQL 示例", "SQL example"))),
                        );
                    }
                } else if t.ddl.is_empty() && t.notes.is_empty() {
                    part = part.child(tr("未发现差异", "No differences detected"));
                }
                for (index, line) in t.ddl.iter().enumerate() {
                    let selected = t.selected(index);
                    part = part.child(
                        div()
                            .id(SharedString::from(format!("sync-ddl-{table}-{index}")))
                            .cursor_pointer()
                            .text_color(if selected { p.accent } else { p.text_secondary })
                            .child(format!("{} {line};", if selected { "☑" } else { "☐" }))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(ModalState::Sync(s)) = &mut app.modal {
                                    if let Some(plan) = &mut s.plan {
                                        plan.toggle(table, index);
                                        s.confirm = false;
                                        cx.notify();
                                    }
                                }
                            })),
                    );
                }
                for line in &t.notes {
                    part = part.child(div().text_color(p.warning).child(line.clone()));
                }
                preview = preview.child(part);
            }
        } else if !busy {
            preview=preview.child(tr("选择目标和表后开始比较。仅同步同名表，目标独有的行和列会保留。","Select a target and tables. Only matching names are used. Target-only rows and columns are retained."));
        }
        let left = v_flex()
            .w(px(190.))
            .h_full()
            .gap_1()
            .child(
                Button::new("sync-all")
                    .small()
                    .outline()
                    .disabled(busy)
                    .label(format!(
                        "{} ({}/{})",
                        tr("全选 / 清空", "All / None"),
                        count,
                        s.tables.len()
                    ))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(ModalState::Sync(s)) = &mut app.modal {
                            let all = count != s.tables.len();
                            for (_, v) in &mut s.tables {
                                *v = all;
                            }
                            s.reset();
                            cx.notify();
                        }
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(tables),
            );
        let mut body = v_flex()
            .gap_2()
            .text_sm()
            .text_color(p.text)
            .child(format!(
                "{} · {} · {}",
                tr("源", "Source"),
                s.source.info.engine.display_name(),
                s.source.label
            ))
            .child(
                div()
                    .text_color(p.text_secondary)
                    .child(tr("选择写入目标", "Select write target")),
            )
            .child(
                div()
                    .h(px(if s.targets.len() > 1 { 65. } else { 34. }))
                    .overflow_y_scrollbar()
                    .child(destinations),
            )
            .child(modes)
            .child(
                h_flex().h(px(258.)).gap_3().child(left).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .overflow_y_scrollbar()
                        .child(preview),
                ),
            );
        if s.confirm {
            let target = &s.targets[s.target?].label;
            body = body.child(
                div()
                    .text_color(p.danger)
                    .child(format!("{} {target}", tr("确认写入 →", "Confirm writes →"))),
            );
        }
        body=body.child(div().text_xs().text_color(p.text_secondary).child(if s.mode==Mode::Structure {
            tr("仅执行预览中的 SQL。结构变更可能锁表且无法整体撤销，请先备份。","Only previewed SQL runs. DDL may lock tables and commit separately. Back up first.")
        }else{
            tr("仅支持单列整数主键。每表独立提交，停止不会撤销已提交的表。","Single integer primary keys only. Stopping retains already committed tables.")
        }));
        let mut footer = h_flex().w_full().justify_end().gap_2();
        if busy {
            footer = footer.child(
                Button::new("sync-stop")
                    .outline()
                    .small()
                    .label(if s.running.as_ref()?.is_cancelled() {
                        tr("正在停止…", "Stopping…")
                    } else {
                        tr("停止", "Stop")
                    })
                    .on_click(cx.listener(|app, _, _, cx| app.close_modal(cx))),
            );
        } else {
            if s.plan.as_ref().is_some_and(|p| !p.sql().is_empty()) {
                footer = footer.child(
                    Button::new("sync-export")
                        .small()
                        .outline()
                        .label(tr("导出 SQL", "Export SQL"))
                        .on_click(cx.listener(|app, _, w, cx| app.save_ddl(w, cx))),
                );
            }
            footer = footer
                .child(
                    Button::new("sync-compare")
                        .small()
                        .outline()
                        .label(tr("比较", "Compare"))
                        .disabled(s.target.is_none() || count == 0)
                        .on_click(cx.listener(|app, _, w, cx| app.start_sync(false, w, cx))),
                )
                .child(
                    Button::new("sync-apply")
                        .small()
                        .primary()
                        .disabled(!s.plan.as_ref().is_some_and(Plan::pending))
                        .label(if s.confirm {
                            tr("确认写入", "Confirm writes")
                        } else {
                            tr("执行同步", "Apply")
                        })
                        .on_click(cx.listener(|app, _, w, cx| app.start_sync(true, w, cx))),
                );
        }
        Some(modal_shell(
            tr("数据库同步", "Database sync"),
            px(840.),
            p,
            cx,
            body.into_any_element(),
            footer.into_any_element(),
        ))
    }
}
