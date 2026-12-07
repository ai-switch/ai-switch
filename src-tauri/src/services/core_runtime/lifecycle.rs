use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use tokio::task::JoinHandle;

pub type CoreFuture = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

pub struct NamedTask {
    pub name: &'static str,
    pub future: CoreFuture,
}

pub struct CoreStartPlan {
    pub producers: Vec<NamedTask>,
    pub writer: Option<NamedTask>,
    pub close_log_input: Option<Box<dyn FnOnce() + Send + 'static>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorePhase {
    New,
    Starting,
    Running,
    Stopping,
    ProducersStopped,
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleError {
    pub phase: &'static str,
    pub task: Option<String>,
    pub message: String,
}

struct RuntimeTask {
    name: &'static str,
    handle: Option<JoinHandle<()>>,
}

pub struct CoreRuntime {
    phase: CorePhase,
    producers: Vec<RuntimeTask>,
    writer: Option<RuntimeTask>,
    close_log_input: Option<Box<dyn FnOnce() + Send + 'static>>,
    log_input_closed: bool,
    errors: Vec<LifecycleError>,
    shutdown_result: Option<Result<(), LifecycleError>>,
}

impl CoreRuntime {
    pub fn new() -> Self {
        Self {
            phase: CorePhase::New,
            producers: Vec::new(),
            writer: None,
            close_log_input: None,
            log_input_closed: false,
            errors: Vec::new(),
            shutdown_result: None,
        }
    }

    pub fn phase(&self) -> CorePhase {
        self.phase
    }

    pub fn start(
        &mut self,
        mut plan: CoreStartPlan,
        handle: &tokio::runtime::Handle,
    ) -> Result<(), LifecycleError> {
        if self.phase != CorePhase::New {
            return Err(LifecycleError {
                phase: "start",
                task: None,
                message: format!("runtime cannot start from phase {:?}", self.phase),
            });
        }

        let mut names = HashSet::new();
        let mut duplicate = None;
        for name in plan
            .producers
            .iter()
            .map(|task| task.name)
            .chain(plan.writer.as_ref().map(|task| task.name))
        {
            if !names.insert(name) {
                duplicate = Some(name);
                break;
            }
        }
        let has_writer = plan.writer.is_some();
        let has_close = plan.close_log_input.is_some();
        if duplicate.is_some() || has_writer != has_close {
            if let Some(close) = plan.close_log_input.take() {
                close();
            }
            return Err(LifecycleError {
                phase: "start",
                task: duplicate.map(str::to_string),
                message: if let Some(name) = duplicate {
                    format!("duplicate task name: {name}")
                } else {
                    "writer and close_log_input must be provided together".to_string()
                },
            });
        }

        self.phase = CorePhase::Starting;
        self.close_log_input = plan.close_log_input.take();
        if let Some(writer) = plan.writer.take() {
            self.writer = Some(RuntimeTask {
                name: writer.name,
                handle: Some(handle.spawn(writer.future)),
            });
        }
        self.producers = plan
            .producers
            .into_iter()
            .map(|producer| RuntimeTask {
                name: producer.name,
                handle: Some(handle.spawn(producer.future)),
            })
            .collect();
        self.phase = CorePhase::Running;
        Ok(())
    }

    pub fn begin_shutdown(&mut self) {
        match self.phase {
            CorePhase::Starting | CorePhase::Running => self.phase = CorePhase::Stopping,
            CorePhase::New | CorePhase::Stopping | CorePhase::ProducersStopped | CorePhase::Closed => {}
        }
        for task in &self.producers {
            if let Some(handle) = task.handle.as_ref() {
                handle.abort();
            }
        }
    }

    pub async fn join_producers(&mut self) -> Result<(), LifecycleError> {
        if self.phase == CorePhase::New {
            return Ok(());
        }
        if self.phase == CorePhase::Closed || self.phase == CorePhase::ProducersStopped {
            return self.aggregate_error();
        }
        self.begin_shutdown();
        for task in &mut self.producers {
            let Some(handle) = task.handle.as_mut() else {
                continue;
            };
            let result = (&mut *handle).await;
            task.handle = None;
            if let Err(error) = result {
                if !error.is_cancelled() {
                    self.errors.push(LifecycleError {
                        phase: "producers",
                        task: Some(task.name.to_string()),
                        message: error.to_string(),
                    });
                }
            }
        }
        self.producers.clear();
        self.phase = CorePhase::ProducersStopped;
        self.aggregate_error()
    }

    pub async fn drain_writer(&mut self) -> Result<(), LifecycleError> {
        if self.phase != CorePhase::ProducersStopped && self.phase != CorePhase::Closed {
            return Err(LifecycleError {
                phase: "writer",
                task: None,
                message: format!("cannot drain writer from phase {:?}", self.phase),
            });
        }
        if !self.log_input_closed {
            self.log_input_closed = true;
            if let Some(close) = self.close_log_input.take() {
                close();
            }
        }
        if let Some(writer) = self.writer.as_mut() {
            if let Some(handle) = writer.handle.as_mut() {
                let result = (&mut *handle).await;
                writer.handle = None;
                if let Err(error) = result {
                    if !error.is_cancelled() {
                        self.errors.push(LifecycleError {
                            phase: "writer",
                            task: Some(writer.name.to_string()),
                            message: error.to_string(),
                        });
                    }
                }
            }
        }
        self.writer = None;
        self.aggregate_error()
    }

    pub async fn shutdown(&mut self) -> Result<(), LifecycleError> {
        if let Some(result) = &self.shutdown_result {
            return result.clone();
        }
        if self.phase == CorePhase::New {
            self.phase = CorePhase::Closed;
            self.shutdown_result = Some(Ok(()));
            return Ok(());
        }
        self.begin_shutdown();
        let _ = self.join_producers().await;
        let _ = self.drain_writer().await;
        self.phase = CorePhase::Closed;
        let result = self.aggregate_error();
        self.shutdown_result = Some(result.clone());
        result
    }

    fn aggregate_error(&self) -> Result<(), LifecycleError> {
        if self.errors.is_empty() {
            return Ok(());
        }
        if self.errors.len() == 1 {
            return Err(self.errors[0].clone());
        }
        let mut errors = self.errors.clone();
        errors.sort_by(|left, right| left.task.cmp(&right.task));
        Err(LifecycleError {
            phase: "shutdown",
            task: None,
            message: errors
                .iter()
                .map(|error| format!("{}: {}", error.task.as_deref().unwrap_or("runtime"), error.message))
                .collect::<Vec<_>>()
                .join("; "),
        })
    }
}

impl Drop for CoreRuntime {
    fn drop(&mut self) {
        for task in &self.producers {
            if let Some(handle) = task.handle.as_ref() {
                handle.abort();
            }
        }
        if let Some(writer) = self.writer.as_ref() {
            if let Some(handle) = writer.handle.as_ref() {
                handle.abort();
            }
        }
        if !self.log_input_closed {
            if let Some(close) = self.close_log_input.take() {
                close();
            }
        }
    }
}
