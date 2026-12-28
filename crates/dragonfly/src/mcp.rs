//! The Model Context Protocol over standard input and output: one message of JSON-RPC on each line.
//!
//! Two kinds of clients are served. Since the revision of 2026-07-28 every request carries the version that it speaks, and
//! there is no handshake. Before that a client began with `initialize`, and most still do.
//!
//! Calls are worked on one after another, in the order in which they came: the tables can be open only once. Everything
//! else is answered at once, so that a client can cancel a call while it runs.

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use dragonfly_core::Failure;

const NOW: &str = "2026-07-28";
/// Those with a handshake, the newest first.
const BEFORE: [&str; 3] = ["2025-11-25", "2025-06-18", "2024-11-05"];
/// The largest call that makes sense is a shock with 2,000 goods and 50 quotes, a tenth of this.
pub const MAX_LINE: usize = 4 << 20;
/// Calls that wait for their turn, with the one that runs.
const MAX_CALLS: usize = 32;
/// For the calls that are still there when the input ends. Whoever wants more has to stay.
const LAST: Duration = Duration::from_secs(2);
/// Between two messages about the progress of one call.
const OFTEN: Duration = Duration::from_millis(200);

const NO_JSON: i32 = -32700;
const NO_REQUEST: i32 = -32600;
const NO_METHOD: i32 = -32601;
const WRONG: i32 = -32602;
const VERSION: i32 = -32022;

const META: &str = "io.modelcontextprotocol/";

/// What a call is told by whoever waits for it, and tells them.
pub struct Job<'a> {
    stop: &'a AtomicBool,
    tell: &'a dyn Fn(&str),
}

impl<'a> Job<'a> {
    pub fn new(stop: &'a AtomicBool, tell: &'a dyn Fn(&str)) -> Job<'a> {
        Job { stop, tell }
    }

    /// Whether nobody waits for the result any more.
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// One line about what is going on.
    pub fn tell(&self, what: &str) {
        (self.tell)(what);
    }
}

/// Whoever does the work behind the tools.
pub trait Handler: Send + 'static {
    /// The definitions, as they stand in the answer to `tools/list`.
    fn tools(&self) -> Vec<Value>;
    /// How to use them, for the model.
    fn instructions(&self) -> String;
    /// An error is for the model: it can read it and try again.
    fn call(&mut self, tool: &str, arguments: Map<String, Value>, job: &Job) -> Result<Value, String>;
}

struct Call {
    id: Value,
    tool: String,
    arguments: Map<String, Value>,
    /// Where the client wants to hear about the progress.
    token: Option<Value>,
    now: bool,
    stop: Arc<AtomicBool>,
}

#[derive(Default)]
struct Calls {
    waiting: VecDeque<Call>,
    running: Option<(Value, Arc<AtomicBool>)>,
    over: bool,
}

struct Shared<W> {
    out: Mutex<W>,
    calls: Mutex<Calls>,
    changed: Condvar,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl<W: Write> Shared<W> {
    fn say(&self, v: &Value) {
        let mut o = lock(&self.out);
        // A client that is gone is noticed when its input ends.
        let _ = writeln!(o, "{v}").and_then(|()| o.flush());
    }

    fn answer(&self, id: &Value, now: bool, mut result: Value) {
        if now {
            result["resultType"] = json!("complete");
            result["_meta"][format!("{META}serverInfo")] = me();
        }
        self.say(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn refuse(&self, id: &Value, code: i32, message: &str) {
        self.say(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
    }

    /// Works on the calls until there will be no more.
    fn work(&self, mut handler: impl Handler) {
        loop {
            let mut calls = lock(&self.calls);
            let call = loop {
                match calls.waiting.pop_front() {
                    Some(c) => break c,
                    None if calls.over => return,
                    None => calls = self.changed.wait(calls).unwrap_or_else(|p| p.into_inner()),
                }
            };
            calls.running = Some((call.id.clone(), call.stop.clone()));
            drop(calls);
            let told = Mutex::new((0u64, None::<Instant>));
            let tell = |what: &str| {
                let Some(token) = &call.token else { return };
                let mut t = lock(&told);
                if call.stop.load(Ordering::Relaxed) || t.1.is_some_and(|last| last.elapsed() < OFTEN) {
                    return;
                }
                *t = (t.0 + 1, Some(Instant::now()));
                let params = json!({"progressToken": token, "progress": t.0, "message": what});
                self.say(&json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": params}));
            };
            let work = || handler.call(&call.tool, call.arguments.clone(), &Job::new(&call.stop, &tell));
            let done = catch_unwind(AssertUnwindSafe(work))
                .unwrap_or_else(|_| Err("the tool broke down: this is a mistake in Dragonfly".into()));
            // With the lock, so that a call is either cancelled or answered.
            let mut calls = lock(&self.calls);
            calls.running = None;
            if !call.stop.load(Ordering::Relaxed) {
                let result = match done {
                    Ok(v) => json!({
                        "content": [{"type": "text", "text": v.to_string()}], "structuredContent": v, "isError": false
                    }),
                    Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
                };
                self.answer(&call.id, call.now, result);
            }
            self.changed.notify_all();
        }
    }

    fn cancel(&self, id: &Value) {
        let mut calls = lock(&self.calls);
        calls.waiting.retain(|c| c.id != *id);
        if let Some((_, stop)) = calls.running.as_ref().filter(|r| r.0 == *id) {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

fn me() -> Value {
    json!({"name": "dragonfly", "title": "Dragonfly", "version": env!("CARGO_PKG_VERSION")})
}

/// The next line without its end. `None` at the end of the input, and an empty error for a line that is too long.
fn line(input: &mut impl BufRead) -> std::io::Result<Option<Result<Vec<u8>, ()>>> {
    let (mut all, mut any, mut long) = (Vec::new(), false, false);
    loop {
        let part = match input.fill_buf() {
            Ok(p) => p,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if part.is_empty() {
            return Ok(any.then_some(if long { Err(()) } else { Ok(all) }));
        }
        any = true;
        let end = part.iter().position(|b| *b == b'\n');
        let take = end.unwrap_or(part.len());
        // The rest of it is read, but not kept.
        long |= all.len() + take > MAX_LINE;
        if !long {
            all.extend_from_slice(&part[..take]);
        }
        input.consume(take + usize::from(end.is_some()));
        if end.is_some() {
            return Ok(Some(if long { Err(()) } else { Ok(all) }));
        }
    }
}

/// Which revision a request speaks: the one that it names, or else the one of the handshake before it.
enum Speaks {
    Now,
    Before,
    Wrong(Value),
}

fn speaks(id: &Value, params: &Value, greeted: bool) -> Speaks {
    let no = |code: i32, message: &str| {
        Speaks::Wrong(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}))
    };
    match &params["_meta"][format!("{META}protocolVersion")] {
        Value::Null if greeted => Speaks::Before,
        Value::Null => no(
            WRONG,
            "this request does not say which version of the protocol it speaks: name it in \
             params._meta[\"io.modelcontextprotocol/protocolVersion\"], or begin with initialize",
        ),
        Value::String(v) if v == NOW => {
            if params["_meta"][format!("{META}clientCapabilities")].is_object() {
                Speaks::Now
            } else {
                no(WRONG, "params._meta[\"io.modelcontextprotocol/clientCapabilities\"] is missing")
            }
        }
        Value::String(v) if BEFORE.contains(&v.as_str()) => Speaks::Before,
        asked => {
            let supported: Vec<&str> = [NOW].into_iter().chain(BEFORE).collect();
            Speaks::Wrong(json!({"jsonrpc": "2.0", "id": id, "error": {
                "code": VERSION, "message": "Unsupported protocol version",
                "data": {"supported": supported, "requested": asked}
            }}))
        }
    }
}

/// Serves until the input ends. What is asked for then still gets a moment.
pub fn serve<W: Write + Send + 'static>(
    mut input: impl BufRead,
    output: W,
    handler: impl Handler,
) -> Result<(), Failure> {
    let (tools, instructions) = (handler.tools(), handler.instructions());
    let shared = Arc::new(Shared { out: Mutex::new(output), calls: Mutex::default(), changed: Condvar::new() });
    let there = shared.clone();
    std::thread::spawn(move || there.work(handler));
    let mut greeted = false;
    while let Some(l) = line(&mut input).map_err(|e| Failure(format!("standard input: {e}")))? {
        let Ok(l) = l else {
            shared.refuse(&Value::Null, NO_REQUEST, &format!("a message has more than {MAX_LINE} bytes"));
            continue;
        };
        if !l.iter().all(u8::is_ascii_whitespace) {
            hear(&shared, &l, &tools, &instructions, &mut greeted);
        }
    }
    let until = Instant::now() + LAST;
    let mut calls = lock(&shared.calls);
    calls.over = true;
    shared.changed.notify_all();
    while calls.running.is_some() || !calls.waiting.is_empty() {
        let Some(left) = until.checked_duration_since(Instant::now()) else { break };
        calls = shared.changed.wait_timeout(calls, left).unwrap_or_else(|p| p.into_inner()).0;
    }
    Ok(())
}

fn hear<W: Write>(shared: &Shared<W>, line: &[u8], tools: &[Value], instructions: &str, greeted: &mut bool) {
    let Ok(m) = serde_json::from_slice::<Value>(line) else {
        return shared.refuse(&Value::Null, NO_JSON, "this is no JSON");
    };
    let id = &m["id"];
    let named = id.is_string() || id.is_i64() || id.is_u64();
    let (Some(method), true) = (m["method"].as_str(), m["jsonrpc"] == "2.0") else {
        // The answer to a question that was never asked needs none.
        if m.get("result").is_none() && m.get("error").is_none() {
            let id = if named { id } else { &Value::Null };
            shared.refuse(id, NO_REQUEST, "this is no request of JSON-RPC 2.0");
        }
        return;
    };
    let params = &m["params"];
    if m.get("id").is_none() {
        if method == "notifications/cancelled" {
            shared.cancel(&params["requestId"]);
        }
        return;
    }
    if !named {
        return shared.refuse(&Value::Null, NO_REQUEST, "an id is a string or a whole number");
    }
    if !(params.is_null() || params.is_object()) {
        return shared.refuse(id, WRONG, "params is an object");
    }
    // These two belong to the clients with a handshake, before which nothing else is known.
    let of_now = !params["_meta"][format!("{META}protocolVersion")].is_null();
    if method == "initialize" {
        *greeted = true;
        let asked = params["protocolVersion"].as_str().unwrap_or_default();
        let version = BEFORE.iter().find(|v| **v == asked).unwrap_or(&BEFORE[0]);
        let r = json!({
            "protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": me(), "instructions": instructions
        });
        return shared.answer(id, false, r);
    }
    if method == "ping" && !of_now {
        return shared.answer(id, false, json!({}));
    }
    let now = match speaks(id, params, *greeted) {
        Speaks::Now => true,
        Speaks::Before => false,
        Speaks::Wrong(answer) => return shared.say(&answer),
    };
    let unknown = || shared.refuse(id, NO_METHOD, &format!("there is no method {:?}", short(method)));
    match method {
        "server/discover" if now => {
            let supported: Vec<&str> = [NOW].into_iter().chain(BEFORE).collect();
            let r = json!({
                "supportedVersions": supported, "capabilities": {"tools": {}}, "instructions": instructions,
                "ttlMs": 3_600_000, "cacheScope": "public"
            });
            shared.answer(id, true, r);
        }
        "subscriptions/listen" if now => {
            // Nothing here ever changes, so it is agreed that there is nothing to hear, and that is the end of it.
            let of = json!({format!("{META}subscriptionId"): id});
            shared.say(&json!({
                "jsonrpc": "2.0", "method": "notifications/subscriptions/acknowledged",
                "params": {"_meta": of, "notifications": {}}
            }));
            shared.answer(id, true, json!({"_meta": of}));
        }
        "tools/list" => {
            if !params["cursor"].is_null() {
                return shared.refuse(id, WRONG, "there is only one page, and it has no cursor");
            }
            let mut r = json!({"tools": tools});
            if now {
                r["ttlMs"] = json!(3_600_000);
                r["cacheScope"] = json!("public");
            }
            shared.answer(id, now, r);
        }
        "tools/call" => {
            let Some(tool) = params["name"].as_str() else {
                return shared.refuse(id, WRONG, "the call names no tool");
            };
            if !tools.iter().any(|t| t["name"] == tool) {
                return shared.refuse(id, WRONG, &format!("Unknown tool: {}", short(tool)));
            }
            let arguments = match &params["arguments"] {
                Value::Null => Map::new(),
                Value::Object(a) => a.clone(),
                _ => return shared.refuse(id, WRONG, "arguments is an object"),
            };
            let token = Some(&params["_meta"]["progressToken"]).filter(|t| t.is_string() || t.is_i64() || t.is_u64());
            let call =
                Call { id: id.clone(), tool: tool.into(), arguments, token: token.cloned(), now, stop: Arc::default() };
            let mut calls = lock(&shared.calls);
            let running = calls.running.iter().map(|r| &r.0);
            let there: Vec<&Value> = running.chain(calls.waiting.iter().map(|c| &c.id)).collect();
            if there.contains(&id) {
                return shared.refuse(id, NO_REQUEST, "another call with this id is not answered yet");
            }
            if there.len() >= MAX_CALLS {
                let e = format!("{MAX_CALLS} calls are waiting already: wait for their answers first");
                let result = json!({"content": [{"type": "text", "text": e}], "isError": true});
                return shared.answer(id, now, result);
            }
            calls.waiting.push_back(call);
            shared.changed.notify_all();
        }
        _ => unknown(),
    }
}

/// The beginning of a name from outside, for an error message.
fn short(s: &str) -> String {
    crate::text::line(s, 60)
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Read};
    use std::sync::mpsc;

    use super::*;

    /// `echo` gives back its arguments, `wait` works until it is stopped or `go` comes, `break` breaks.
    struct Echo {
        go: mpsc::Receiver<()>,
        seen: mpsc::Sender<String>,
    }

    impl Handler for Echo {
        fn tools(&self) -> Vec<Value> {
            ["echo", "wait", "break"].map(|n| json!({"name": n, "inputSchema": {"type": "object"}})).into()
        }

        fn instructions(&self) -> String {
            "Say something.".into()
        }

        fn call(&mut self, tool: &str, arguments: Map<String, Value>, job: &Job) -> Result<Value, String> {
            let _ = self.seen.send(tool.into());
            match tool {
                "echo" if arguments.contains_key("no") => Err("no".into()),
                "echo" => Ok(Value::Object(arguments)),
                "wait" => loop {
                    job.tell("still at it");
                    if job.stopped() {
                        return Err("stopped".into());
                    }
                    if self.go.recv_timeout(Duration::from_millis(5)).is_ok() {
                        return Ok(json!({"waited": true}));
                    }
                },
                _ => panic!("on purpose"),
            }
        }
    }

    /// One end of a pipe that threads can write to and read from.
    struct Pipe(mpsc::Receiver<Vec<u8>>, Vec<u8>);

    impl Read for Pipe {
        fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
            if self.1.is_empty() {
                self.1 = self.0.recv().unwrap_or_default();
            }
            let n = self.1.len().min(to.len());
            to[..n].copy_from_slice(&self.1[..n]);
            self.1.drain(..n);
            Ok(n)
        }
    }

    struct Out(mpsc::Sender<Vec<u8>>);

    impl Write for Out {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.send(b.to_vec()).map_err(std::io::Error::other)?;
            Ok(b.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    struct Client {
        to: Option<mpsc::Sender<Vec<u8>>>,
        from: BufReader<Pipe>,
        go: mpsc::Sender<()>,
        seen: mpsc::Receiver<String>,
        server: Option<std::thread::JoinHandle<Result<(), Failure>>>,
    }

    impl Client {
        fn new() -> Client {
            let ((to, input), (output, from)) = (mpsc::channel(), mpsc::channel());
            let ((go, gone), (see, seen)) = (mpsc::channel(), mpsc::channel());
            let server = std::thread::spawn(move || {
                serve(BufReader::new(Pipe(input, vec![])), Out(output), Echo { go: gone, seen: see })
            });
            Client { to: Some(to), from: BufReader::new(Pipe(from, vec![])), go, seen, server: Some(server) }
        }

        fn send(&self, v: Value) {
            self.raw(&format!("{v}\n"));
        }

        fn raw(&self, s: &str) {
            self.to.as_ref().unwrap().send(s.as_bytes().to_vec()).unwrap();
        }

        fn hear(&mut self) -> Value {
            let mut l = String::new();
            self.from.read_line(&mut l).unwrap();
            serde_json::from_str(&l).unwrap_or_else(|e| panic!("{l:?}: {e}"))
        }

        /// With the version of today.
        fn ask(&mut self, id: i64, method: &str, mut params: Value) -> Value {
            params["_meta"][format!("{META}protocolVersion")] = json!(NOW);
            params["_meta"][format!("{META}clientCapabilities")] = json!({});
            self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
            self.hear()
        }

        fn end(&mut self) {
            self.to = None;
            self.server.take().unwrap().join().unwrap().unwrap();
        }
    }

    #[test]
    fn a_client_of_today_needs_no_handshake() {
        let mut c = Client::new();
        let r = c.ask(1, "server/discover", json!({}));
        assert_eq!(r["result"]["supportedVersions"][0], NOW);
        assert_eq!(r["result"]["resultType"], "complete");
        assert_eq!(r["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "dragonfly");
        let r = c.ask(2, "tools/list", json!({}));
        assert_eq!(
            (r["result"]["tools"][0]["name"].as_str(), &r["result"]["cacheScope"]),
            (Some("echo"), &json!("public"))
        );
        assert!(r["result"]["ttlMs"].as_u64().is_some());
        let r = c.ask(3, "tools/call", json!({"name": "echo", "arguments": {"a": 1}}));
        assert_eq!(r["result"]["structuredContent"], json!({"a": 1}));
        assert_eq!(r["result"]["content"][0]["text"], "{\"a\":1}");
        assert_eq!((&r["result"]["isError"], &r["result"]["resultType"]), (&json!(false), &json!("complete")));
        let r = c.ask(4, "subscriptions/listen", json!({"notifications": {"toolsListChanged": true}}));
        assert_eq!(r["method"], "notifications/subscriptions/acknowledged");
        assert_eq!(r["params"], json!({"_meta": {"io.modelcontextprotocol/subscriptionId": 4}, "notifications": {}}));
        let r = c.hear();
        assert_eq!((&r["id"], &r["result"]["_meta"]["io.modelcontextprotocol/subscriptionId"]), (&json!(4), &json!(4)));
        assert_eq!(c.ask(5, "ping", json!({}))["error"]["code"], NO_METHOD, "it is gone since then");
        c.end();
    }

    #[test]
    fn a_client_with_a_handshake() {
        let mut c = Client::new();
        for (asked, gets) in [("2025-06-18", "2025-06-18"), ("1999-01-01", "2025-11-25"), (NOW, "2025-11-25")] {
            c.send(json!({"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {"protocolVersion": asked}}));
            let r = c.hear();
            assert_eq!((&r["id"], &r["result"]["protocolVersion"]), (&json!("a"), &json!(gets)));
            assert_eq!(r["result"]["serverInfo"]["name"], "dragonfly");
            assert_eq!(r["result"]["instructions"], "Say something.");
        }
        c.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        c.send(json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}));
        assert_eq!(c.hear(), json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
        c.send(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "echo", "arguments": {"no": 1}}}));
        let r = c.hear();
        assert_eq!(r["result"], json!({"content": [{"type": "text", "text": "no"}], "isError": true}));
        c.end();
    }

    #[test]
    fn what_is_no_proper_question_is_refused() {
        let mut c = Client::new();
        let mut no = |line: String, code: i32, id: Value| {
            c.raw(&(line.clone() + "\n"));
            let r = c.hear();
            assert_eq!((&r["error"]["code"], &r["id"]), (&json!(code), &id), "{line:.200} {r}");
            r
        };
        let q = |v: Value| v.to_string();
        no("{".into(), NO_JSON, Value::Null);
        no("[".repeat(100_000), NO_JSON, Value::Null);
        no("x".repeat(MAX_LINE + 1), NO_REQUEST, Value::Null);
        no("[]".into(), NO_REQUEST, Value::Null);
        no(q(json!({"id": 1, "method": "ping"})), NO_REQUEST, json!(1));
        for id in [json!(null), json!(1.5), json!([1]), json!({"a": 1}), json!(true)] {
            no(q(json!({"jsonrpc": "2.0", "id": id, "method": "ping"})), NO_REQUEST, Value::Null);
        }
        let r = no(q(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})), WRONG, json!(1));
        assert!(r["error"]["message"].as_str().unwrap().contains("initialize"));
        let with = |version: Value, params: Value| {
            let mut p = params;
            p["_meta"] = json!({"io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientCapabilities": {}});
            p
        };
        let ask =
            |method: &str, params: Value| q(json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}));
        let r = no(ask("tools/list", with(json!("1900-01-01"), json!({}))), VERSION, json!(7));
        assert_eq!(r["error"]["data"]["requested"], "1900-01-01");
        assert_eq!(r["error"]["data"]["supported"][1], "2025-11-25");
        no(ask("tools/list", with(json!(5), json!({}))), VERSION, json!(7));
        no(ask("tools/list", json!({"_meta": {"io.modelcontextprotocol/protocolVersion": NOW}})), WRONG, json!(7));
        no(ask("tools/list", with(json!(NOW), json!({"cursor": "2"}))), WRONG, json!(7));
        no(ask("resources/list", with(json!(NOW), json!({}))), NO_METHOD, json!(7));
        no(ask("server/discover", with(json!("2025-11-25"), json!({}))), NO_METHOD, json!(7));
        no(ask("tools/call", with(json!(NOW), json!({"name": "rm"}))), WRONG, json!(7));
        no(ask("tools/call", with(json!(NOW), json!({}))), WRONG, json!(7));
        no(ask("tools/call", with(json!(NOW), json!({"name": "echo", "arguments": [1]}))), WRONG, json!(7));
        no(q(json!({"jsonrpc": "2.0", "id": 8, "method": "tools/list", "params": [1]})), WRONG, json!(8));
        // It is still there after all of that, and says nothing to what needs no answer.
        c.raw("\n  \n");
        c.send(json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
        c.send(json!({"jsonrpc": "2.0", "method": "notifications/unheard_of"}));
        c.send(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 99}}));
        assert_eq!(c.ask(9, "tools/call", json!({"name": "echo"}))["result"]["structuredContent"], json!({}));
        let r = c.ask(10, "tools/call", json!({"name": "break"}));
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("broke down"));
        assert_eq!(c.ask(11, "tools/call", json!({"name": "echo"}))["id"], 11, "it works on after a panic");
        c.end();
    }

    #[test]
    fn a_call_can_be_cancelled_while_it_runs_and_while_it_waits() {
        let mut c = Client::new();
        c.send(json!({"jsonrpc": "2.0", "id": 0, "method": "initialize"}));
        c.hear();
        let call = |id: i64, tool: &str| json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": tool, "_meta": {"progressToken": id}}});
        let cancel =
            |id: i64| json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id}});
        c.send(call(1, "wait"));
        assert_eq!(c.seen.recv().unwrap(), "wait");
        let r = c.hear();
        assert_eq!((&r["method"], &r["params"]["progressToken"]), (&json!("notifications/progress"), &json!(1)));
        c.send(call(2, "echo"));
        c.send(call(3, "echo"));
        c.send(call(1, "echo"));
        // Others are answered while it runs; the progress of the first may come in between.
        let next = |c: &mut Client| loop {
            let r = c.hear();
            if r["method"] != "notifications/progress" {
                break r;
            }
        };
        assert_eq!(next(&mut c)["error"]["code"], NO_REQUEST, "an id that is in use");
        c.send(cancel(2));
        c.send(cancel(1));
        assert_eq!(next(&mut c)["id"], 3);
        assert_eq!(c.seen.recv().unwrap(), "echo");
        assert!(c.seen.try_recv().is_err(), "the second one never began");
        c.end();
    }

    #[test]
    fn progress_goes_up_and_too_many_calls_are_refused() {
        let mut c = Client::new();
        c.send(json!({"jsonrpc": "2.0", "id": 0, "method": "initialize"}));
        c.hear();
        let call = |id: usize, tool: &str, meta: Value| json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": tool, "_meta": meta}});
        c.send(call(1, "wait", json!({"progressToken": "p"})));
        let said: Vec<Value> = (0..3).map(|_| c.hear()["params"].clone()).collect();
        let steps: Vec<u64> = said.iter().map(|p| p["progress"].as_u64().unwrap()).collect();
        assert_eq!((steps, &said[0]["message"]), (vec![1, 2, 3], &json!("still at it")));
        for id in 2..=MAX_CALLS + 1 {
            c.send(call(id, "echo", Value::Null));
        }
        let mut rest = Vec::new();
        loop {
            let r = c.hear();
            if r["id"] == MAX_CALLS + 1 {
                assert_eq!(r["result"]["isError"], true, "{r}");
                c.go.send(()).unwrap();
            } else if !r["id"].is_null() {
                rest.push(r["id"].as_u64().unwrap() as usize);
                if rest.len() == MAX_CALLS {
                    break;
                }
            }
        }
        assert_eq!(rest, (1..=MAX_CALLS).collect::<Vec<_>>(), "in the order in which they came");
        c.end();
    }

    #[test]
    fn what_was_asked_before_the_end_still_gets_its_answer() {
        let asked = [
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "echo"}}),
        ];
        let input: String = asked.iter().map(|a| format!("{a}\n")).collect();
        let ((output, from), (_go, gone), (see, _seen)) = (mpsc::channel(), mpsc::channel(), mpsc::channel());
        serve(input.trim_end().as_bytes(), Out(output), Echo { go: gone, seen: see }).unwrap();
        let said = String::from_utf8(from.try_iter().flatten().collect()).unwrap();
        assert_eq!(said.lines().count(), 2, "{said}");
    }
}
