//! Three independently authorized loopback clients share one real project owner.
//! In particular, the client without media access can be handed a valid plan ID.
use super::{
    PLAN, SUBMIT,
    support::{http_request, link_port, parse_mcp_json},
};
use paida_core::Session;
use paida_service::{
    Access, Endpoint, LocalLink, Operation,
    host::{self, Reply},
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    thread,
    time::{Duration, Instant},
};

const ACCEPT: &str = "application/json, text/event-stream";

pub struct Client {
    link: LocalLink,
    session: String,
    counter: Cell<u64>,
}

impl Client {
    fn new(link: LocalLink) -> Self {
        let (status, session, value) = http_request(
            link_port(&link),
            "POST",
            "/mcp",
            Some(link.token()),
            Some(&json!({
                "jsonrpc":"2.0", "id":1, "method":"initialize",
                "params":{"protocolVersion":"2025-03-26","capabilities":{},
                          "clientInfo":{"name":"generation-test","version":"1"}}
            })),
            ACCEPT,
            None,
        );
        assert_eq!(status, 200);
        assert_eq!(parse_mcp_json(&value)["id"], 1);
        Self {
            link,
            session: session.unwrap(),
            counter: Cell::new(1),
        }
    }

    pub fn check_catalogue(&self, allowed: bool) {
        let (status, _, body) = http_request(
            link_port(&self.link),
            "GET",
            "/v1/operations",
            Some(self.link.token()),
            None,
            "application/json",
            None,
        );
        assert_eq!(status, 200);
        let http: Value = serde_json::from_str(&body).unwrap();
        let mcp = self.rpc("tools/list", json!({}));
        for name in [PLAN, SUBMIT] {
            let http_op = http["operations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|op| op["name"] == name);
            let mcp_op = mcp["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|op| op["name"] == name);
            assert_eq!(http_op.is_some(), allowed);
            assert_eq!(mcp_op.is_some(), allowed);
            if let (Some(op), Some(tool)) = (http_op, mcp_op) {
                assert_eq!(op["permission"], "director");
                assert_eq!(op["input_schema"], tool["inputSchema"]);
                assert_eq!(tool["annotations"]["readOnlyHint"], name == PLAN);
                assert_eq!(tool["annotations"]["openWorldHint"], name == SUBMIT);
            }
        }
    }

    pub fn http(&self, name: &str, args: &Value, expected: u16) -> Value {
        let (status, _, body) = http_request(
            link_port(&self.link),
            "POST",
            &format!("/v1/operations/{name}"),
            Some(self.link.token()),
            Some(args),
            "application/json",
            None,
        );
        assert_eq!(status, expected, "{name}");
        serde_json::from_str(&body).unwrap()
    }

    fn rpc(&self, method: &str, params: Value) -> Value {
        let id = self.counter.get() + 1;
        self.counter.set(id);
        let (status, _, body) = http_request(
            link_port(&self.link),
            "POST",
            "/mcp",
            Some(self.link.token()),
            Some(&json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params})),
            ACCEPT,
            Some(&self.session),
        );
        assert_eq!(status, 200, "{method}");
        let value = parse_mcp_json(&body);
        assert_eq!(value["id"], id);
        value
    }

    pub fn call(&self, name: &str, args: &Value) -> Value {
        let response = self.rpc("tools/call", json!({"name":name, "arguments":args}));
        let result = &response["result"];
        assert!(
            response["error"].is_null(),
            "unexpected MCP error for {name}"
        );
        assert_ne!(
            result["isError"], true,
            "{name}: {}",
            result["structuredContent"]["error"]
        );
        assert!(
            result["structuredContent"].is_object(),
            "missing result for {name}"
        );
        result["structuredContent"].clone()
    }

    pub fn blocked(&self, name: &str, args: &Value, expected: &str) {
        let http = self.http(name, args, 422);
        assert!(
            http["error"].as_str().unwrap().contains(expected),
            "{name}: {http}"
        );
        let response = self.rpc("tools/call", json!({"name":name, "arguments":args}));
        assert_eq!(response["result"]["isError"], true, "MCP accepted {name}");
        assert!(
            response["result"].to_string().contains(expected),
            "wrong denial for {name}"
        );
    }

    pub fn hidden(&self, name: &str, args: Value) {
        let http = self.http(name, &args, 422);
        assert_eq!(http["error"], "当前连接未获此操作权限");
        let response = self.rpc("tools/call", json!({"name":name, "arguments":args}));
        assert_eq!(response["error"]["code"], -32602);
    }

    pub fn wait(&self, name: &str, args: &Value, field: &str, pending: Value) -> Value {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let value = self.http(name, args, 200);
            if value[field] != pending {
                return value;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {name}");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

pub fn serve<T: Send>(
    s: &mut Session,
    test: impl FnOnce(Client, Client, Client) -> T + Send,
) -> (T, Vec<u64>) {
    let full = Access {
        write: true,
        read_media: true,
        allow_generation: true,
        allow_director: true,
        ..Access::default()
    };
    let grants = [
        full,
        Access {
            read_media: false,
            ..full
        },
        Access {
            allow_director: false,
            ..full
        },
    ];
    let endpoints = grants.map(|access| Endpoint::new(access, None));
    let (links, inboxes): (Vec<_>, Vec<_>) = endpoints
        .into_iter()
        .map(|(endpoint, inbox)| (LocalLink::open(endpoint).unwrap(), inbox))
        .unzip();
    let mut queued = vec![];
    let result = thread::scope(|scope| {
        let worker = scope.spawn(move || {
            let mut clients = links.into_iter().map(Client::new);
            test(
                clients.next().unwrap(),
                clients.next().unwrap(),
                clients.next().unwrap(),
            )
        });
        while !worker.is_finished() {
            s.director_tick();
            s.collect_media();
            for inbox in &inboxes {
                if let Ok(envelope) = inbox.try_recv() {
                    let generation =
                        matches!(envelope.operation(), Operation::DirectorGenerationSubmit(_));
                    envelope.respond(|request| {
                        let plan = request.is_director_generation_plan();
                        let Reply::Applied { value, changes } = host::commit(s, request)? else {
                            panic!("generation should not depend on a window");
                        };
                        if generation {
                            let id = value["task_id"].as_u64().unwrap();
                            assert_eq!(changes.queued, Some(id));
                            queued.push(id);
                        }
                        if plan {
                            assert!(!changes.revised && changes.queued.is_none());
                        }
                        Ok(value)
                    });
                }
            }
            if s.dirty {
                s.flush().unwrap();
            }
            thread::sleep(Duration::from_millis(2));
        }
        worker.join().unwrap()
    });
    (result, queued)
}
