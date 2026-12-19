use super::*;
fn api() -> Instagram {
    Instagram::new("v25.0", "10", "test").unwrap()
}
fn sign(b: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(b"secret").unwrap();
    mac.update(b);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}
#[test]
fn reject_tampering() {
    assert!(api().events("secret", &sign(b"{}"), b"[]").is_err());
    assert!(api().events("secret", "", b"{}").is_err());
}
#[test]
fn batch() {
    let comment = json!({"field":"comments","value":{"id":"99","from":{"id":"20"},"media":{"id":"50"},"text":"QUERO! 👋"}});
    let msg = json!({"sender":{"id":"20"},"recipient":{"id":"10"},"message":{"mid":"abc","text":"requerofalso"}});
    let mut echo = msg.clone();
    echo["message"]["is_echo"] = json!(true);
    let mut own = comment.clone();
    own["value"]["from"]["id"] = json!("10");
    let b=serde_json::to_vec(&json!({"object":"instagram","entry":[{"id":"11","changes":[comment]},{"id":"10","changes":[comment,own],"messaging":[echo,msg]}]})).unwrap();
    let events = api().events("secret", &sign(&b), &b).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].media.as_deref(), Some("50"));
    assert!(events[0].matches("quero"));
    assert!(!events[1].matches("quero"));
    assert_eq!(events[1].kind, Kind::Direct);
}
#[tokio::test]
async fn requests() {
    use axum::{
        Json, Router,
        http::{HeaderMap, Uri},
        routing::{get, post},
    };
    let router = Router::new()
        .route(
            "/10/messages",
            post(|h: HeaderMap, Json(b): Json<Value>| async move {
                assert_eq!(h["authorization"], "Bearer test");
                Json(b)
            }),
        )
        .route(
            "/99/replies",
            post(|Json(b): Json<Value>| async move { Json(b) }),
        )
        .route(
            "/50/comments",
            get(|uri: Uri| async move {
                assert!(uri.query().unwrap().contains("after=a%2Bb"));
                Json(json!({"data":[]}))
            }),
        )
        .route(
            "/51/comments",
            get(|| async {
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    Json(json!({"error":{"code":190,"message":"expired"}})),
                )
            }),
        );
    let sock = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut c = api();
    c.base = format!("http://{}", sock.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(sock, router).await.unwrap() });
    assert_eq!(
        c.private_reply("99", "oi").await.unwrap(),
        json!({"recipient":{"comment_id":"99"},"message":{"text":"oi"}})
    );
    assert_eq!(
        c.dm("20", "oi").await.unwrap()["recipient"],
        json!({"id":"20"})
    );
    assert_eq!(
        c.reply("99", "texto").await.unwrap(),
        json!({"message":"texto"})
    );
    assert_eq!(
        c.comments("50", Some("a+b")).await.unwrap()["data"],
        json!([])
    );
    assert!(matches!(
        c.comments("51", None).await,
        Err(Error::Api {
            status: 400,
            code: 190,
            ..
        })
    ));
    assert!(c.comments("../", None).await.is_err());
    server.abort();
}
#[tokio::test]
async fn pagination_and_rate_limit() {
    use axum::{
        Json, Router,
        http::{StatusCode, Uri},
        routing::get,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let app=Router::new().route("/10",get(||async{Json(json!({"id":"10","username":"studio"}))})).route("/10/media",get(move|uri:Uri|{
let n=calls.fetch_add(1,Ordering::SeqCst);
async move{
let(status,v)=match n{
0=>(StatusCode::TOO_MANY_REQUESTS,json!({})),
1=>(StatusCode::OK,json!({"data":[{"id":"1"}],"paging":{"next":"https://invalid.example/","cursors":{"after":"a+b"}}})),
_=>{assert!(uri.query().unwrap().contains("after=a%2Bb"));(StatusCode::OK,json!({"data":[{"id":"2"},{"id":"3"}]}))}
};(status,[("retry-after","0")],Json(v))
}}));
    let sock = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut c = api();
    c.base = format!("http://{}", sock.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(sock, app).await.unwrap() });
    assert_eq!(c.me().await.unwrap().username, "studio");
    let rows = c.posts(2).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].id, "2");
    assert_eq!(count.load(Ordering::SeqCst), 3);
    server.abort();
}
#[cfg(feature = "automation")]
#[tokio::test]
async fn signed_flow_restart() {
    use automation::*;
    use axum::{Json, Router, routing::post};
    use std::sync::{Arc, Mutex};
    let path = std::env::temp_dir().join(format!("instaflow-{}.state", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let captured = Arc::new(Mutex::new(Vec::new()));
    let log = captured.clone();
    let graph = Router::new().route(
        "/{id}/{edge}",
        post(move |Json(v): Json<Value>| {
            let log = log.clone();
            async move {
                log.lock().unwrap().push(v);
                Json(json!({"id":"1"}))
            }
        }),
    );
    let sock = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut c = api();
    c.base = format!("http://{}", sock.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(sock, graph).await.unwrap() });
    let open = |client| {
        Engine::open(
            client,
            "secret".into(),
            "verify".into(),
            Automation::from_json(include_str!("../examples/catalog.json")).unwrap(),
            Some(path.clone()),
        )
    };
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let http = Client::new();
    for i in 0..3 {
        let app = open(c.clone()).await.unwrap();
        let sock = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/webhooks/instagram", sock.local_addr().unwrap());
        let router = app.router();
        let handler = tokio::spawn(async move { axum::serve(sock, router).await.unwrap() });
        assert_eq!(
            http.get(format!(
                "{url}?hub.mode=subscribe&hub.verify_token=verify&hub.challenge=42"
            ))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
            "42"
        );
        let entry = if i == 0 {
            json!({"id":"10","time":time,"changes":[{"field":"comments","value":{"id":"99","from":{"id":"20"},"text":"QUERO!"}}]})
        } else {
            json!({"id":"10","messaging":[{"recipient":{"id":"10"},"sender":{"id":"20"},"timestamp":time*1000,"message":{"mid":format!("m{i}"),"text":if i==1{"gelato"}else{"Lipe"}}}]})
        };
        let b = serde_json::to_vec(&json!({"object":"instagram","entry":[entry]})).unwrap();
        for _ in 0..2 {
            assert_eq!(
                http.post(&url)
                    .header("x-hub-signature-256", sign(&b))
                    .body(b.clone())
                    .send()
                    .await
                    .unwrap()
                    .status(),
                200
            )
        }
        handler.abort();
        drop(app);
        let app = open(c.clone()).await.unwrap();
        assert!(app.step().await.unwrap());
        assert!(!app.step().await.unwrap());
    }
    let app = open(c.clone()).await.unwrap();
    let contact = app.contact("20").await.unwrap();
    assert!(contact.human && contact.tags.contains("interessado"));
    assert_eq!(contact.fields["produto"], "gelato");
    c.account = "11".into();
    assert!(open(c).await.is_err());
    app.forget("20").await.unwrap();
    assert!(app.contact("20").await.is_none());
    let rows = captured.lock().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["recipient"]["comment_id"], "99");
    assert!(
        rows[3]["message"]["text"]
            .as_str()
            .unwrap()
            .contains("Lipe")
    );
    std::fs::remove_file(path).unwrap();
    server.abort();
}
#[cfg(feature = "sqlite")]
#[test]
fn sqlite_reopen() {
    use storage::{SqliteStorage, Storage};
    let p = std::env::temp_dir().join(format!("flow-{}.db", std::process::id()));
    SqliteStorage(p.clone()).commit(b"one").unwrap();
    SqliteStorage(p.clone()).commit(b"two").unwrap();
    assert_eq!(SqliteStorage(p.clone()).load().unwrap().unwrap(), b"two");
    std::fs::remove_file(p).unwrap();
}
#[tokio::test]
async fn listeners_isolate_errors_and_remove() {
    use std::sync::{Arc, Mutex};
    let d = dispatch::Dispatcher::default();
    let events = Arc::new(Mutex::new(vec![]));
    let low = events.clone();
    let id = d.on(Kind::Direct, 1, false, move |_, _| {
        let low = low.clone();
        async move {
            low.lock().unwrap().push(1);
            Ok(())
        }
    });
    let high = events.clone();
    let once = d.on(Kind::Direct, 2, true, move |_, _| {
        let high = high.clone();
        async move {
            high.lock().unwrap().push(2);
            Err(Error::Busy)
        }
    });
    let e = Arc::new(Event {
        kind: Kind::Direct,
        id: "m".into(),
        sender: "20".into(),
        text: "oi".into(),
        media: None,
        timestamp: None,
    });
    assert_eq!(d.dispatch(&api(), e.clone()).await, vec![once]);
    d.remove(id);
    assert!(d.dispatch(&api(), e).await.is_empty());
    assert_eq!(*events.lock().unwrap(), [2, 1]);
}
