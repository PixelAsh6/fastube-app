//! The room Durable Object: member tracking, join auth, frame routing.
//!
//! Hibernation API: member state rides on each socket's attachment, the
//! room key and epoch live in storage, so the object survives eviction.
//! The relay does no playback logic; it routes by frame type.

use fastube_proto::{DeviceInfo, Frame, Member, Perms, Role};
use worker::*;

/// Per-socket member state, kept in the WebSocket attachment.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Attach {
    device: DeviceInfo,
    role: Role,
    perms: Perms,
    /// Ping id this socket awaits a pong for (clock sync).
    awaiting_pong: Option<u32>,
}

impl Attach {
    fn as_member(&self) -> Member {
        Member {
            device: self.device.clone(),
            role: self.role,
            perms: self.perms,
        }
    }
}

#[durable_object(websocket)]
pub struct Room {
    state: State,
}

impl Room {
    /// All joined sockets with attachments.
    async fn conns(&self) -> Result<Vec<Conn>> {
        let mut out = Vec::new();
        for ws in self.state.get_websockets() {
            if let Some(attach) = ws.deserialize_attachment::<Attach>()? {
                out.push(Conn { ws, attach });
            }
        }
        Ok(out)
    }

    async fn epoch(&self) -> Result<u64> {
        Ok(self.state.storage().get::<u64>("epoch").await?.unwrap_or(1))
    }

    async fn bump_epoch(&self) -> Result<u64> {
        let next = self.epoch().await? + 1;
        self.state.storage().put("epoch", next).await?;
        Ok(next)
    }

    async fn room_key(&self) -> Result<Option<String>> {
        self.state.storage().get::<String>("key").await
    }

    async fn set_room_key(&self, key: &str) -> Result<()> {
        self.state.storage().put("key", key.to_string()).await
    }
}

/// A connected, joined socket with its attachment.
struct Conn {
    ws: WebSocket,
    attach: Attach,
}

impl DurableObject for Room {
    fn new(state: State, _env: Env) -> Self {
        Room { state }
    }

    async fn fetch(&self, req: Request) -> Result<Response> {
        let upgrade = req
            .headers()
            .get("upgrade")?
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
        if !upgrade {
            return Response::ok("room is alive");
        }
        let pair = WebSocketPair::new()?;
        self.state.accept_web_socket(&pair.server);
        Response::from_websocket(pair.client)
    }

    async fn websocket_message(&self, ws: WebSocket, message: WebSocketIncomingMessage) -> Result<()> {
        let WebSocketIncomingMessage::String(text) = message else {
            return Ok(());
        };
        let attach: Option<Attach> = ws.deserialize_attachment()?;

        // unjoined sockets may only send hello
        let Some(attach) = attach else {
            return self.handle_hello(ws, &text).await;
        };

        // everything else is routed by its type string, tolerating field drift
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            return Ok(());
        };
        let t = value.get("t").and_then(|v| v.as_str()).unwrap_or("");
        let sender = attach.device.id.clone();

        let conns = self.conns().await?;
        let host = conns.iter().find(|c| c.attach.role == Role::Host);
        match t {
            // guest -> host, annotated with the sender
            "cmd" => {
                let mut v = value;
                v["from"] = serde_json::Value::String(sender);
                if let Some(host) = host {
                    host.ws.send_with_str(&v.to_string())?;
                }
            }
            // host -> everyone else
            "state" => {
                for c in &conns {
                    if c.attach.device.id != sender {
                        c.ws.send_with_str(&text)?;
                    }
                }
            }
            "ping" => {
                let id = value.get("id").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let mut attach = attach;
                attach.awaiting_pong = Some(id);
                ws.serialize_attachment(&attach)?;
                if let Some(host) = host {
                    host.ws.send_with_str(&text)?;
                }
            }
            "pong" => {
                let id = value.get("id").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                for c in &conns {
                    if c.attach.awaiting_pong == Some(id) {
                        c.ws.send_with_str(&text)?;
                        let mut a = c.attach.clone();
                        a.awaiting_pong = None;
                        c.ws.serialize_attachment(&a)?;
                    }
                }
            }
            "transfer" => {
                if let Some(target) = value.get("target").and_then(|v| v.as_str()) {
                    for c in &conns {
                        if c.attach.device.id == target {
                            c.ws.send_with_str(&text)?;
                        }
                    }
                }
            }
            "transfer_ready" => {
                let epoch = self.bump_epoch().await?;
                if let Some(host) = host {
                    let ready = Frame::TransferReady { epoch };
                    host.ws.send(&ready)?;
                }
            }
            "reject" => match value.get("to").and_then(|v| v.as_str()) {
                Some(target) => {
                    for c in &conns {
                        if c.attach.device.id == target {
                            c.ws.send_with_str(&text)?;
                        }
                    }
                }
                None => {
                    for c in &conns {
                        if c.attach.device.id != sender {
                            c.ws.send_with_str(&text)?;
                        }
                    }
                }
            },
            // relay-generated or unknown types from clients are dropped
            _ => {}
        }
        Ok(())
    }

    async fn websocket_close(
        &self,
        ws: WebSocket,
        _code: usize,
        _reason: String,
        _was_clean: bool,
    ) -> Result<()> {
        let attach: Attach = match ws.deserialize_attachment()? {
            Some(a) => a,
            None => return Ok(()), // never joined
        };
        let sender = attach.device.id.clone();
        let conns: Vec<Conn> = self
            .conns()
            .await?
            .into_iter()
            .filter(|c| c.ws != ws)
            .collect();

        if conns.iter().any(|c| c.attach.role == Role::Host) {
            for c in &conns {
                c.ws.send(&Frame::MemberLeft {
                    device_id: sender.clone(),
                })?;
            }
        } else {
            // host left: the room dies with it (host transfer is a later phase)
            for c in &conns {
                c.ws.send(&Frame::RoomClosed {
                    reason: "host left".into(),
                })?;
                c.ws.close(Some(1000), Some("room closed"))?;
            }
            let storage = self.state.storage();
            storage.delete("key").await?;
            storage.delete("epoch").await?;
        }
        Ok(())
    }
}

impl Room {
    async fn handle_hello(&self, ws: WebSocket, text: &str) -> Result<()> {
        let Ok(Frame::Hello {
            room: _,
            key,
            device,
            as_speaker,
        }) = serde_json::from_str::<Frame>(text)
        else {
            return Ok(()); // not a hello; ignore
        };

        // room key: the first joiner fixes it
        match self.room_key().await? {
            Some(expected) if expected != key => {
                ws.send(&Frame::Reject {
                    cmd_t: "hello".into(),
                    reason: "bad room key".into(),
                    to: Some(device.id.clone()),
                })?;
                ws.close(Some(1008), Some("bad room key"))?;
                return Ok(());
            }
            None => self.set_room_key(&key).await?,
            _ => {}
        }

        let conns = self.conns().await?;

        // role: the first member becomes host; a speaker claim sticks if free
        let (role, perms) = if conns.is_empty() {
            (Role::Host, Perms::empty())
        } else if as_speaker && conns.iter().all(|c| c.attach.role != Role::Speaker) {
            (Role::Speaker, Perms::empty())
        } else {
            (Role::Guest, Perms::empty())
        };

        // one socket per device id: replace a stale connection silently
        for c in conns.iter().filter(|c| c.attach.device.id == device.id) {
            let _ = c.ws.close(Some(4000), Some("replaced"));
        }
        let conns: Vec<Conn> = conns
            .into_iter()
            .filter(|c| c.attach.device.id != device.id)
            .collect();

        let attach = Attach {
            device: device.clone(),
            role,
            perms,
            awaiting_pong: None,
        };
        let joined = attach.as_member();
        let mut members: Vec<Member> = conns.iter().map(|c| c.attach.as_member()).collect();
        members.push(joined.clone());
        ws.send(&Frame::Welcome {
            you: device.clone(),
            members,
            epoch: self.epoch().await?,
        })?;
        for c in &conns {
            c.ws.send(&Frame::MemberJoined(joined.clone()))?;
        }
        ws.serialize_attachment(&attach)?;
        Ok(())
    }
}
