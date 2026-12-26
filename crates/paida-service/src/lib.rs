//! Project-scoped operations. One owner serializes edits from UI, MCP or HTTP.
pub mod dispatch;
pub mod host;
#[cfg(feature = "http")]
mod http;
#[cfg(feature = "http")]
pub use http::LocalLink;
mod mcp;
pub mod operations;
use dispatch::Request;
pub use operations::{
    Access, AudioPlayer, AudioPlayerAction, Operation, Permission, Player, PlayerAction, Spec,
    StageViewport, StageViewportAction, catalogue,
};
use paida_core::{Session, session::Wake};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::Duration,
};
use tokio::sync::oneshot;

pub type Output = Result<Value, String>;
pub struct Envelope {
    request: Request,
    tx: oneshot::Sender<Output>,
}
impl Envelope {
    pub fn operation(&self) -> &Operation {
        &self.request.operation
    }
    pub fn reject(self, reason: &str) {
        let _ = self.tx.send(Err(reason.into()));
    }
    pub fn respond(self, execute: impl FnOnce(Request) -> Output) {
        if !self.tx.is_closed() {
            let result = execute(self.request);
            let _ = self.tx.send(result);
        }
    }
}

#[derive(Clone)]
pub struct Endpoint {
    commands: mpsc::SyncSender<Envelope>,
    wake: Option<Wake>,
    pub(crate) access: Access,
    pub(crate) tools: Arc<Vec<Spec>>,
}
impl Endpoint {
    pub fn new(access: Access, wake: Option<Wake>) -> (Self, mpsc::Receiver<Envelope>) {
        let (commands, rx) = mpsc::sync_channel(16);
        (
            Self {
                commands,
                wake,
                access,
                tools: Arc::new(catalogue(access)),
            },
            rx,
        )
    }
    pub async fn call(&self, name: &str, params: Value) -> Output {
        let request = Request::parse(self.access, name, params)?;
        let (tx, rx) = oneshot::channel();
        self.commands
            .try_send(Envelope { request, tx })
            .map_err(|_| "项目队列不可用或正忙")?;
        if let Some(wake) = &self.wake {
            wake();
        }
        tokio::time::timeout(Duration::from_secs(30), rx)
            .await
            .map_err(|_| "等待项目响应超时，请先查看状态，勿重复提交")?
            .map_err(|_| "项目已经关闭".to_owned())?
    }
}

#[derive(Debug)]
pub struct Options {
    pub project: PathBuf,
    pub copy_library: Option<PathBuf>,
    pub access: Access,
    pub http: Option<std::net::SocketAddr>,
}
impl Options {
    pub fn parse(
        args: impl Iterator<Item = std::ffi::OsString>,
        desktop: bool,
    ) -> Result<Self, String> {
        let mut args = args;
        let mut project = None;
        let mut copy_library = None;
        let mut access = Access {
            desktop,
            ..Default::default()
        };
        let mut http = None;
        while let Some(flag) = args.next() {
            match flag.to_str(){
                Some("--project")=>project=args.next().map(PathBuf::from),
                Some("--write")=>access.write=true,
                Some("--copy-to")=>{
                    let folder=PathBuf::from(args.next().ok_or("缺少副本目录")?);
                    if !folder.is_absolute(){return Err("副本目录必须为绝对路径".into());}
                    copy_library=Some(folder);
                    access.allow_copy=true;
                }
                Some("--read-media")=>access.read_media=true,
                Some("--allow-generation")=>access.allow_generation=true,
                Some("--allow-director")=>access.allow_director=true,
                Some("--http")=>{
                    let addr=args.next().ok_or("缺少 HTTP 地址")?;
                    http=Some(addr.to_str().ok_or("地址格式错误")?.parse::<std::net::SocketAddr>().map_err(|_|"HTTP 地址需为 IP 和端口")?);
                }
                _=>return Err("用法  --project <项目目录> [--write] [--read-media] [--allow-generation] [--allow-director] [--copy-to <副本目录>] [--http <IP:端口>]".into()),
            }
        }
        if access.allow_copy && !(access.read_media && access.write) {
            return Err("复制项目还需要 --write 和 --read-media".into());
        }
        if access.allow_generation && !access.write {
            return Err("外部生成必须同时授权项目写入".into());
        }
        if access.allow_director && !(access.write && access.allow_generation) {
            return Err("导演对话必须同时授权 --write 和 --allow-generation".into());
        }
        let project = project.ok_or("需要显式指定 --project <项目目录>")?;
        if project.as_os_str().is_empty() {
            return Err("无效项目目录".into());
        }
        if !access.write && !project.is_dir() {
            return Err("只读连接需要已存在的项目".into());
        }
        if let Some(addr) = http
            && desktop
            && !addr.ip().is_loopback()
        {
            return Err("桌面服务仅允许回环地址".into());
        }
        Ok(Self {
            project,
            copy_library,
            access,
            http,
        })
    }
}

pub fn serve(endpoint: Endpoint, http: Option<std::net::SocketAddr>) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async move {
        match http {
            None => mcp::serve(endpoint).await,
            #[cfg(feature = "http")]
            Some(address) => http::serve(endpoint, address).await,
            #[cfg(not(feature = "http"))]
            Some(_) => Err("请使用带 HTTP 支持的独立服务".into()),
        }
    })
}

/// Headless host. Workers never borrow the graph and completion is merged on
/// this thread only. No render loop is needed to finish or save a task.
pub fn run(options: Options) -> Result<(), String> {
    let mut session = Session::open(options.project).map_err(|e| format!("打开项目失败 · {e}"))?;
    session.copy_library = options.copy_library;
    if options.access.allow_generation
        && let Some(e) = &session.services.issue
    {
        return Err(e.clone());
    }
    let (endpoint, inbox) = Endpoint::new(options.access, None);
    let handle = std::thread::Builder::new()
        .name("paida-transport".into())
        .spawn(move || serve(endpoint, options.http))
        .map_err(|e| e.to_string())?;
    loop {
        let resolved = session.collect_media();
        let _director_changed = session.director_tick();
        session.jobs.ready_posters.clear();
        session.jobs.ready_projects.clear();
        if resolved && session.dirty {
            session.flush().map_err(|_| "项目保存失败")?;
        }
        let wait = if session.busy() || session.director_busy() {
            Duration::from_millis(40)
        } else {
            Duration::from_millis(500)
        };
        match inbox.recv_timeout(wait) {
            Ok(call) => call.respond(|request| {
                let result = dispatch::execute(&mut session, request)?;
                if session.dirty {
                    session
                        .flush()
                        .map_err(|_| "项目保存失败，修改仍在内存中")?;
                }
                Ok(result)
            }),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if handle.is_finished() {
                    break;
                }
            }
        }
    }
    handle.join().map_err(|_| "服务线程退出")?
}
