//! The background side: one thread keeps the lists fresh, one per running container reads its
//! load, one follows the open log. They hand events to the window and wake it up only when
//! something changed, so an idle window stays idle.

use crate::engine::{read_lines, Container, Engine, Image, Load};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// Readings kept per container, one a second.
pub const HISTORY: usize = 90;
/// Log lines kept for the open container.
const LOG_LINES: usize = 5000;

enum Event {
    Found(Engine),
    Lost(String),
    Containers(Vec<Container>),
    Images(Vec<Image>),
    Load(String, Load),
    LoadEnded(String),
    Log(u64, bool, String),
    LogEnded(u64, Option<String>),
    Done(Result<String, String>),
}

/// The last readings of one container.
#[derive(Default)]
pub struct History {
    /// Percent of one core.
    pub cpu: VecDeque<f64>,
    /// Bytes.
    pub memory: VecDeque<f64>,
}

impl History {
    fn push(&mut self, l: Load) {
        for (q, v) in [(&mut self.cpu, l.cpu), (&mut self.memory, l.memory as f64)] {
            if q.len() == HISTORY {
                q.pop_front();
            }
            q.push_back(v);
        }
    }
}

/// The followed log.
#[derive(Default)]
pub struct Log {
    /// Container id.
    pub id: String,
    /// Lines, and whether each came from the error stream.
    pub lines: VecDeque<(bool, String)>,
    /// Why the log stopped, if it did with an error.
    pub error: Option<String>,
}

/// Everything the window draws.
pub struct Hub {
    /// The engine in use.
    pub engine: Option<Engine>,
    /// Why there is none.
    pub problem: Option<String>,
    /// Containers: Compose projects together, then by name.
    pub containers: Vec<Container>,
    /// Images, newest first.
    pub images: Vec<Image>,
    /// Load by container id.
    pub history: HashMap<String, History>,
    /// The open log.
    pub log: Log,
    /// Finished actions that the window has not shown yet.
    pub notices: Vec<Result<String, String>>,
    ctx: egui::Context,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    kick: Sender<()>,
    log_run: Arc<AtomicU64>,
}

impl Hub {
    /// Start looking for an engine.
    pub fn start(ctx: &egui::Context) -> Self {
        let (tx, rx) = channel();
        let (kick, kicked) = channel();
        let out = Out { tx: tx.clone(), ctx: ctx.clone() };
        thread::spawn(move || watch(&out, &kicked));
        Self {
            engine: None,
            problem: None,
            containers: Vec::new(),
            images: Vec::new(),
            history: HashMap::new(),
            log: Log::default(),
            notices: Vec::new(),
            ctx: ctx.clone(),
            tx,
            rx,
            kick,
            log_run: Arc::default(),
        }
    }

    fn out(&self) -> Out {
        Out { tx: self.tx.clone(), ctx: self.ctx.clone() }
    }

    /// Take in what the threads found since the last frame.
    pub fn update(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Event::Found(e) => {
                    self.engine = Some(e);
                    self.problem = None;
                }
                Event::Lost(why) => {
                    self.engine = None;
                    self.problem = Some(why);
                    self.containers.clear();
                    self.images.clear();
                    self.history.clear();
                }
                Event::Containers(list) => {
                    self.containers = list;
                    self.history.retain(|id, _| self.containers.iter().any(|c| c.id == *id && c.is_up()));
                    self.watch_loads();
                }
                Event::Images(list) => self.images = list,
                Event::Load(id, load) => {
                    if let Some(h) = self.history.get_mut(&id) {
                        h.push(load);
                    }
                }
                Event::LoadEnded(id) => drop(self.history.remove(&id)),
                Event::Log(run, err, line) => {
                    if run == self.log_run.load(Ordering::Relaxed) {
                        if self.log.lines.len() == LOG_LINES {
                            self.log.lines.pop_front();
                        }
                        self.log.lines.push_back((err, line));
                    }
                }
                Event::LogEnded(run, error) => {
                    if run == self.log_run.load(Ordering::Relaxed) {
                        self.log.error = error;
                    }
                }
                Event::Done(r) => {
                    self.notices.push(r);
                    self.kick.send(()).ok();
                }
            }
        }
    }

    fn watch_loads(&mut self) {
        let Some(engine) = &self.engine else { return };
        for c in self.containers.iter().filter(|c| c.is_up()) {
            if self.history.contains_key(&c.id) {
                continue;
            }
            self.history.insert(c.id.clone(), History::default());
            let (engine, out, id) = (engine.clone(), self.out(), c.id.clone());
            thread::spawn(move || {
                if let Ok(body) = engine.open("GET", &format!("/containers/{id}/stats?stream=1"), true) {
                    for line in BufReader::new(body).lines().map_while(Result::ok) {
                        let Some(load) = serde_json::from_str::<Value>(&line).ok().and_then(|v| Load::from_json(&v))
                        else {
                            break; // the container stopped
                        };
                        if !out.send(Event::Load(id.clone(), load)) {
                            return;
                        }
                    }
                }
                out.send(Event::LoadEnded(id));
            });
        }
    }

    /// Follow the log of a container. The earlier one stops.
    pub fn follow(&mut self, id: &str) {
        let run = self.log_run.fetch_add(1, Ordering::Relaxed) + 1;
        self.log = Log { id: id.to_owned(), ..Log::default() };
        let Some(engine) = self.engine.clone() else { return };
        let (out, id, current) = (self.out(), id.to_owned(), self.log_run.clone());
        thread::spawn(move || {
            let read = || -> Result<(), String> {
                let tty = engine.get(&format!("/containers/{id}/json"))?["Config"]["Tty"] == true;
                let path = format!("/containers/{id}/logs?follow=1&stdout=1&stderr=1&tail=500");
                read_lines(engine.open("GET", &path, true)?, tty, |err, line| {
                    current.load(Ordering::Relaxed) == run && out.send(Event::Log(run, err, line))
                })
                .map_err(|e| e.to_string())
            };
            let error = read().err();
            out.send(Event::LogEnded(run, error));
        });
    }

    /// Run a request in the background. `done` is what the window says when it worked.
    pub fn act(&self, method: &'static str, path: String, done: String) {
        let Some(engine) = self.engine.clone() else { return };
        let out = self.out();
        thread::spawn(move || {
            out.send(Event::Done(engine.run(method, &path).map(|()| done)));
        });
    }
}

struct Out {
    tx: Sender<Event>,
    ctx: egui::Context,
}

impl Out {
    /// False once the window is gone.
    fn send(&self, e: Event) -> bool {
        let ok = self.tx.send(e).is_ok();
        // several containers report within the same second: draw them together
        self.ctx.request_repaint_after(Duration::from_millis(80));
        ok
    }
}

fn watch(out: &Out, kicked: &Receiver<()>) {
    let wait = |d| !matches!(kicked.recv_timeout(d), Err(RecvTimeoutError::Disconnected));
    let mut told = None;
    loop {
        match Engine::find() {
            Ok(engine) => {
                told = None;
                out.send(Event::Found(engine.clone()));
                if let Err(why) = keep_fresh(&engine, out, &wait) {
                    out.send(Event::Lost(why));
                }
            }
            Err(why) => {
                if told.as_ref() != Some(&why) {
                    told = Some(why.clone());
                    out.send(Event::Lost(why));
                }
            }
        }
        if !wait(Duration::from_secs(2)) {
            return;
        }
    }
}

fn keep_fresh(engine: &Engine, out: &Out, wait: &impl Fn(Duration) -> bool) -> Result<(), String> {
    let (mut containers, mut images) = (None, None);
    loop {
        let list = |v: Value| v.as_array().cloned().unwrap_or_default();
        let mut c: Vec<_> = list(engine.get("/containers/json?all=1")?).iter().map(Container::from_json).collect();
        // Loose containers last, projects by name. Never by state: a row that moves when
        // you stop it puts another container's stop button under your pointer.
        c.sort_by(|a, b| (a.project.is_empty(), &a.project, &a.name).cmp(&(b.project.is_empty(), &b.project, &b.name)));
        if containers.as_ref() != Some(&c) {
            containers = Some(c.clone());
            out.send(Event::Containers(c));
        }
        let mut i: Vec<_> = list(engine.get("/images/json")?).iter().map(Image::from_json).collect();
        i.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| a.tag.cmp(&b.tag)));
        if images.as_ref() != Some(&i) {
            images = Some(i.clone());
            out.send(Event::Images(i));
        }
        if !wait(Duration::from_secs(2)) {
            return Ok(());
        }
    }
}
