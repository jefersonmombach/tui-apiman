//! A fake protocol with an authorization tab. Its executor is an identity provider and an API at
//! the same time. An address with `id.test` is a token call, and each other address is a request.

use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use apiman_core::error::CoreError;
use apiman_core::protocol::{
    BoxFuture, DefaultValue, EntryChoice, ExecutionContext, FieldCondition, FieldDescriptor,
    FieldKind, FieldStore, ProtocolExecutor, ProtocolKind, ProtocolUiDescriptor, TabDescriptor,
    WholeValue,
};
use apiman_core::request::RequestModel;
use apiman_core::response::{ResponseBodyWriter, ResponseModel};
use apiman_engine::oauth2::TokenAction;
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::runner::{CollectionRunner, RunControl};
use apiman_tui::app::token::item;
use apiman_tui::app::{Action, AppState, Effect, Focus, TaskEvent, TaskKind, update};
use apiman_tui::tasks::files::execute_open;

const CODE: &str = "authorization_code";
const CLIENT: &str = "client_credentials";
const OWNER: &str = "resource_owner_password_credentials";
const PLACES: &[&str] = &["body", "header", "query"];

pub const CLIENT_SECRET: &str = "client-secret-1";
pub const PASSWORD: &str = "owner-password-1";

fn field(path: &'static str, label: &'static str, kind: FieldKind) -> FieldDescriptor {
    FieldDescriptor::new(path, label, kind, "text")
}

fn when(
    field: FieldDescriptor,
    payload_path: &'static str,
    values: &'static [&'static str],
) -> FieldDescriptor {
    FieldDescriptor {
        visible_when: Some(FieldCondition {
            payload_path,
            values,
        }),
        ..field
    }
}

fn shown(field: FieldDescriptor, default: &'static str) -> FieldDescriptor {
    FieldDescriptor {
        default: Some(DefaultValue::Shown(default)),
        ..field
    }
}

fn secret(field: FieldDescriptor) -> FieldDescriptor {
    FieldDescriptor {
        secret: true,
        ..field
    }
}

/// The authorization tab. Each label is the name of the field, so a test can find its row.
pub fn auth_tab() -> TabDescriptor {
    let flow = |field, flows| when(field, "auth.flow", flows);
    let all: &[&str] = &[CLIENT, CODE, OWNER];
    let choice = |path, label, options| field(path, label, FieldKind::Choice { options });
    let text = |path, label| field(path, label, FieldKind::Text);
    let fields = vec![
        FieldDescriptor {
            clear_path: Some("auth"),
            whole_value: Some(WholeValue {
                option: "inherit",
                path: "auth",
            }),
            ..choice("auth.type", "Type", &["basic", "oauth2", "inherit"])
        },
        when(text("auth.username", "Name"), "auth.type", &["basic"]),
        FieldDescriptor {
            default: Some(DefaultValue::Written(CLIENT)),
            ..when(
                choice("auth.flow", "Flow", &[CLIENT, CODE, OWNER]),
                "auth.type",
                &["oauth2"],
            )
        },
        flow(text("auth.authorizationUrl", "Sign-in URL"), &[CODE]),
        flow(text("auth.accessTokenUrl", "Token URL"), all),
        flow(text("auth.credentials.clientId", "Client"), all),
        secret(flow(text("auth.credentials.clientSecret", "Secret"), all)),
        shown(
            flow(
                choice(
                    "auth.credentials.placement",
                    "Client place",
                    &["basic_auth_header", "body"],
                ),
                all,
            ),
            "basic_auth_header",
        ),
        flow(text("auth.resourceOwner.username", "Owner"), &[OWNER]),
        secret(flow(
            text("auth.resourceOwner.password", "Password"),
            &[OWNER],
        )),
        flow(text("auth.scope", "Wanted"), all),
        FieldDescriptor {
            excludes: Some("auth.tokenConfig.placement.query"),
            ..shown(
                flow(text("auth.tokenConfig.placement.header", "Header"), all),
                "Authorization",
            )
        },
        FieldDescriptor {
            excludes: Some("auth.tokenConfig.placement.query"),
            store: FieldStore::TokenPrefix,
            ..shown(
                flow(text("auth.tokenConfig.prefix", "Prefix"), all),
                "Bearer",
            )
        },
        FieldDescriptor {
            excludes: Some("auth.tokenConfig.placement.header"),
            ..flow(text("auth.tokenConfig.placement.query", "Query"), all)
        },
        shown(
            flow(
                field(
                    "auth.settings.autoRefreshToken",
                    "Auto refresh",
                    FieldKind::Toggle,
                ),
                all,
            ),
            "true",
        ),
        FieldDescriptor {
            entry_choice: Some(EntryChoice {
                key: "placement",
                options: PLACES,
            }),
            entry_toggle: false,
            credential_names: true,
            ..flow(
                field(
                    "auth.additionalParameters.accessTokenRequest",
                    "Extra",
                    FieldKind::KeyValueList,
                ),
                all,
            )
        },
    ];
    TabDescriptor {
        id: "auth",
        label_key: "Access",
        fields,
        authorization: true,
    }
}

struct Descriptor {
    tabs: Vec<TabDescriptor>,
    defaults: Vec<TabDescriptor>,
}

impl ProtocolUiDescriptor for Descriptor {
    fn kind(&self) -> ProtocolKind {
        ProtocolKind::HTTP
    }

    fn label_key(&self) -> &'static str {
        "Fake"
    }

    fn tabs(&self) -> &[TabDescriptor] {
        &self.tabs
    }

    fn defaults_tabs(&self) -> &[TabDescriptor] {
        &self.defaults
    }
}

/// One scripted answer.
#[derive(Clone, Debug)]
pub enum Answer {
    Body(u32, String),
    /// The server never answers.
    Hang,
}

/// The scripts and the records of the fake server.
#[derive(Default)]
pub struct Identity {
    answers: Mutex<VecDeque<Answer>>,
    api: Mutex<VecDeque<u32>>,
    calls: Mutex<Vec<RequestModel>>,
    requests: Mutex<Vec<RequestModel>>,
}

impl Identity {
    /// Sets the answer of the next token call that has none. Without one, the answer is a new token.
    pub fn answer(&self, status: u32, body: &str) {
        let answer = Answer::Body(status, body.to_owned());
        self.answers.lock().unwrap().push_back(answer);
    }

    pub fn hang(&self) {
        self.answers.lock().unwrap().push_back(Answer::Hang);
    }

    /// Sets the status of the next request of the API.
    pub fn status(&self, status: u32) {
        self.api.lock().unwrap().push_back(status);
    }

    /// The number of token calls.
    pub fn calls(&self) -> usize {
        self.calls.lock().unwrap().len()
    }

    /// The value of a body field of a token call.
    pub fn sent(&self, call: usize, name: &str) -> Option<String> {
        let calls = self.calls.lock().unwrap();
        let fields = calls.get(call)?.payload.get_path(&["body", "data"])?;
        fields.as_sequence()?.iter().find_map(|field| {
            (field.get("name")?.as_str() == Some(name))
                .then(|| field.get("value")?.as_str().map(str::to_owned))?
        })
    }

    /// The name and the password of the client in the header of a token call.
    pub fn client(&self, call: usize) -> Option<(String, String)> {
        let calls = self.calls.lock().unwrap();
        let auth = calls.get(call)?.payload.get("auth")?;
        let text = |key: &str| auth.get(key)?.as_str().map(str::to_owned);
        Some((text("username")?, text("password")?))
    }

    /// The place, the name, and the value of the token of each request of the API.
    pub fn tokens(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap();
        let text = |request: &RequestModel, key: &str| {
            let value = request.payload.get_path(&["auth", key])?;
            value.as_str().map(str::to_owned)
        };
        let token = |request| {
            let parts = ["placement", "key", "value"].map(|key| text(request, key));
            let [Some(place), Some(name), Some(value)] = parts else {
                return "none".to_owned();
            };
            format!("{place} {name}: {value}")
        };
        requests.iter().map(token).collect()
    }
}

/// The body of an answer with a token.
pub fn token_body(number: usize, seconds: u64) -> String {
    format!(
        r#"{{"access_token":"access-token-{number}","token_type":"Bearer","expires_in":{seconds},"refresh_token":"refresh-token-{number}","scope":"read"}}"#
    )
}

struct Executor(Arc<Identity>);

impl ProtocolExecutor for Executor {
    fn kind(&self) -> ProtocolKind {
        ProtocolKind::HTTP
    }

    fn execute<'a>(
        &'a self,
        request: &'a RequestModel,
        context: &'a ExecutionContext,
    ) -> BoxFuture<'a, Result<ResponseModel, CoreError>> {
        Box::pin(async move {
            let url = request.payload.get("url").and_then(|url| url.as_str());
            let (status, body) = if url.unwrap_or_default().contains("id.test") {
                let number = {
                    let mut calls = self.0.calls.lock().unwrap();
                    calls.push(request.clone());
                    calls.len()
                };
                let answer = self.0.answers.lock().unwrap().pop_front();
                match answer {
                    None => (200, token_body(number, 3600)),
                    Some(Answer::Body(status, body)) => (status, body),
                    Some(Answer::Hang) => std::future::pending().await,
                }
            } else {
                self.0.requests.lock().unwrap().push(request.clone());
                let status = self.0.api.lock().unwrap().pop_front();
                (status.unwrap_or(200), "the answer".to_owned())
            };
            let mut writer =
                ResponseBodyWriter::new(context.ram_limit, context.temp_dir.as_deref())
                    .with_body_limit(context.body_limit);
            writer.write_chunk(body.as_bytes())?;
            let elapsed = Duration::from_millis(1);
            Ok(ResponseModel::new(
                status,
                Vec::new(),
                elapsed,
                writer.finish()?,
            ))
        })
    }
}

/// A registry with the fake protocol, and the scripts of its server.
pub fn registry() -> (ExecutorRegistry, Arc<Identity>) {
    let identity = Arc::new(Identity::default());
    let main = TabDescriptor {
        id: "main",
        label_key: "Main",
        fields: vec![field("url", "Address", FieldKind::Text)],
        authorization: false,
    };
    let descriptor = Descriptor {
        tabs: vec![main, auth_tab()],
        defaults: vec![auth_tab()],
    };
    let mut registry = ExecutorRegistry::new();
    registry
        .register_with_descriptor(
            Arc::new(Executor(Arc::clone(&identity))),
            Arc::new(descriptor),
        )
        .unwrap();
    (registry, identity)
}

/// An OAuth 2.0 section with this grant type, for the level of the key `auth`. The secrets come
/// from variables, and `more` adds lines to the section.
pub fn section(indent: usize, flow: &str, more: &[&str]) -> String {
    let mut lines = vec![
        "auth:".to_owned(),
        "  type: oauth2".to_owned(),
        format!("  flow: {flow}"),
        "  accessTokenUrl: https://id.test/token".to_owned(),
        "  credentials:".to_owned(),
        "    clientId: app".to_owned(),
        "    clientSecret: \"{{process.env.client}}\"".to_owned(),
    ];
    match flow {
        CODE => lines.push("  authorizationUrl: https://id.test/authorize".to_owned()),
        OWNER => lines.extend([
            "  resourceOwner:".to_owned(),
            "    username: owner".to_owned(),
            "    password: \"{{process.env.password}}\"".to_owned(),
        ]),
        _ => {}
    }
    lines.extend(more.iter().map(|line| format!("  {line}")));
    let pad = " ".repeat(indent);
    lines
        .iter()
        .map(|line| format!("{pad}{line}\n"))
        .collect::<String>()
}

/// A request with this authorization text in its section.
pub fn request(name: &str, auth: &str) -> String {
    format!(
        "info:\n  name: {name}\n  type: http\n\nhttp:\n  method: GET\n  url: https://api.test/{name}\n{auth}"
    )
}

/// A collection with the files, and the two secrets in its `.env` file.
pub fn collection(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write("opencollection.yml", "info:\n  name: Sample\n");
    write(
        ".env",
        &format!("client={CLIENT_SECRET}\npassword={PASSWORD}\n"),
    );
    for (name, text) in files {
        write(name, text);
    }
    dir
}

/// The state of a workspace for the directory, and the scripts of its server.
pub fn state(dir: &Path) -> (AppState, Arc<Identity>) {
    let mut state = super::places::scanned(dir);
    let (registry, identity) = registry();
    state.registry = Arc::new(registry);
    (state, identity)
}

/// Opens an item on its authorization tab with the jobs of the runtime, and finds its
/// authorization. `token` also gets a token.
pub fn open(state: &mut AppState, action: Action, token: bool) {
    let effects = update(state, action).effects;
    let [Effect::Open(job)] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    send(state, TaskKind::Open, job.generation, execute_open(job));
    state.focus = Focus::Editor;
    let item = item(state).unwrap();
    if item.document.request().is_some() {
        update(state, Action::TabMove(1));
    }
    let runner = CollectionRunner::new(Arc::clone(&state.registry));
    let options = state.run_options();
    if token {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let control = RunControl::default();
        let action = runner.token_action(
            item.item().unwrap(),
            TokenAction::Get,
            &options,
            &control,
            &state.session,
        );
        runtime.block_on(action).unwrap();
    }
    let view = runner.authorization(item.item().unwrap(), &options, &state.session);
    let view = Ok(view.unwrap());
    let path = item.path.clone();
    let generation = state.begin_task(TaskKind::Authorization);
    let event = TaskEvent::Authorization { path, view };
    send(state, TaskKind::Authorization, generation, event);
    state.token.stale = false;
}

fn send(state: &mut AppState, kind: TaskKind, generation: u64, event: TaskEvent) {
    update(
        state,
        Action::Task {
            kind,
            generation,
            event,
        },
    );
}
