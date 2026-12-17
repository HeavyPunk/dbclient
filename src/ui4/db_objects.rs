use std::{sync::Arc, time::Duration};

use iocraft::{
    component,
    components::{BorderStyle, View},
    element,
    hooks::{UseFuture, UseState, UseTerminalEvents},
    AnyElement, Color, Hooks, KeyCode, KeyEvent, KeyEventKind, Props, TerminalEvent,
};
use tokio::sync::Mutex;

use crate::{
    core::proto::{
        self,
        common::{self, db_object::Specification},
    },
    ui4::{
        app_state::{AppState, Page, QueryResultCmd, Widget},
        file_tree::{FileTree, FileTreeNode},
    },
};

#[derive(Default, Props)]
pub struct DbObjectsProps {
    pub objects_client: Option<Arc<dyn proto::objects::ObjectsService + Send + Sync>>,
    pub cmd_pipe: Option<tokio::sync::mpsc::Sender<QueryResultCmd>>,
    pub state: Arc<Mutex<AppState>>,
}

fn name<T>(descriptor: Option<&T>, get_name: impl FnOnce(&T) -> &str) -> String {
    descriptor.map(get_name).unwrap_or("<unnamed>").to_string()
}

fn collection_node(
    name: &str,
    children: Vec<FileTreeNode<common::DbObjectDescriptor>>,
) -> Option<FileTreeNode<common::DbObjectDescriptor>> {
    (!children.is_empty()).then(|| FileTreeNode::new(format!("▸ {name}"), children))
}

fn specification_node(
    specification: Specification,
    state: Arc<Mutex<AppState>>,
    cmd_pipe: tokio::sync::mpsc::Sender<QueryResultCmd>,
) -> FileTreeNode<common::DbObjectDescriptor> {
    match specification {
        Specification::Redis(proto::redis::RedisObject { keys }) => FileTreeNode::new(
            "Redis keys",
            keys.into_iter()
                .map(|key| {
                    let mut node = FileTreeNode::new(
                        format!("{}", name(key.descriptor.as_ref(), |d| &d.key)),
                        vec![],
                    );
                    if let Some(descriptor) = key.descriptor {
                        let state = state.clone();
                        let cmd_pipe = cmd_pipe.clone();
                        node = node.with_context(common::DbObjectDescriptor {
                            descriptor: Some(common::db_object_descriptor::Descriptor::Redis(
                                descriptor,
                            )),
                        })
                        .on_enter(move |ctx| {
                            {
                                let desc = ctx.descriptor;
                                let mut state =
                                    tokio::task::block_in_place(|| state.blocking_lock());
                                state.selected_object = Some(desc);
                            }
                            if let Err(e) = tokio::task::block_in_place(|| {
                                cmd_pipe.blocking_send(
                                    super::app_state::QueryResultCmd::ListAllItemsFromObject,
                                )
                            }) {
                                log::warn!(target: "db_object", "Error on list all items from object {e}");
                            }
                        });
                    }
                    node
                })
                .collect(),
        ),
        Specification::Postgres(postgres) => match postgres.object {
            Some(proto::postgresql::postgres_object::Object::Database(database)) => {
                let mut node = FileTreeNode::new(
                    format!("⛁ {}", name(database.descriptor.as_ref(), |d| &d.name)),
                    database
                        .schemas
                        .into_iter()
                        .map(|schema| {
                            specification_node(
                                Specification::Postgres(proto::postgresql::PostgresObject {
                                    object: Some(
                                        proto::postgresql::postgres_object::Object::Schema(schema),
                                    ),
                                }),
                                state.clone(),
                                cmd_pipe.clone(),
                            )
                        })
                        .collect(),
                );
                if let Some(descriptor) = database.descriptor {
                    node = node.with_context(common::DbObjectDescriptor {
                        descriptor: Some(common::db_object_descriptor::Descriptor::Postgres(
                            proto::postgresql::PostgresObjectDescriptor {
                                descriptor: Some(
                                    proto::postgresql::postgres_object_descriptor::Descriptor::Database(descriptor),
                                ),
                            },
                        )),
                    });
                }
                node
            }
            Some(proto::postgresql::postgres_object::Object::Schema(schema)) => {
                let schema_descriptor = schema.descriptor.clone();
                let tables = schema
                    .tables
                    .into_iter()
                    .map(|table| {
                        specification_node(
                            Specification::Postgres(proto::postgresql::PostgresObject {
                                object: Some(proto::postgresql::postgres_object::Object::Table(
                                    table,
                                )),
                            }),
                            state.clone(),
                            cmd_pipe.clone(),
                        )
                    })
                    .collect();
                let views = schema
                    .views
                    .into_iter()
                    .map(|view| FileTreeNode::new(format!("◉ {}", view.name), vec![]))
                    .collect();
                let materialized_views = schema
                    .materialized_views
                    .into_iter()
                    .map(|view| FileTreeNode::new(format!("◉ {}", view.name), vec![]))
                    .collect();
                let functions = schema
                    .functions
                    .into_iter()
                    .map(|function| FileTreeNode::new(format!("ƒ {}", function.name), vec![]))
                    .collect();

                let children = [
                    collection_node("Tables", tables),
                    collection_node("Views", views),
                    collection_node("Materialized views", materialized_views),
                    collection_node("Functions", functions),
                ]
                .into_iter()
                .flatten()
                .collect();

                let mut node = FileTreeNode::new(
                    format!(" {}", name(schema.descriptor.as_ref(), |d| &d.name)),
                    children,
                );
                if let Some(descriptor) = schema_descriptor {
                    node = node.with_context(common::DbObjectDescriptor {
                        descriptor: Some(common::db_object_descriptor::Descriptor::Postgres(
                            proto::postgresql::PostgresObjectDescriptor {
                                descriptor: Some(
                                    proto::postgresql::postgres_object_descriptor::Descriptor::Schema(descriptor),
                                ),
                            },
                        )),
                    });
                }
                node
            }
            Some(proto::postgresql::postgres_object::Object::Table(table)) => {
                let table_descriptor = table.descriptor.clone();
                let columns = table
                    .columns
                    .into_iter()
                    .map(|column| FileTreeNode::new(format!("│ {}", column.name), vec![]))
                    .collect();
                let constraints = table
                    .constrains
                    .into_iter()
                    .map(|constraint| FileTreeNode::new(format!("⚿ {}", constraint.name), vec![]))
                    .collect();
                let indexes = table
                    .indexes
                    .into_iter()
                    .map(|index| FileTreeNode::new(format!("⌕ {}", index.name), vec![]))
                    .collect();

                let children = [
                    collection_node("Columns", columns),
                    collection_node("Constraints", constraints),
                    collection_node("Indexes", indexes),
                ]
                .into_iter()
                .flatten()
                .collect();

                let mut node = FileTreeNode::new(
                    format!("▤ {}", name(table.descriptor.as_ref(), |d| &d.name)),
                    children,
                );
                if let Some(descriptor) = table_descriptor {
                    node = node
                        .with_context(common::DbObjectDescriptor {
                            descriptor: Some(common::db_object_descriptor::Descriptor::Postgres(
                                proto::postgresql::PostgresObjectDescriptor {
                                    descriptor: Some(
                                        proto::postgresql::postgres_object_descriptor::Descriptor::Table(descriptor),
                                    ),
                                },
                            )),
                        })
                        .on_enter(move |ctx| {
                            {
                                let desc = ctx.descriptor;
                                let mut state =
                                    tokio::task::block_in_place(|| state.blocking_lock());
                                state.selected_object = Some(desc);
                            }
                            if let Err(e) = tokio::task::block_in_place(|| {
                                cmd_pipe.blocking_send(
                                    super::app_state::QueryResultCmd::ListAllItemsFromObject,
                                )
                            }) {
                                log::warn!(target: "db_object", "Error on list all items from object {e}");
                            }
                        });
                }
                node
            }
            None => FileTreeNode::new("PostgreSQL: <unspecified>", vec![]),
        },
    }
}

fn object_node(
    object: common::DbObject,
    state: Arc<Mutex<AppState>>,
    cmd_pipe: tokio::sync::mpsc::Sender<QueryResultCmd>,
) -> Option<FileTreeNode<common::DbObjectDescriptor>> {
    object
        .specification
        .map(|spec| specification_node(spec, state, cmd_pipe))
}

#[component]
pub fn DbObjects(props: &DbObjectsProps, mut hooks: Hooks) -> impl Into<AnyElement<'static>> {
    let objects = hooks.use_state(Vec::<common::DbObject>::new);
    let selected_path = hooks.use_state(|| Arc::new(Mutex::new(None::<Vec<String>>)));
    let state = props.state.clone();
    let has_focus = hooks.use_state(|| false);

    let focus_state = props.state.clone();
    let mut focus = has_focus;
    hooks.use_future(async move {
        loop {
            let is_focused = focus_state.lock().await.focus_widget == Widget::DbObjects;
            if focus.get() != is_focused {
                focus.set(is_focused);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });

    if let Some(client) = props.objects_client.clone() {
        let mut objects = objects.clone();
        hooks.use_future(async move {
            let Some(connection) = state.lock().await.selected_connection.clone() else {
                return;
            };
            match client
                .get_objects_of_connection(proto::objects::GetObjectsOfConnectionRequest {
                    connection: Some(connection),
                })
                .await
            {
                Ok(response) => objects.set(response.objects),
                Err(e) => {
                    log::error!(target: "db_object", "Error on getting objects of connection: {e}")
                }
            }
        });
    }

    let Some(cmd_pipe) = props.cmd_pipe.as_ref() else {
        return element! {
            View
        };
    };

    let nodes: Vec<FileTreeNode<common::DbObjectDescriptor>> = objects
        .read()
        .iter()
        .cloned()
        .filter_map(|obj| object_node(obj, props.state.clone(), cmd_pipe.clone()))
        .collect();

    let state = props.state.clone();
    hooks.use_local_terminal_events(move |event| {
        let TerminalEvent::Key(KeyEvent { code, kind, .. }) = event else {
            return;
        };
        if kind == KeyEventKind::Release {
            return;
        }
        let mut state = tokio::task::block_in_place(|| state.blocking_lock());
        if state.focus_widget != Widget::DbObjects {
            return;
        }

        match code {
            KeyCode::Char('l') => {
                state.focus_widget = Widget::QueryResult;
            }
            KeyCode::Esc => {
                state.selected_page = Page::ConnectionsList;
            }
            _ => {}
        };
    });

    element! {
        View(width: 100pct, height: 100pct, border_style: BorderStyle::Round, border_color: if focus.get() { Color::Yellow } else { Color::Cyan }) {
            FileTree::<common::DbObjectDescriptor>(
                nodes: nodes,
                selected_path: selected_path.read().clone(),
                has_focus: has_focus.get(),
            )
        }
    }
}
