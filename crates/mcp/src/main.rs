//! Stdio MCP server for Nudge. Each agent session runs its own copy, and every
//! copy writes the same SQLite file the app watches.

use jiff::{Timestamp, ZonedDateTime};
use nudge_core::{Author, Edit, NewTask, Reminder, StepId, Store, Task, TaskId, Title, View};
use rmcp::{
    Json, Peer, RoleServer, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{Implementation, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

const INSTRUCTIONS: &str = "Nudge is the user's personal task list on this Mac. \
Add a task when the user asks to be reminded of something, or when you finish work that \
needs them to act later. Give remind_at to get a macOS notification at that time. \
Keep titles short and start them with a verb. Break bigger jobs into steps the user can tick off.";

const WHEN_HELP: &str = "When to notify, in the user's local time. Accepts 'in 30m', \
'in 2 hours', '3pm', '15:30', 'tomorrow', 'tomorrow 9am', 'fri 2pm', 'tonight', \
'2026-12-24T09:00', or an RFC 3339 timestamp. A bare clock time such as '3pm' means its next occurrence. A day with a time such as 'today 3pm' is kept as written and fires at once if already past.";

#[derive(Clone)]
struct Nudge {
    store: Arc<Mutex<Store>>,
    tool_router: ToolRouter<Self>,
}

#[derive(Deserialize, JsonSchema)]
struct AddTask {
    /// Short, starts with a verb. "Review the Odoo PR".
    title: String,
    /// Optional detail: links, context, the command to run.
    notes: Option<String>,
    #[schemars(description = WHEN_HELP)]
    remind_at: Option<String>,
    /// Optional checklist, in order. Each one short and starting with a verb.
    steps: Option<Vec<String>>,
}

#[derive(Deserialize, JsonSchema)]
struct ListTasks {
    /// Return finished tasks instead of open ones.
    #[serde(default)]
    done: bool,
}

#[derive(Deserialize, JsonSchema)]
struct UpdateTask {
    id: i64,
    title: Option<String>,
    notes: Option<String>,
    /// Reschedule or snooze. Same formats as add_task. Use "none" to clear.
    remind_at: Option<String>,
    /// Steps to append to the task's checklist.
    add_steps: Option<Vec<String>>,
}

#[derive(Deserialize, JsonSchema)]
struct TaskRef {
    id: i64,
}

#[derive(Deserialize, JsonSchema)]
struct StepRef {
    /// A step id from the task's steps list.
    id: i64,
}

#[derive(Serialize, JsonSchema)]
struct TaskOut {
    id: i64,
    title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    notes: String,
    /// RFC 3339 in the user's time zone.
    #[serde(skip_serializing_if = "Option::is_none")]
    remind_at: Option<String>,
    /// "pending", "fired" or "none".
    reminder: &'static str,
    done: bool,
    created_by: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    steps: Vec<StepOut>,
}

#[derive(Serialize, JsonSchema)]
struct StepOut {
    id: i64,
    title: String,
    done: bool,
}

#[derive(Serialize, JsonSchema)]
struct TaskList {
    tasks: Vec<TaskOut>,
}

impl From<Task> for TaskOut {
    fn from(task: Task) -> Self {
        let tz = jiff::tz::TimeZone::system();
        let (reminder, at) = match task.reminder {
            Reminder::None => ("none", None),
            Reminder::Pending(at) => ("pending", Some(at)),
            Reminder::Fired(at) => ("fired", Some(at)),
        };
        TaskOut {
            id: task.id.0,
            title: task.title.as_str().to_owned(),
            notes: task.notes,
            remind_at: at.map(|at| {
                at.to_zoned_datetime(tz.clone())
                    .strftime("%Y-%m-%dT%H:%M:%S%:z")
                    .to_string()
            }),
            reminder,
            done: task.done_at.is_some(),
            created_by: match task.author {
                Author::You => "you".to_owned(),
                Author::Agent(name) => name,
            },
            steps: task
                .steps
                .into_iter()
                .map(|step| StepOut {
                    id: step.id.0,
                    title: step.title.as_str().to_owned(),
                    done: step.done,
                })
                .collect(),
        }
    }
}

fn parse_remind_at(raw: &str) -> Result<Option<Timestamp>, String> {
    if raw.trim().eq_ignore_ascii_case("none") {
        return Ok(None);
    }
    nudge_core::parse_when(raw, &ZonedDateTime::now())
        .map(|at| Some(at.timestamp()))
        .ok_or_else(|| format!("could not read remind_at {raw:?}. {WHEN_HELP}"))
}

fn parse_steps(raw: Option<Vec<String>>) -> Result<Vec<Title>, String> {
    raw.unwrap_or_default()
        .iter()
        .map(|step| Title::parse(step).map_err(|_| "steps cannot be empty".to_owned()))
        .collect()
}

fn agent_name(peer: &Peer<RoleServer>) -> String {
    peer.peer_info()
        .map(|info| {
            info.client_info
                .title
                .clone()
                .unwrap_or_else(|| info.client_info.name.clone())
        })
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "agent".to_owned())
}

#[tool_router]
impl Nudge {
    fn new(store: Store) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
            tool_router: Self::tool_router(),
        }
    }

    fn with_store<T>(
        &self,
        f: impl FnOnce(&Store) -> Result<T, nudge_core::Error>,
    ) -> Result<T, String> {
        let store = self
            .store
            .lock()
            .map_err(|_| "store lock poisoned".to_owned())?;
        f(&store).map_err(|e| e.to_string())
    }

    #[tool(description = "Add a task to the user's list, optionally with a reminder notification.")]
    async fn add_task(
        &self,
        peer: Peer<RoleServer>,
        Parameters(args): Parameters<AddTask>,
    ) -> Result<Json<TaskOut>, String> {
        let title = Title::parse(&args.title).map_err(|e| e.to_string())?;
        let remind_at = args
            .remind_at
            .as_deref()
            .map(parse_remind_at)
            .transpose()?
            .flatten();
        let new = NewTask {
            title,
            notes: args.notes.unwrap_or_default(),
            remind_at,
            author: Author::Agent(agent_name(&peer)),
            steps: parse_steps(args.steps)?,
        };
        self.with_store(|s| s.add(new)).map(|t| Json(t.into()))
    }

    #[tool(
        description = "List the user's open tasks, soonest reminder first. Set done=true for finished ones."
    )]
    async fn list_tasks(
        &self,
        Parameters(args): Parameters<ListTasks>,
    ) -> Result<Json<TaskList>, String> {
        let view = if args.done { View::Done } else { View::Open };
        let tasks = self.with_store(|s| s.list(view))?;
        Ok(Json(TaskList {
            tasks: tasks.into_iter().map(Into::into).collect(),
        }))
    }

    #[tool(
        description = "Change a task's title, notes or reminder time, or append steps. Use it to snooze."
    )]
    async fn update_task(
        &self,
        Parameters(args): Parameters<UpdateTask>,
    ) -> Result<Json<TaskOut>, String> {
        let edit = Edit {
            title: args
                .title
                .as_deref()
                .map(Title::parse)
                .transpose()
                .map_err(|e| e.to_string())?,
            notes: args.notes,
            reminder: args.remind_at.as_deref().map(parse_remind_at).transpose()?,
        };
        let steps = parse_steps(args.add_steps)?;
        let id = TaskId(args.id);
        self.with_store(|s| {
            if s.edit(id, edit)?.is_none() {
                return Ok(None);
            }
            for step in steps {
                s.add_step(id, step)?;
            }
            s.get(id)
        })?
        .map(|t| Json(t.into()))
        .ok_or_else(|| format!("no task with id {id}"))
    }

    #[tool(description = "Mark a task as done.")]
    async fn complete_task(
        &self,
        Parameters(args): Parameters<TaskRef>,
    ) -> Result<Json<TaskOut>, String> {
        let id = TaskId(args.id);
        self.with_store(|s| s.set_done(id, true))?
            .map(|t| Json(t.into()))
            .ok_or_else(|| format!("no task with id {id}"))
    }

    #[tool(description = "Tick off one step of a task. Returns the whole task.")]
    async fn complete_step(
        &self,
        Parameters(args): Parameters<StepRef>,
    ) -> Result<Json<TaskOut>, String> {
        let id = StepId(args.id);
        self.with_store(|s| match s.set_step_done(id, true)? {
            Some(step) => s.get(step.task),
            None => Ok(None),
        })?
        .map(|t| Json(t.into()))
        .ok_or_else(|| format!("no step with id {id}"))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Nudge {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("nudge", env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let store = Store::open_default()?;
    let service = Nudge::new(store).serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}
